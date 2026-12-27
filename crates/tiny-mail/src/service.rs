//! Adding domains, checking their DNS, and telling the admins when a
//! record that was right is gone (plan mail.md, step 5).

use jiff::{SignedDuration, Timestamp};
use tiny_auth_api::{AdminNotice, NoticeText};
use tiny_core::error::{AppError, AppResult};
use tiny_core::i18n::Locale;
use tiny_mail_api::*;
use tiny_mail_core::domain::{self, Delivery, Purpose, State};
use tiny_mail_provisioner_client::api as contract;

use crate::db::{self, DomainRow};
use crate::i18n::{tr_for, validation_err};
use crate::{addresses, presets, AppState};

/// How often a domain that is connected gets a look.
const DAILY: SignedDuration = SignedDuration::from_hours(24);
/// While it is being set up, or a record just went missing.
const SOON: SignedDuration = SignedDuration::from_mins(30);
/// How long "being set up" lasts without a change; then daily is enough.
const SETUP_DAYS: SignedDuration = SignedDuration::from_hours(7 * 24);
/// A record has to be gone this long before anyone gets a mail: someone
/// may be editing it, or a name server gave one wrong answer.
const CONFIRM_AFTER: SignedDuration = SignedDuration::from_mins(25);
/// How long an unsent notice is retried with every [`SOON`]; then daily.
const RETRY_FOR: SignedDuration = SignedDuration::from_hours(3);

fn stamp(now: Timestamp) -> String {
    Timestamp::from_second(now.as_second()).unwrap_or(now).to_string()
}

fn not_found() -> AppError {
    AppError::NotFound("domain not found".into())
}

// ---- Setting up ----

/// What gets stored: checked, in DNS form, and only what the preset
/// doesn't know.
fn clean(domain: &str, setup: &Setup) -> Result<Setup, ValidationError> {
    if setup.provider.trim().is_empty() {
        return Err(ValidationError::new("provider-required"));
    }
    let asks = presets::asks(&setup.provider).ok_or_else(|| ValidationError::new("provider-unknown").arg("value", &setup.provider))?;
    let mut out = Setup { provider: setup.provider.clone(), ..Default::default() };
    if asks.contains(&"mx") {
        for m in &setup.mx {
            let host = domain::normalize(&m.host).ok_or_else(|| ValidationError::new("mx-invalid").arg("value", &m.host))?;
            if !out.mx.iter().any(|o: &MxRecord| o.host == host) {
                out.mx.push(MxRecord { priority: m.priority, host });
            }
        }
        if out.mx.is_empty() {
            return Err(ValidationError::new("mx-required"));
        }
    }
    if asks.contains(&"spf") {
        out.spf = setup.spf.iter().map(|t| t.trim().to_string()).collect();
        if out.spf.is_empty() {
            return Err(ValidationError::new("spf-required"));
        }
    }
    if asks.contains(&"dkim") {
        for d in &setup.dkim {
            let invalid = || ValidationError::new("dkim-invalid").arg("value", &d.name);
            let name = dkim_name(domain, &d.name).ok_or_else(invalid)?;
            let value = d.value.trim().trim_end_matches(if d.kind == "cname" { '.' } else { ' ' }).to_string();
            if !out.dkim.iter().any(|o: &DkimRecord| o.name == name) {
                out.dkim.push(DkimRecord { name, kind: d.kind.clone(), value });
            }
        }
    }
    out.validate()?;
    Ok(out)
}

/// The setup to store. For a domain whose addresses are created here
/// the service says what it needs, whatever was sent.
async fn prepare(state: &AppState, name: &str, setup: &Setup) -> AppResult<(Setup, Option<contract::Domain>)> {
    if setup.provider == INCLUDED_PROVIDER && state.provisioner.is_some() {
        let answer = addresses::connect_domain(state, name).await?;
        return Ok((addresses::setup_of(&answer), Some(answer)));
    }
    Ok((clean(name, setup).map_err(validation_err)?, None))
}

/// The name below the domain: providers show `key1`, `key1._domainkey`
/// or the full name.
fn dkim_name(domain: &str, name: &str) -> Option<String> {
    let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
    let name = name.strip_suffix(&format!(".{domain}")).unwrap_or(&name);
    let selector = name.strip_suffix("._domainkey").unwrap_or(name);
    let label_ok = |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let ok = selector.split('.').all(label_ok) && selector.len() + domain.len() < 230;
    ok.then(|| format!("{selector}._domainkey"))
}

pub async fn list(state: &AppState) -> AppResult<Vec<Domain>> {
    Ok(db::list(&state.pool).await?.into_iter().map(DomainRow::into_domain).collect())
}

pub async fn get(state: &AppState, id: i64) -> AppResult<Domain> {
    Ok(db::get(&state.pool, id).await?.ok_or_else(not_found)?.into_domain())
}

/// Add a domain and look at its records.
pub async fn create(state: &AppState, input: &NewDomain, by: &str) -> AppResult<Domain> {
    if input.name.trim().is_empty() {
        return Err(validation_err(ValidationError::new("domain-required")));
    }
    let name = domain::normalize(&input.name)
        .ok_or_else(|| validation_err(ValidationError::new("domain-invalid").arg("value", input.name.trim())))?;
    let exists = || validation_err(ValidationError::new("domain-exists").arg("value", domain::display(&name)));
    if db::by_name(&state.pool, &name).await?.is_some() {
        return Err(exists());
    }
    let (setup, answer) = prepare(state, &name, &input.setup).await?;
    let now = Timestamp::now();
    let id = db::insert(&state.pool, &name, &setup, &stamp(now), by).await?.ok_or_else(exists)?;
    db::set_service(&state.pool, id, answer.as_ref()).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_domain.added", domain_id = id, domain = %name, provider = %setup.provider, by = %by);
    check(state, id, now).await
}

pub async fn update(state: &AppState, id: i64, setup: &Setup, by: &str) -> AppResult<Domain> {
    let row = db::get(&state.pool, id).await?.ok_or_else(not_found)?;
    let (setup, answer) = prepare(state, &row.name, setup).await?;
    if row.setup().provider == INCLUDED_PROVIDER && answer.is_none() {
        addresses::disconnect_domain(state, &row.name).await?;
    }
    let now = Timestamp::now();
    db::set_service(&state.pool, id, answer.as_ref()).await?;
    if setup != row.setup() {
        if !db::update_setup(&state.pool, id, &setup, &stamp(now)).await? {
            return Err(not_found());
        }
        tracing::info!(target: "audit", log = "audit", event = "mail_domain.changed", domain_id = id, domain = %row.name, provider = %setup.provider, by = %by);
    }
    check(state, id, now).await
}

pub async fn delete(state: &AppState, id: i64, by: &str) -> AppResult<()> {
    let row = db::get(&state.pool, id).await?.ok_or_else(not_found)?;
    if row.setup().provider == INCLUDED_PROVIDER {
        addresses::disconnect_domain(state, &row.name).await?;
    }
    if db::delete(&state.pool, id).await? {
        tracing::info!(target: "audit", log = "audit", event = "mail_domain.deleted", domain_id = id, domain = %row.name, by = %by);
    }
    Ok(())
}

// ---- Checking ----

fn purpose_name(p: Purpose) -> &'static str {
    match p {
        Purpose::Receiving => PURPOSE_RECEIVING,
        Purpose::Spf => PURPOSE_SPF,
        Purpose::Dkim => PURPOSE_DKIM,
        Purpose::Dmarc => PURPOSE_DMARC,
    }
}

fn state_name(s: State) -> &'static str {
    match s {
        State::Ok => STATE_OK,
        State::Missing => STATE_MISSING,
        State::Wrong => STATE_WRONG,
        State::Unknown => STATE_UNKNOWN,
    }
}

fn delivery_name(d: Delivery) -> &'static str {
    match d {
        Delivery::Here => "here",
        Delivery::Nowhere => "nowhere",
        Delivery::Elsewhere => "elsewhere",
        Delivery::Unknown => "unknown",
    }
}

/// What a check is remembered by.
fn key(c: &RecordCheck) -> String {
    format!("{} {}", c.purpose, c.name)
}

/// Look at the domain's records now and remember the result.
pub async fn check(state: &AppState, id: i64, now: Timestamp) -> AppResult<Domain> {
    Ok(check_row(state, id, now).await?.into_domain())
}

async fn check_row(state: &AppState, id: i64, now: Timestamp) -> AppResult<DomainRow> {
    let row = db::get(&state.pool, id).await?.ok_or_else(not_found)?;
    let mut row = addresses::refresh_domain(state, row, &stamp(now)).await?;
    let setup = row.setup();
    // The DKIM names to ask for don't depend on the mail servers found.
    let found = domain::look_up(state.dns.as_ref(), &row.name, &presets::requirements(&row.name, &setup, &[])).await;
    let needs = presets::requirements(&row.name, &setup, found.mx.as_deref().unwrap_or_default());

    let record = |r: domain::Record| DnsRecord { name: r.name, kind: r.kind.into(), priority: r.priority, value: r.value };
    let mut dkim = needs.dkim.iter();
    // What the service hasn't named yet can't be missing.
    let named = |c: &domain::Check| match c.purpose {
        Purpose::Receiving => !needs.mx.is_empty(),
        Purpose::Spf => !needs.spf.is_empty(),
        _ => true,
    };
    let checks: Vec<RecordCheck> = domain::check(&row.name, &needs, &found)
        .into_iter()
        .filter(named)
        .map(|c| RecordCheck {
            purpose: purpose_name(c.purpose).into(),
            name: match c.purpose {
                Purpose::Receiving | Purpose::Spf => row.name.clone(),
                Purpose::Dkim => dkim.next().map(|d| format!("{}.{}", d.name, row.name)).unwrap_or_default(),
                Purpose::Dmarc => format!("_dmarc.{}", row.name),
            },
            state: state_name(c.state).into(),
            set: c.set.into_iter().map(record).collect(),
            remove: c.remove.into_iter().map(record).collect(),
        })
        .collect();
    let ownership = row.service().as_ref().and_then(addresses::ownership_check);
    let checks: Vec<RecordCheck> = ownership.into_iter().chain(checks).collect();

    row.delivery = delivery_name(domain::delivery(&needs, &found)).into();
    remember(&mut row, &checks, &stamp(now));
    row.checks = db::to_json(&checks);
    if !db::save_check(&state.pool, &row).await? {
        // Changed or deleted while we looked: show what is there now.
        return db::get(&state.pool, id).await?.ok_or_else(not_found);
    }
    Ok(row)
}

/// Move the domain's history on by one check. A lookup that failed
/// changes nothing: neither "gone" nor "back".
fn remember(row: &mut DomainRow, checks: &[RecordCheck], now: &str) {
    let (mut seen_ok, before) = (row.seen_ok(), row.broken());
    let mut broken = Vec::new();
    // Proven once is proven: that record may go again.
    for c in checks.iter().filter(|c| c.purpose != PURPOSE_OWNERSHIP) {
        let key = key(c);
        match c.state.as_str() {
            STATE_OK => {
                if !seen_ok.contains(&key) {
                    seen_ok.push(key);
                }
            }
            STATE_UNKNOWN => broken.extend(before.contains(&key).then_some(key)),
            _ => broken.extend(seen_ok.contains(&key).then_some(key)),
        }
    }
    // DMARC is advice; the others decide whether mail works.
    let works =
        checks.iter().any(|c| c.purpose == PURPOSE_RECEIVING) && checks.iter().all(|c| c.state == STATE_OK || c.purpose == PURPOSE_DMARC);
    if works && row.connected_at.is_none() {
        row.connected_at = Some(now.into());
        tracing::info!(target: "audit", log = "audit", event = "mail_domain.connected", domain_id = row.id, domain = %row.name);
    }
    // During the setup records come and go; that is nobody's news.
    if row.connected_at.is_none() {
        broken.clear();
    }
    let told: Vec<String> = row.told().into_iter().filter(|k| broken.contains(k)).collect();
    if broken.is_empty() {
        row.broken_since = None;
    } else if row.broken_since.is_none() || broken.iter().any(|k| !before.contains(k)) {
        row.broken_since = Some(now.into());
    }
    row.checked_at = Some(now.into());
    row.seen_ok = db::to_json(&seen_ok);
    row.broken = db::to_json(&broken);
    row.told = db::to_json(&told);
}

// ---- In the background ----

/// Time since a stored timestamp; an unreadable one is long ago.
fn since(at: &str, now: Timestamp) -> SignedDuration {
    at.parse::<Timestamp>().map_or(SignedDuration::MAX, |t| now.duration_since(t))
}

/// Whether a record is gone that the admins haven't heard of.
fn untold(row: &DomainRow) -> bool {
    let told = row.told();
    row.broken().iter().any(|k| !told.contains(k))
}

fn is_due(row: &DomainRow, now: Timestamp) -> bool {
    let Some(checked) = &row.checked_at else { return true };
    let hurry = match &row.broken_since {
        Some(at) => untold(row) && since(at, now) < RETRY_FOR,
        None => row.connected_at.is_none() && since(&row.setup_at, now) < SETUP_DAYS,
    };
    let lookup_failed = row.checks().iter().any(|c| c.state == STATE_UNKNOWN);
    since(checked, now) >= if hurry || lookup_failed { SOON } else { DAILY }
}

/// Check every domain whose turn it is and tell the admins what broke.
/// Nothing happens while another process on this database is at it (ADR 70).
pub async fn run_due(state: &AppState, now: Timestamp) -> AppResult<usize> {
    let Some(lease) = tiny_core::lease::acquire(&state.pool, "domains.check").await? else { return Ok(0) };
    let result = async {
        let mut checked = 0;
        for due in db::list(&state.pool).await?.into_iter().filter(|r| is_due(r, now)) {
            // One domain's trouble must not keep the others from their turn.
            match check_row(state, due.id, now).await {
                Ok(row) => {
                    checked += 1;
                    if let Err(e) = tell(state, &row, now).await {
                        tracing::warn!(domain = %row.name, "telling the admins about a broken mail domain failed: {e}");
                    }
                }
                Err(e) => tracing::warn!(domain = %due.name, "checking a mail domain failed: {e}"),
            }
        }
        Ok(checked)
    }
    .await;
    lease.release().await;
    result
}

/// Look for due domains every few minutes (in the binary; tests call
/// [`run_due`]).
pub fn spawn_checks(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(300));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut round = 0u32;
        loop {
            every.tick().await;
            // Once an hour is enough for the addresses.
            if round.is_multiple_of(12) {
                if let Err(e) = addresses::run_due(&state).await {
                    tracing::warn!("looking after the mail addresses failed: {e}");
                }
            }
            round = round.wrapping_add(1);
            // The addresses work on while the org doesn't use the app (ADR
            // 97), so people are still told when theirs end. Checking the
            // domains can wait.
            if !tiny_core::features::job_may_run("mail").await {
                continue;
            }
            if let Err(e) = run_due(&state, Timestamp::now()).await {
                tracing::warn!("checking the mail domains failed: {e}");
            }
        }
    })
}

/// Mail the admins about records that are gone, once per record.
async fn tell(state: &AppState, row: &DomainRow, now: Timestamp) -> AppResult<()> {
    let Some(at) = &row.broken_since else { return Ok(()) };
    if !untold(row) || since(at, now) < CONFIRM_AFTER {
        return Ok(());
    }
    let broken = row.broken();
    let checks = row.checks();
    let affected: Vec<&RecordCheck> = checks.iter().filter(|c| broken.contains(&key(c))).collect();
    if affected.iter().any(|c| c.state == STATE_UNKNOWN) {
        return Ok(()); // Not sure at the moment; the next check says.
    }
    let notice = notice(row, &affected);
    match state.auth.notify_admins(&notice).await {
        Ok(Some(sent)) => {
            tracing::info!(target: "audit", log = "audit", event = "mail_domain.broken", domain_id = row.id, domain = %row.name, records = %broken.join(", "), admins_told = sent);
        }
        // Auth off (development): the page is all there is.
        Ok(None) => tracing::warn!(domain = %row.name, "a mail domain's records changed: {}", broken.join(", ")),
        Err(e) => return Err(AppError::Unavailable(format!("tiny-auth didn't send the notice: {e}"))),
    }
    db::set_told(&state.pool, row, &broken).await?;
    Ok(())
}

/// The notice in every language; tiny-auth picks each admin's.
fn notice(row: &DomainRow, affected: &[&RecordCheck]) -> AdminNotice {
    let base = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "mail").map(|a| a.public_url).unwrap_or_default();
    let link = format!("{}/domains/{}", base.trim_end_matches('/'), row.id);
    let domain = domain::display(&row.name);
    let texts = Locale::ALL
        .iter()
        .map(|locale| {
            let tr = tr_for(*locale);
            let mut parts = vec![tr.t_var("notice-intro", "domain", domain.as_str())];
            parts.extend(affected.iter().map(|c| tr.t_var(&format!("notice-{}", c.purpose), "name", c.name.as_str())));
            parts.dedup();
            parts.push(tr.t("notice-what-to-do"));
            parts.push(link.clone());
            NoticeText {
                locale: locale.tag().into(),
                subject: tr.t_var("notice-subject", "domain", domain.as_str()),
                body: parts.join("\n\n"),
            }
        })
        .collect();
    AdminNotice { texts }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dkim_names_in_every_form_providers_show() {
        for typed in ["K1", "k1._domainkey", "k1._domainkey.example.com.", "k1._domainkey.example.com"] {
            assert_eq!(dkim_name("example.com", typed).as_deref(), Some("k1._domainkey"), "{typed}");
        }
        assert_eq!(dkim_name("example.com", "a.b").as_deref(), Some("a.b._domainkey"));
        for bad in ["", "k 1", "k..1", "<b>"] {
            assert_eq!(dkim_name("example.com", bad), None, "{bad}");
        }
    }
}
