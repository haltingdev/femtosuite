//! Reading photos and PDFs of receipts with a provider's model (ADR 103): an
//! integration that is off until an admin switches it on, with the
//! organisation's own key.
//!
//! Every request costs money and shows a receipt to another company. So
//! one goes out only when a person asks for that file, has agreed to
//! where it goes, and is within the limits. [`reserve`] counts it before it
//! is sent. What comes back is a suggestion; saving it is up to the person.

pub mod answer;
mod pages;
pub mod provider;

use std::sync::Arc;
use std::time::Duration;

use sqlx::SqlitePool;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::integrations::{enabled, SetupState, RECEIPT_READING};
use tiny_core::net::InternalHosts;
use tiny_core::seal::Sealer;
use tiny_core::settings::Settings;
use tokio::sync::Semaphore;

use crate::access::Person;
use crate::i18n::{tr_en, validation_err};
use crate::service::{self, coded, conflict};
use crate::{db, AppState};
use provider::{Kind, Problem, Provider};

const KEY: &str = "TINY_BOOKS_SECRET_KEY";
const KEY_LABEL: &str = "tiny-books secrets v1";
const SLOT: &str = "reading:api_key";
const MAX_FIELD: usize = 500;

/// The setting that puts the hint on the receipt page away.
const HINT_HIDDEN: &str = "reading_hint_hidden";

/// Pages, because that is what providers charge for.
pub const MONTH_LIMIT: i64 = 200;
pub const DAY_LIMIT: i64 = 50;
/// Of one PDF.
pub const PAGES: i64 = 10;
pub const MAX_PAGES: i64 = 20;
pub const MAX_MONTH_LIMIT: i64 = 10_000;
pub const MAX_DAY_LIMIT: i64 = 1_000;
/// A file that failed this often isn't tried again.
const TRIES: i64 = 3;
/// Requests at once, and how long one waits for its turn.
const AT_ONCE: usize = 2;
const WAIT: Duration = Duration::from_secs(20);

/// What reading receipts needs from the environment.
#[derive(Clone)]
pub struct Reading {
    /// `None`: no key can be stored.
    pub secret: Option<Sealer>,
    pub hosts: InternalHosts,
    /// Mistral's address; tests put a stand-in here.
    pub mistral_url: String,
    slots: Arc<Semaphore>,
}

impl Reading {
    pub fn new(secret: Option<Sealer>, hosts: InternalHosts) -> Self {
        Self { secret, hosts, mistral_url: provider::MISTRAL_URL.into(), slots: Arc::new(Semaphore::new(AT_ONCE)) }
    }

    pub fn from_env() -> Result<Self, String> {
        Ok(Self::new(Sealer::from_env(KEY, KEY_LABEL)?, InternalHosts::from_env()))
    }

    /// With a stand-in for Mistral (tests).
    pub fn for_tests(secret: &str, mistral_url: &str) -> Result<Self, String> {
        let secret = Sealer::new(KEY, KEY_LABEL, secret)?;
        Ok(Self { mistral_url: mistral_url.into(), ..Self::new(Some(secret), InternalHosts::Allow) })
    }
}

/// The setup as stored.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Setup {
    provider: String,
    pub url: String,
    pub model: String,
    key_sealed: String,
    pub month_limit: i64,
    pub day_limit: i64,
    pub max_pages: i64,
    /// Why nothing is sent; empty: all is well.
    pub problem: String,
}

impl Setup {
    pub fn kind(&self) -> Kind {
        Kind::from_id(&self.provider).unwrap_or(Kind::Mistral)
    }

    fn base(&self, reading: &Reading) -> String {
        match self.kind() {
            Kind::Mistral => reading.mistral_url.clone(),
            Kind::Chat => self.url.clone(),
        }
    }

    /// Where receipts go.
    pub fn host(&self, reading: &Reading) -> String {
        provider::host_of(&self.base(reading))
    }

    fn provider(&self, reading: &Reading) -> Option<Provider> {
        let key = reading.secret.as_ref()?.open(SLOT, &self.key_sealed)?;
        Some(Provider { kind: self.kind(), base: self.base(reading), model: self.model.clone(), key, hosts: reading.hosts })
    }
}

pub async fn setup(pool: &SqlitePool) -> Result<Option<Setup>, sqlx::Error> {
    sqlx::query_as("SELECT provider, url, model, key_sealed, month_limit, day_limit, max_pages, problem FROM reading_setup")
        .fetch_optional(pool)
        .await
}

/// Fails when a stored key can't be opened, as tiny-crm and tiny-calendar
/// do: starting anyway would only show later that nothing works.
pub async fn startup_check(state: &AppState) -> Result<(), String> {
    let Some(stored) = setup(&state.pool).await.map_err(|e| e.to_string())? else { return Ok(()) };
    match (&state.reading.secret, stored.provider(&state.reading)) {
        (_, Some(_)) => Ok(()),
        (None, None) => Err(format!("{KEY} is not set, but a provider's key for reading receipts is stored with it")),
        (Some(_), None) => Err(format!("the provider's key for reading receipts can't be decrypted (was {KEY} changed?)")),
    }
}

/// How the integration stands, for tiny-auth's overview.
pub async fn state_of(state: &AppState) -> AppResult<SetupState> {
    let now = match setup(&state.pool).await? {
        _ if !enabled(RECEIPT_READING) => SetupState::OFF,
        None => SetupState::SETUP,
        Some(s) if !s.problem.is_empty() => SetupState::ATTENTION,
        Some(_) => SetupState::ON,
    };
    Ok(SetupState { state: now.into() })
}

/// What the settings page sends.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct SetupInput {
    pub provider: String,
    pub url: String,
    pub model: String,
    /// Empty: the stored one stays.
    pub key: String,
    pub month_limit: String,
    pub day_limit: String,
    pub max_pages: String,
}

fn limit(text: &str, max: i64) -> AppResult<i64> {
    let n = text.trim().parse().ok().filter(|n| (1..=max).contains(n));
    n.ok_or_else(|| validation_err(ValidationError::new("reading-limit-invalid").arg("max", max.to_string())))
}

pub async fn save_setup(state: &AppState, who: &Person, input: &SetupInput) -> AppResult<()> {
    who.require_manage()?;
    let reading = &state.reading;
    let secret = reading.secret.as_ref().ok_or_else(|| coded("reading-no-secret"))?;
    let kind = Kind::from_id(&input.provider).ok_or_else(|| AppError::BadRequest("unknown provider".into()))?;
    let url = match kind {
        Kind::Mistral => String::new(),
        Kind::Chat => {
            let url = provider::base_url(&input.url, reading.hosts).ok_or_else(|| coded("reading-url-invalid"))?;
            let host = tiny_core::net::url_host_port(&url).map(|(host, _)| host).unwrap_or_default();
            tiny_core::net::check_at_save(&host, reading.hosts).await.map_err(|_| coded("reading-url-internal"))?;
            url
        }
    };
    let model = match (input.model.trim(), kind) {
        ("", Kind::Mistral) => provider::MISTRAL_MODEL,
        ("", Kind::Chat) => return Err(coded("reading-model-required")),
        (model, _) => model,
    };
    let key = input.key.trim();
    if model.len() > MAX_FIELD || model.chars().any(char::is_control) || key.len() > MAX_FIELD || !key.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(coded("reading-key-invalid"));
    }
    let (month_limit, day_limit) = (limit(&input.month_limit, MAX_MONTH_LIMIT)?, limit(&input.day_limit, MAX_DAY_LIMIT)?);
    let max_pages = limit(&input.max_pages, MAX_PAGES)?;

    let old = setup(&state.pool).await?;
    let key_sealed = match old {
        _ if !key.is_empty() => secret.seal(SLOT, key),
        // The stored key goes only where it was meant to go.
        Some(old) if old.kind() == kind && old.url == url => old.key_sealed,
        _ => return Err(coded("reading-key-required")),
    };
    let new = Setup {
        provider: kind.id().into(),
        url,
        model: model.into(),
        key_sealed,
        month_limit,
        day_limit,
        max_pages,
        problem: String::new(),
    };
    let ready = new.provider(reading).ok_or_else(|| coded("reading-key-required"))?;
    ready.check().await.map_err(|p| coded(p.code()))?;
    sqlx::query(
        "INSERT OR REPLACE INTO reading_setup (id, provider, url, model, key_sealed, month_limit, day_limit, max_pages, saved_by) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&new.provider)
    .bind(&new.url)
    .bind(&new.model)
    .bind(&new.key_sealed)
    .bind(new.month_limit)
    .bind(new.day_limit)
    .bind(new.max_pages)
    .bind(&who.label)
    .execute(&state.pool)
    .await?;
    let host = new.host(reading);
    tracing::info!(target: "audit", log = "audit", event = "reading.set_up", %host, month_limit, day_limit, max_pages, by = %who.label);
    Ok(())
}

/// Forget the key. What was read stays.
pub async fn remove_setup(state: &AppState, who: &Person) -> AppResult<()> {
    who.require_manage()?;
    sqlx::query("DELETE FROM reading_setup").execute(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "reading.key_removed", by = %who.label);
    Ok(())
}

pub async fn hint_hidden(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    Ok(Settings::load(pool).await?.flag(HINT_HIDDEN, false))
}

pub async fn hide_hint(state: &AppState, who: &Person) -> AppResult<()> {
    who.require_manage()?;
    tiny_core::settings::save(&state.pool, "books", &[(HINT_HIDDEN, "true".into())], &who.label).await?;
    Ok(())
}

// ---- Limits ----

const MONTH: &str = "strftime('%Y-%m-01T00:00:00.000Z', 'now')";
const DAY: &str = "strftime('%Y-%m-%dT00:00:00.000Z', 'now')";

/// Pages sent this month, by everyone.
pub async fn used(conn: &mut sqlx::SqliteConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(pages), 0) FROM readings WHERE at >= {MONTH}")))
        .fetch_one(conn)
        .await
}

/// Why this many pages of a file can't be sent now, as a message; `None`: it can.
pub async fn refused(
    conn: &mut sqlx::SqliteConnection,
    s: &Setup,
    who: &Person,
    sha256: &str,
    pages: i64,
) -> Result<Option<ValidationError>, sqlx::Error> {
    if used(conn).await? + pages > s.month_limit {
        return Ok(Some(ValidationError::new("reading-month-limit").arg("max", s.month_limit.to_string())));
    }
    let today = sqlx::AssertSqlSafe(format!("SELECT COALESCE(SUM(pages), 0) FROM readings WHERE at >= {DAY} AND person_id IS ?"));
    let today: i64 = sqlx::query_scalar(today).bind(who.id).fetch_one(&mut *conn).await?;
    if today + pages > s.day_limit {
        return Ok(Some(ValidationError::new("reading-day-limit").arg("max", s.day_limit.to_string())));
    }
    // One that is still running after two minutes was cut off.
    let (running, tries): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(state = 'running' AND at >= strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 minutes')), 0), COUNT(*)
         FROM readings WHERE sha256 = ? AND state <> 'read'",
    )
    .bind(sha256)
    .fetch_one(conn)
    .await?;
    Ok(match (running, tries) {
        (1.., _) => Some(ValidationError::new("reading-running")),
        (_, TRIES..) => Some(ValidationError::new("reading-tried")),
        _ => None,
    })
}

/// Check the limits and count the request, in one step: two people at the
/// last free place don't both get it.
async fn reserve(state: &AppState, s: &Setup, who: &Person, sha256: &str, pages: i64, host: &str) -> AppResult<i64> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    if let Some(e) = refused(&mut tx, s, who, sha256, pages).await? {
        let message = tr_en().t_code(e.code, &e.args);
        return Err(AppError::conflict_coded(e.code, e.args, message));
    }
    let id = sqlx::query("INSERT INTO readings (person_id, sha256, pages, host) VALUES (?, ?, ?, ?)")
        .bind(who.id)
        .bind(sha256)
        .bind(pages)
        .bind(host)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    tx.commit().await?;
    Ok(id)
}

// ---- Reading ----

pub fn can_be_read(r: &Receipt) -> bool {
    r.file_id.is_some() && matches!(r.content_type.as_str(), "image/jpeg" | "image/png" | "application/pdf")
}

pub async fn agreed(pool: &SqlitePool, who: &Person, host: &str) -> Result<bool, sqlx::Error> {
    let sql = "SELECT EXISTS (SELECT 1 FROM reading_consents WHERE person_id = ? AND host = ?)";
    sqlx::query_scalar(sql).bind(who.id.unwrap_or(0)).bind(host).fetch_one(pool).await
}

/// What the form suggests for this receipt.
pub async fn suggested(pool: &SqlitePool, id: i64) -> Result<Option<ReadSuggestion>, sqlx::Error> {
    let data: Option<String> =
        sqlx::query_scalar("SELECT data FROM receipt_suggestions WHERE receipt_id = ?").bind(id).fetch_optional(pool).await?;
    Ok(data.and_then(|d| serde_json::from_str(&d).ok()))
}

/// A person saved the receipt, or its file changed: from now on only what
/// is on it counts.
pub async fn forget_suggestion(conn: &mut sqlx::SqliteConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM receipt_suggestions WHERE receipt_id = ?").bind(id).execute(conn).await?;
    Ok(())
}

/// Have the original of a receipt read.
pub async fn read(state: &AppState, who: &Person, id: i64, input: &ReadReceipt) -> AppResult<ReadSuggestion> {
    let r = service::get(state, who, id).await?;
    if !service::may_edit(who, &r) {
        return Err(conflict("receipt-closed"));
    }
    if !can_be_read(&r) {
        return Err(coded("reading-only"));
    }
    let ready = if enabled(RECEIPT_READING) { setup(&state.pool).await? } else { None };
    let s = ready.ok_or_else(|| conflict("reading-off"))?;
    if !s.problem.is_empty() {
        return Err(conflict("reading-paused"));
    }
    let host = s.host(&state.reading);
    if input.agree_to_host.as_deref() == Some(host.as_str()) {
        let sql = "INSERT OR IGNORE INTO reading_consents (person_id, host) VALUES (?, ?)";
        sqlx::query(sql).bind(who.id.unwrap_or(0)).bind(&host).execute(&state.pool).await?;
    } else if !agreed(&state.pool, who, &host).await? {
        return Err(conflict("reading-agree-first"));
    }

    // The same file was read before, as far as we would read it now: that
    // answer costs nothing.
    let known: Option<String> = sqlx::query_scalar("SELECT data FROM readings WHERE sha256 = ? AND state = 'read' ORDER BY id DESC")
        .bind(&r.sha256)
        .fetch_optional(&state.pool)
        .await?;
    let max_pages = usize::try_from(s.max_pages).unwrap_or(1);
    let known = known.and_then(|d| serde_json::from_str::<ReadSuggestion>(&d).ok());
    if let Some(found) = known.filter(|k| k.pages_read >= k.pages_total.min(max_pages)) {
        suggest(state, who, id, &found).await?;
        return Ok(found);
    }

    // Before the file is fetched and opened, which is work too.
    if let Some(e) = refused(&mut *state.pool.acquire().await?, &s, who, &r.sha256, 1).await? {
        let message = tr_en().t_code(e.code, &e.args);
        return Err(AppError::conflict_coded(e.code, e.args, message));
    }
    let slot = tokio::time::timeout(WAIT, state.reading.slots.clone().acquire_owned()).await;
    let Ok(Ok(slot)) = slot else { return Err(conflict("reading-problem-busy")) };
    let ask = s.provider(&state.reading).ok_or_else(|| conflict("reading-paused"))?;
    let content = service::download(state, who, &r).await?;
    let pages = pages::prepare(content, max_pages).await.ok_or_else(|| conflict("reading-not-opened"))?;
    let reading = reserve(state, &s, who, &r.sha256, pages.sent.len() as i64, &host).await?;

    // On its own, so that the answer that was paid for is kept when the
    // person closes the page.
    let (state, who) = (state.clone(), who.clone());
    let work = tokio::spawn(async move {
        let _slot = slot;
        let today = jiff::tz::TimeZone::UTC.to_datetime(jiff::Timestamp::now()).date();
        let found = ask.read(&pages.sent).await;
        let count = (pages.sent.len(), pages.total);
        let found = found.and_then(|a| answer::suggestion(&a, today, &host, count).ok_or(Problem::Unreadable));
        let (outcome, data) = match &found {
            Ok(found) => ("read", serde_json::to_string(found).unwrap_or_default()),
            Err(_) => ("failed", String::new()),
        };
        sqlx::query("UPDATE readings SET state = ?, data = ? WHERE id = ?")
            .bind(outcome)
            .bind(data)
            .bind(reading)
            .execute(&state.pool)
            .await?;
        tracing::info!(target: "audit", log = "audit", event = "receipt.sent_to_read", receipt_id = id, %host, pages = count.0, outcome, by = %who.label);
        match found {
            Ok(found) => {
                suggest(&state, &who, id, &found).await?;
                Ok(found)
            }
            Err(problem) => {
                if problem.needs_person() {
                    // Not a setup that was saved while this was on its way.
                    let sql = "UPDATE reading_setup SET problem = ? WHERE key_sealed = ? AND model = ?";
                    sqlx::query(sql).bind(problem.code()).bind(&s.key_sealed).bind(&s.model).execute(&state.pool).await?;
                }
                Err(conflict(problem.code()))
            }
        }
    });
    work.await.map_err(|e| AppError::Internal(e.into()))?
}

/// Put what was read next to the receipt, unless it was checked, set aside
/// or deleted in the meantime.
async fn suggest(state: &AppState, who: &Person, id: i64, found: &ReadSuggestion) -> AppResult<()> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let r = db::get(&mut tx, who, id).await.map_err(service::not_found)?;
    if !service::may_edit(who, &r) {
        return Err(conflict("receipt-closed"));
    }
    let data = serde_json::to_string(found).unwrap_or_default();
    sqlx::query("INSERT OR REPLACE INTO receipt_suggestions (receipt_id, data) VALUES (?, ?)")
        .bind(id)
        .bind(data)
        .execute(&mut *tx)
        .await?;
    let change = Change { field: "read-by".into(), from: String::new(), to: found.host.clone() };
    db::add_event(&mut tx, id, &who.label, "read_by_model", &[change]).await?;
    tx.commit().await?;
    Ok(())
}
