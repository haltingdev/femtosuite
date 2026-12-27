//! Email addresses created in the suite (ADR 82). A service the
//! operator runs creates them (docs/spec/mail-provisioner.md) and knows
//! which ones exist; tiny-mail knows who has them. It makes the
//! passwords, hands them on and stores none.

use std::collections::HashMap;
use std::time::Duration;

use jiff::Timestamp;
use rand::Rng;
use tiny_auth_api::{AdminNotice, NoticeText, UserNotice, UserSummary};
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_core::i18n::{Locale, Tr};
use tiny_crm_client::api::MailboxInput;
use tiny_crm_client::TinyCrmClient;
use tiny_mail_api::*;
use tiny_mail_core::domain::{display, normalize};
use tiny_mail_provisioner_client::api::{self as contract, *};
use tiny_mail_provisioner_client::{Provisioner, ServiceError};

use crate::db::{self, DomainRow, HolderRow};
use crate::i18n::{tr_for, validation_err};
use crate::{entry, AppState};

/// Longest wait for a password to come into force before a shared
/// mailbox is left switched off for the moment.
const PASSWORD_WAIT: Duration = Duration::from_secs(10);

fn stamp() -> String {
    let now = Timestamp::now();
    Timestamp::from_second(now.as_second()).unwrap_or(now).to_string()
}

fn not_found() -> AppError {
    AppError::NotFound("address not found".into())
}

/// What the service refused, in our words. `value` is the domain or
/// address it was about.
fn refused(e: ServiceError, value: &str) -> AppError {
    let ServiceError::Refused(code) = &e else {
        tracing::warn!("{e}");
        return AppError::Unavailable("the mail service can't be reached".into());
    };
    let e = match code.as_str() {
        ERR_LIMIT_REACHED => ValidationError::new("address-limit"),
        ERR_DOMAIN_TAKEN => ValidationError::new("domain-taken"),
        ERR_DOMAIN_NOT_READY => ValidationError::new("domain-not-ready"),
        ERR_DOMAIN_HAS_ADDRESSES => ValidationError::new("domain-has-addresses"),
        ERR_ADDRESS_WITHHELD => ValidationError::new("address-withheld"),
        ERR_NOT_FOUND => ValidationError::new("address-gone"),
        _ => {
            tracing::warn!("{e}");
            ValidationError::new("service-refused")
        }
    };
    validation_err(e.arg("value", value))
}

fn provisioner(state: &AppState) -> AppResult<&Provisioner> {
    state.provisioner.as_ref().ok_or_else(|| AppError::NotFound("this instance creates no addresses".into()))
}

/// A link from the service is only followed when it is an ordinary one.
fn web_link(url: Option<String>) -> Option<String> {
    url.filter(|u| u.starts_with("https://"))
}

/// What the org may create. `None` when the service speaks a contract
/// this version doesn't know, or offers nothing.
pub async fn offer(state: &AppState) -> AppResult<Option<Offer>> {
    let Some(service) = &state.provisioner else { return Ok(None) };
    let s = service.status().await.map_err(|e| refused(e, ""))?;
    if s.contract != CONTRACT {
        tracing::warn!("the mail service speaks contract {}, this version knows {CONTRACT}", s.contract);
        return Ok(None);
    }
    let ends_at = s.ends_at.filter(|t| t.parse::<Timestamp>().is_ok());
    Ok(Some(Offer { limit: s.addresses.limit, used: s.addresses.used, more_url: web_link(s.more_url), ends_at }))
}

async fn need_offer(state: &AppState) -> AppResult<Offer> {
    provisioner(state)?;
    offer(state).await?.ok_or_else(|| validation_err(ValidationError::new("not-offered")))
}

// ---- Domains at the service ----

/// Whether the service has to be asked about this domain.
fn is_included(row: &DomainRow) -> bool {
    row.setup().provider == INCLUDED_PROVIDER
}

/// The service's records as the setup the domain assistant checks.
/// What isn't a usable record is left out: the page then shows less, and
/// nothing wrong.
pub fn setup_of(d: &contract::Domain) -> Setup {
    let mut setup = Setup { provider: INCLUDED_PROVIDER.into(), ..Default::default() };
    for r in &d.records {
        let value = r.value.trim().trim_end_matches('.');
        match r.purpose.as_str() {
            contract::PURPOSE_RECEIVING => {
                if let Some(host) = normalize(value) {
                    setup.mx.push(MxRecord { priority: r.priority.unwrap_or(10), host });
                }
            }
            contract::PURPOSE_SPF => setup.spf = entry::spf(&r.value),
            contract::PURPOSE_DKIM => {
                let name = r.name.trim_end_matches('.').to_ascii_lowercase();
                if let Some(name) = name.strip_suffix(&format!(".{}", d.name)) {
                    setup.dkim.push(DkimRecord { name: name.into(), kind: r.kind.to_ascii_lowercase(), value: value.into() });
                }
            }
            _ => {}
        }
    }
    if let Err(e) = setup.validate() {
        tracing::warn!(domain = %d.name, "the mail service named records that can't be used: {e}");
        return Setup { provider: INCLUDED_PROVIDER.into(), ..Default::default() };
    }
    setup
}

/// The record that proves the domain is the org's, and whether it was
/// found. Only the service can say: once proven it stays so.
pub fn ownership_check(d: &contract::Domain) -> Option<RecordCheck> {
    let r = d.records.iter().find(|r| r.purpose == contract::PURPOSE_OWNERSHIP)?;
    let open = d.state != contract::STATE_READY && d.reason.as_deref() == Some(REASON_OWNERSHIP);
    let record = DnsRecord { name: r.name.clone(), kind: r.kind.clone(), priority: r.priority, value: r.value.clone() };
    Some(RecordCheck {
        purpose: tiny_mail_api::PURPOSE_OWNERSHIP.into(),
        name: r.name.clone(),
        state: if open { STATE_MISSING } else { STATE_OK }.into(),
        set: if open { vec![record] } else { vec![] },
        remove: vec![],
    })
}

pub fn service_view(d: contract::Domain) -> DomainService {
    let server = |s: Option<Server>| s.map(|s| MailServer { host: s.host, port: s.port, security: s.security });
    DomainService { state: d.state, reason: d.reason, imap: server(d.imap), smtp: server(d.smtp), webmail_url: web_link(d.webmail_url) }
}

pub async fn connect_domain(state: &AppState, name: &str) -> AppResult<contract::Domain> {
    need_offer(state).await?;
    provisioner(state)?.connect_domain(name).await.map_err(|e| refused(e, &display(name)))
}

/// Give the domain back, so another org can use it.
pub async fn disconnect_domain(state: &AppState, name: &str) -> AppResult<()> {
    let Some(service) = &state.provisioner else { return Ok(()) };
    match service.disconnect_domain(name).await {
        Err(e) if !e.is(ERR_NOT_FOUND) => Err(refused(e, &display(name))),
        _ => Ok(()),
    }
}

/// Ask the service about a domain and remember the answer. While it
/// can't be reached, what it said last still holds.
pub async fn refresh_domain(state: &AppState, row: DomainRow, now: &str) -> AppResult<DomainRow> {
    let Some(service) = state.provisioner.as_ref().filter(|_| is_included(&row)) else { return Ok(row) };
    let answer = match service.check_domain(&row.name).await {
        // The service was set back to an earlier state: start again.
        Err(e) if e.is(ERR_NOT_FOUND) => service.connect_domain(&row.name).await,
        other => other,
    };
    let answer = match (answer, row.service()) {
        (Ok(d), _) => d,
        (Err(e), Some(last)) if e.is(ERR_DOMAIN_TAKEN) => {
            contract::Domain { state: contract::STATE_FAILED.into(), reason: Some(ERR_DOMAIN_TAKEN.into()), ..last }
        }
        (Err(e), _) => {
            tracing::warn!(domain = %row.name, "{e}");
            return Ok(row);
        }
    };
    let (old, new) = (row.setup(), setup_of(&answer));
    // An answer without records takes nothing back.
    let changed = new != old && (old.mx.is_empty() || !new.mx.is_empty());
    if changed && !db::update_setup(&state.pool, row.id, &new, now).await? {
        return Err(AppError::NotFound("domain not found".into()));
    }
    db::set_service(&state.pool, row.id, Some(&answer)).await?;
    db::get(&state.pool, row.id).await?.ok_or_else(|| AppError::NotFound("domain not found".into()))
}

/// Domains the service has and we don't, for example after a restore to
/// an earlier state: without them their addresses would be hidden.
async fn adopt_domains(state: &AppState, service: &Provisioner) -> AppResult<()> {
    let known: Vec<String> = db::list(&state.pool).await?.into_iter().map(|d| d.name).collect();
    for d in service.domains().await.map_err(|e| refused(e, ""))? {
        if known.contains(&d.name) || normalize(&d.name).as_deref() != Some(d.name.as_str()) {
            continue;
        }
        if let Some(id) = db::insert(&state.pool, &d.name, &setup_of(&d), &stamp(), "service").await? {
            db::set_service(&state.pool, id, Some(&d)).await?;
            tracing::info!(target: "audit", log = "audit", event = "mail_domain.adopted", domain_id = id, domain = %d.name);
        }
    }
    Ok(())
}

// ---- Looking ----

/// The people an address can go to. `None` when tiny-auth can't say
/// (switched off, or not reachable).
pub async fn people(state: &AppState) -> Option<Vec<UserSummary>> {
    match state.auth.list_users().await {
        Ok(Some(users)) => Some(users.into_iter().filter(|u| !u.guest).collect()),
        Ok(None) => None,
        Err(e) => {
            tracing::warn!("reading the user directory failed: {e}");
            None
        }
    }
}

pub fn person_name(u: &UserSummary) -> String {
    if u.name.trim().is_empty() {
        u.email.clone()
    } else {
        u.name.clone()
    }
}

/// An address split at the `@`, in the form it is stored in.
fn parse(address: &str) -> Option<(String, String)> {
    let (name, domain) = address.trim().rsplit_once('@')?;
    let name = name.to_lowercase();
    is_valid_name(&name).then_some(())?;
    Some((name, normalize(domain)?))
}

fn view(domain: &DomainRow, a: contract::Address, holder: Option<&HolderRow>, people: Option<&[UserSummary]>) -> tiny_mail_api::Address {
    let password = match holder {
        // One may be set, but nobody knows it.
        Some(h) if h.kind == HOLDER_PERSON && h.needs_password => PASSWORD_NONE.to_string(),
        _ => a.password,
    };
    let holder = holder.map(|h| {
        let person = people.unwrap_or_default().iter().find(|u| Some(u.id) == h.user_id);
        Holder {
            kind: h.kind.clone(),
            user_id: h.user_id,
            name: person.map(person_name).unwrap_or_default(),
            mailbox: (h.kind == HOLDER_TEAM).then(|| h.mailbox.clone()),
        }
    });
    tiny_mail_api::Address {
        display_address: format!("{}@{}", a.name, display(&domain.name)),
        address: format!("{}@{}", a.name, domain.name),
        domain_id: domain.id,
        state: a.state,
        reason: a.reason,
        holder,
        password,
        sending: a.sending,
        login: a.login,
    }
}

/// The addresses of one domain, as the service lists them. What it
/// can't name properly is left out: it would end up in our links.
async fn at_service(service: &Provisioner, domain: &str) -> AppResult<Vec<contract::Address>> {
    match service.addresses(domain).await {
        Ok(list) => Ok(list.into_iter().filter(|a| is_valid_name(&a.name)).collect()),
        Err(e) if e.is(ERR_NOT_FOUND) => Ok(vec![]),
        Err(e) => Err(refused(e, domain)),
    }
}

pub async fn list(state: &AppState) -> AppResult<AddressList> {
    let service = provisioner(state)?;
    let offer = need_offer(state).await?;
    adopt_domains(state, service).await?;
    let holders: HashMap<String, HolderRow> = db::holders(&state.pool).await?.into_iter().map(|h| (h.address.clone(), h)).collect();
    let people = people(state).await;
    let mut addresses = Vec::new();
    for domain in db::list(&state.pool).await?.iter().filter(|d| is_included(d)) {
        for a in at_service(service, &domain.name).await? {
            let holder = holders.get(&format!("{}@{}", a.name, domain.name));
            addresses.push(view(domain, a, holder, people.as_deref()));
        }
    }
    Ok(AddressList { offer, addresses })
}

/// One address with everything a change to it needs.
struct Found {
    name: String,
    domain: DomainRow,
    at_service: contract::Address,
    holder: Option<HolderRow>,
}

impl Found {
    fn address(&self) -> String {
        format!("{}@{}", self.name, self.domain.name)
    }

    fn display(&self) -> String {
        format!("{}@{}", self.name, display(&self.domain.name))
    }

    fn is_ready(&self) -> bool {
        self.at_service.state == contract::STATE_READY && self.at_service.login.is_some()
    }

    async fn view(self, state: &AppState) -> tiny_mail_api::Address {
        let people = people(state).await;
        view(&self.domain, self.at_service, self.holder.as_ref(), people.as_deref())
    }
}

async fn find(state: &AppState, address: &str) -> AppResult<Found> {
    let service = provisioner(state)?;
    let (name, domain) = parse(address).ok_or_else(not_found)?;
    let domain = db::by_name(&state.pool, &domain).await?.filter(is_included).ok_or_else(not_found)?;
    let at_service = at_service(service, &domain.name).await?.into_iter().find(|a| a.name == name).ok_or_else(not_found)?;
    let holder = db::holder(&state.pool, &format!("{name}@{}", domain.name)).await?;
    Ok(Found { name, domain, at_service, holder })
}

/// An address and the domain it is on, for its page.
pub async fn get(state: &AppState, address: &str) -> AppResult<(tiny_mail_api::Address, tiny_mail_api::Domain)> {
    let found = find(state, address).await?;
    let domain = found.domain.clone().into_domain();
    Ok((found.view(state).await, domain))
}

/// Whether the address is this person's. Asks our own database only.
pub async fn is_mine(state: &AppState, address: &str, user_id: Option<i64>) -> AppResult<bool> {
    let Some((name, domain)) = parse(address) else { return Ok(false) };
    let holder = db::holder(&state.pool, &format!("{name}@{domain}")).await?;
    Ok(user_id.is_some() && holder.is_some_and(|h| h.user_id == user_id))
}

/// A person's own addresses.
pub async fn mine(state: &AppState, user_id: i64) -> AppResult<Vec<String>> {
    if state.provisioner.is_none() {
        return Ok(vec![]);
    }
    let holders = db::holders(&state.pool).await?;
    Ok(holders.into_iter().filter(|h| h.user_id == Some(user_id)).map(|h| h.address).collect())
}

// ---- Telling people ----

/// The page of an address, for mails.
fn link(address: &str) -> String {
    let base = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "mail").map(|a| a.public_url).unwrap_or_default();
    format!("{}/addresses/{address}", base.trim_end_matches('/'))
}

/// A notice in every language; tiny-auth picks the reader's.
fn notice(subject: impl Fn(&Tr) -> String, body: impl Fn(&Tr) -> Vec<String>) -> AdminNotice {
    let text = |locale: &Locale| {
        let tr = tr_for(*locale);
        NoticeText { locale: locale.tag().into(), subject: subject(&tr), body: body(&tr).join("\n\n") }
    };
    AdminNotice { texts: Locale::ALL.iter().map(text).collect() }
}

/// Whether the person got the mail. It never holds a password.
async fn tell(state: &AppState, user_id: i64, notice: AdminNotice) -> bool {
    match state.auth.notify_user(&UserNotice { user_id, notice, members_only: true }).await {
        Ok(Some(_)) => true,
        Ok(None) => false,
        Err(e) => {
            tracing::warn!(user_id, "telling a person about their address failed: {e}");
            false
        }
    }
}

async fn tell_new(state: &AppState, user_id: i64, f: &Found) -> bool {
    let (shown, link) = (f.display(), link(&f.address()));
    let body = |tr: &Tr| vec![tr.t_var("address-new-body", "address", shown.as_str()), link.clone()];
    tell(state, user_id, notice(|tr| tr.t_var("address-new-subject", "address", shown.as_str()), body)).await
}

// ---- Changing ----

/// 24 characters of the contract's alphabet, each kind at least once.
fn new_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-";
    let mut rng = rand::thread_rng();
    loop {
        let password: String = (0..24).map(|_| char::from(ALPHABET[rng.gen_range(0..ALPHABET.len())])).collect();
        if is_valid_password(&password) {
            return password;
        }
    }
}

/// Set a password nobody gets to see, so the one in use stops working.
async fn lock_out(state: &AppState, f: &Found) -> AppResult<()> {
    if f.at_service.password == PASSWORD_NONE {
        return Ok(());
    }
    let set = provisioner(state)?.set_password(&f.domain.name, &f.name, &new_password()).await;
    set.map(|_| ()).map_err(|e| refused(e, &f.display()))
}

/// To whom, checked against the directory.
async fn holder_for(state: &AppState, to: &GiveTo) -> AppResult<(String, Option<i64>)> {
    match (to.kind.as_str(), to.user_id) {
        (HOLDER_TEAM, _) => Ok((HOLDER_TEAM.into(), None)),
        (HOLDER_PERSON, Some(id)) => {
            let people = people(state).await.ok_or_else(|| validation_err(ValidationError::new("people-unknown")))?;
            if !people.iter().any(|u| u.id == id) {
                return Err(validation_err(ValidationError::new("holder-required")));
            }
            Ok((HOLDER_PERSON.into(), Some(id)))
        }
        _ => Err(validation_err(ValidationError::new("holder-required"))),
    }
}

fn holder_row(address: String, (kind, user_id): (String, Option<i64>), by: &str) -> HolderRow {
    HolderRow { address, kind, user_id, needs_password: true, mailbox: "none".into(), given_at: stamp(), given_by: by.into() }
}

pub async fn create(state: &AppState, input: &NewAddress, by: &str) -> AppResult<ChangedAddress> {
    let service = provisioner(state)?;
    let domain = db::get(&state.pool, input.domain_id).await?.filter(is_included);
    let domain = domain.ok_or_else(|| validation_err(ValidationError::new("address-domain-required")))?;
    // Whoever types the whole address means the same.
    let typed = input.name.trim().to_lowercase();
    let name = typed.split_once('@').filter(|(_, d)| normalize(d).as_deref() == Some(&domain.name)).map_or(typed.as_str(), |(n, _)| n);
    if name.is_empty() {
        return Err(validation_err(ValidationError::new("address-name-required")));
    }
    if !is_valid_name(name) {
        return Err(validation_err(ValidationError::new("address-name-invalid").arg("value", name)));
    }
    let to = holder_for(state, &input.holder).await?;
    need_offer(state).await?;

    let _one_at_a_time = state.changing.lock().await;
    let address = format!("{name}@{}", domain.name);
    let shown = format!("{name}@{}", display(&domain.name));
    // The service would only return an address that is there, and it
    // could be someone else's.
    let there = at_service(service, &domain.name).await?;
    if there.iter().any(|a| a.name == name && a.state != contract::STATE_FAILED) {
        return Err(validation_err(ValidationError::new("address-exists").arg("value", &shown)));
    }
    let at_service = match service.create_address(&domain.name, name).await {
        // The service lost the domain: connect it again, then ask anew.
        Err(e) if e.is(ERR_NOT_FOUND) => {
            refresh_domain(state, domain, &stamp()).await?;
            return Err(validation_err(ValidationError::new("domain-not-ready")));
        }
        other => other.map_err(|e| refused(e, &shown))?,
    };
    let holder = holder_row(address.clone(), to, by);
    db::give(&state.pool, &holder).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.created", address = %address, holder = %holder.kind, user_id = holder.user_id, by = %by);
    let found = Found { name: name.into(), domain, at_service, holder: Some(holder) };
    let told = match found.holder.as_ref().and_then(|h| h.user_id) {
        Some(id) => Some(tell_new(state, id, &found).await),
        None => None,
    };
    Ok(ChangedAddress { address: found.view(state).await, told })
}

/// Give an address to someone else. Whoever had it is locked out first.
pub async fn give(state: &AppState, address: &str, to: &GiveTo, by: &str) -> AppResult<ChangedAddress> {
    let to = holder_for(state, to).await?;
    let _one_at_a_time = state.changing.lock().await;
    let mut found = find(state, address).await?;
    let before = found.holder.as_ref().map(|h| (h.kind.clone(), h.user_id));
    if before.as_ref() == Some(&to) {
        return Ok(ChangedAddress { address: found.view(state).await, told: None });
    }
    lock_out(state, &found).await?;
    let holder = holder_row(found.address(), to, by);
    db::give(&state.pool, &holder).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.given", address = %holder.address, holder = %holder.kind, user_id = holder.user_id, by = %by);
    if let Some((_, Some(id))) = before {
        let shown = found.display();
        let body = |tr: &Tr| vec![tr.t_var("address-moved-body", "address", shown.as_str())];
        tell(state, id, notice(|tr| tr.t_var("address-moved-subject", "address", shown.as_str()), body)).await;
    }
    let told = match holder.user_id {
        Some(id) => Some(tell_new(state, id, &found).await),
        None => None,
    };
    found.holder = Some(holder);
    Ok(ChangedAddress { address: found.view(state).await, told })
}

/// Make a person's password stop working. They are told and set a new
/// one; nobody else learns it.
pub async fn reset(state: &AppState, address: &str, by: &str) -> AppResult<ChangedAddress> {
    let _one_at_a_time = state.changing.lock().await;
    let mut found = find(state, address).await?;
    let user_id = found.holder.as_ref().and_then(|h| h.user_id);
    let user_id = user_id.ok_or_else(|| validation_err(ValidationError::new("reset-needs-person")))?;
    lock_out(state, &found).await?;
    db::set_needs_password(&state.pool, &found.address(), true).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.password_reset", address = %found.address(), user_id, by = %by);
    let (shown, link) = (found.display(), link(&found.address()));
    let body = |tr: &Tr| vec![tr.t_var("address-reset-body", "address", shown.as_str()), link.clone()];
    let told = tell(state, user_id, notice(|tr| tr.t_var("address-reset-subject", "address", shown.as_str()), body)).await;
    if let Some(h) = &mut found.holder {
        h.needs_password = true;
    }
    Ok(ChangedAddress { address: found.view(state).await, told: Some(told) })
}

/// A new password for one's own address. This answer is the only place
/// it ever appears.
pub async fn set_password(state: &AppState, address: &str, user_id: Option<i64>) -> AppResult<NewPassword> {
    let _one_at_a_time = state.changing.lock().await;
    if !is_mine(state, address, user_id).await? {
        return Err(not_found());
    }
    let mut found = find(state, address).await?;
    if !found.is_ready() {
        return Err(validation_err(ValidationError::new("address-not-ready").arg("value", found.display())));
    }
    let password = new_password();
    let set = provisioner(state)?.set_password(&found.domain.name, &found.name, &password).await;
    found.at_service = set.map_err(|e| refused(e, &found.display()))?;
    db::set_needs_password(&state.pool, &found.address(), false).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.password_set", address = %found.address(), user_id);
    if let Some(h) = &mut found.holder {
        h.needs_password = false;
    }
    Ok(NewPassword { address: found.view(state).await, password })
}

/// Delete an address and its mail, for good.
pub async fn delete(state: &AppState, address: &str, confirm: &str, by: &str) -> AppResult<()> {
    let _one_at_a_time = state.changing.lock().await;
    let found = find(state, address).await?;
    if parse(confirm) != Some((found.name.clone(), found.domain.name.clone())) {
        return Err(validation_err(ValidationError::new("address-confirm").arg("value", found.display())));
    }
    match provisioner(state)?.delete_address(&found.domain.name, &found.name).await {
        Err(e) if !e.is(ERR_NOT_FOUND) => return Err(refused(e, &found.display())),
        _ => {}
    }
    db::take_back(&state.pool, &found.address()).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.deleted", address = %found.address(), by = %by);
    Ok(())
}

// ---- The team's addresses in tiny-crm ----

fn crm_err(e: ApiError) -> AppError {
    tracing::warn!("connecting a shared mailbox in tiny-crm failed: {e}");
    validation_err(match e.status() {
        Some(401 | 403) => ValidationError::new("crm-forbidden"),
        Some(_) => ValidationError::new("crm-refused"),
        None => ValidationError::new("crm-unavailable"),
    })
}

/// Connect a team address as a shared mailbox, or connect it again when
/// its login fails. `token` is the caller's session: their rights in
/// tiny-crm decide.
pub async fn connect(state: &AppState, address: &str, token: Option<&str>, by: &str) -> AppResult<tiny_mail_api::Address> {
    let service = provisioner(state)?;
    let _one_at_a_time = state.changing.lock().await;
    let mut found = find(state, address).await?;
    let address = found.address();
    let mailbox_state = match &found.holder {
        Some(h) if h.kind == HOLDER_TEAM => h.mailbox.clone(),
        _ => return Err(validation_err(ValidationError::new("connect-needs-team"))),
    };
    let ready = found.domain.service().and_then(|d| Some((d.imap?, d.smtp?))).zip(found.at_service.login.clone());
    let Some(((imap, smtp), login)) = ready.filter(|_| found.is_ready()) else {
        return Err(validation_err(ValidationError::new("address-not-ready").arg("value", found.display())));
    };

    // First whether we may, so that no password is changed for nothing.
    let mut crm = TinyCrmClient::with_timeout(&state.crm_url, Duration::from_secs(30));
    if let Some(token) = token {
        crm = crm.with_user_token(token);
    }
    let existing = crm.list_mailboxes().await.map_err(crm_err)?.into_iter().find(|m| m.address.eq_ignore_ascii_case(&address));
    let id = existing.as_ref().map(|m| m.id);
    // What the team set up there stays; secrets aren't in the answer,
    // and leaving them out keeps them.
    let kept = existing.and_then(|m| serde_json::to_value(m).ok()).and_then(|v| serde_json::from_value::<MailboxInput>(v).ok());
    let mut input = match kept {
        Some(m) => MailboxInput { member_ids: None, ..m },
        None => serde_json::from_value(serde_json::json!({ "name": found.name, "address": address }))
            .map_err(|e| AppError::Internal(e.into()))?,
    };
    if mailbox_state == "waiting" && id.is_some() && found.at_service.password == PASSWORD_SET {
        input.enabled = true;
    } else {
        let password = new_password();
        let set = service.set_password(&found.domain.name, &found.name, &password).await;
        found.at_service = set.map_err(|e| refused(e, &found.display()))?;
        found.at_service = wait_for_password(service, &found).await;
        input.auth_kind = "password".into();
        (input.imap_host, input.imap_port, input.imap_tls) = (imap.host, Some(imap.port.into()), imap.security);
        (input.smtp_host, input.smtp_port, input.smtp_tls) = (smtp.host, Some(smtp.port.into()), smtp.security);
        (input.imap_user, input.smtp_user) = (login.clone(), login);
        (input.imap_password, input.smtp_password) = (Some(password.clone()), Some(password));
        // tiny-crm stops trying after a refused login, so it starts only
        // once the password is in force.
        input.enabled = found.at_service.password == PASSWORD_SET;
    }
    match id {
        Some(id) => crm.update_mailbox(id, &input).await,
        None => crm.create_mailbox(&input).await,
    }
    .map_err(crm_err)?;
    let now = if input.enabled { "connected" } else { "waiting" };
    db::set_mailbox(&state.pool, &address, now).await?;
    tracing::info!(target: "audit", log = "audit", event = "mail_address.mailbox_connected", address = %address, state = now, by = %by);
    if let Some(h) = &mut found.holder {
        h.mailbox = now.into();
    }
    Ok(found.view(state).await)
}

async fn wait_for_password(service: &Provisioner, found: &Found) -> contract::Address {
    let mut address = found.at_service.clone();
    let mut waited = Duration::ZERO;
    while address.password != PASSWORD_SET && waited < PASSWORD_WAIT {
        tokio::time::sleep(PASSWORD_WAIT / 5).await;
        waited += PASSWORD_WAIT / 5;
        if let Ok(list) = service.addresses(&found.domain.name).await {
            address = list.into_iter().find(|a| a.name == found.name).unwrap_or(address);
        }
    }
    address
}

// ---- In the background ----

/// Learn of domains we don't know, and tell everyone concerned once when
/// the addresses are going to end. One process at a time (ADR 70).
pub async fn run_due(state: &AppState) -> AppResult<()> {
    let Some(service) = &state.provisioner else { return Ok(()) };
    let Some(lease) = tiny_core::lease::acquire(&state.pool, "addresses.watch").await? else { return Ok(()) };
    let result = async {
        let Some(offer) = offer(state).await? else { return Ok(()) };
        adopt_domains(state, service).await?;
        match offer.ends_at {
            Some(at) => tell_end(state, &at).await,
            None => Ok(()),
        }
    }
    .await;
    lease.release().await;
    result
}

async fn tell_end(state: &AppState, at: &str) -> AppResult<()> {
    let day = |tr: &Tr| tiny_core::fmt::Fmt::new(tr.locale()).datetime(at);
    let key = format!("ends {at} admins");
    if !db::was_told(&state.pool, &key).await? {
        let body = |tr: &Tr| vec![tr.t_var("ends-admins-body", "time", day(tr))];
        let sent = state.auth.notify_admins(&notice(|tr| tr.t("ends-subject"), body)).await;
        match sent {
            Ok(_) => db::set_was_told(&state.pool, &key, &stamp()).await?,
            Err(e) => tracing::warn!("telling the admins that the addresses end failed: {e}"),
        }
    }
    for h in db::holders(&state.pool).await? {
        let Some(user_id) = h.user_id else { continue };
        let key = format!("ends {at} {}", h.address);
        if db::was_told(&state.pool, &key).await? {
            continue;
        }
        let (name, domain) = parse(&h.address).unwrap_or_default();
        let shown = format!("{name}@{}", display(&domain));
        let body = |tr: &Tr| {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("address", shown.clone());
            args.set("time", day(tr));
            vec![tr.t_args("ends-person-body", Some(&args)), link(&h.address)]
        };
        if tell(state, user_id, notice(|tr| tr.t("ends-subject"), body)).await {
            db::set_was_told(&state.pool, &key, &stamp()).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_what_the_contract_asks_for() {
        let (a, b) = (new_password(), new_password());
        assert!(is_valid_password(&a) && is_valid_password(&b));
        assert_ne!(a, b);
    }

    #[test]
    fn addresses_are_read_in_one_form() {
        assert_eq!(parse(" Anna@Müller.example "), Some(("anna".into(), "xn--mller-kva.example".into())));
        for bad in ["", "anna", "@example.com", "an na@example.com", "../x@example.com", "anna@localhost"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn records_become_a_setup() {
        let record = |purpose: &str, kind: &str, name: &str, value: &str| Record {
            purpose: purpose.into(),
            kind: kind.into(),
            name: name.into(),
            priority: Some(5),
            value: value.into(),
        };
        let mut d = contract::Domain {
            name: "example.com".into(),
            state: "ready".into(),
            reason: None,
            records: vec![
                record("receiving", "MX", "example.com", "MX.provider.example."),
                record("spf", "TXT", "example.com", "v=spf1 include:spf.provider.example ~all"),
                record("dkim", "CNAME", "k1._domainkey.example.com", "k1.provider.example."),
                record("dkim", "CNAME", "k1._domainkey.other.example", "x.example"),
                record("something-new", "TXT", "example.com", "x"),
            ],
            imap: None,
            smtp: None,
            webmail_url: None,
        };
        let s = setup_of(&d);
        assert_eq!(s.mx, [MxRecord { priority: 5, host: "mx.provider.example".into() }]);
        assert_eq!(s.spf, ["include:spf.provider.example"]);
        assert_eq!(s.dkim, [DkimRecord { name: "k1._domainkey".into(), kind: "cname".into(), value: "k1.provider.example".into() }]);
        d.records.push(record("spf", "TXT", "example.com", "include:ä"));
        assert_eq!(setup_of(&d).mx, [], "unusable records are left out as a whole");
    }
}
