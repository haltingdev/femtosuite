//! A person's calendar at Google or Microsoft, with their own sign-in
//! there. Each is an integration an admin switches on (ADR 58) and sets
//! up with an app of the organisation's own, as for mailboxes (ADR 32).
//!
//! We ask for as little as there is: from Google only when someone is
//! busy, from Microsoft the events without their text, of which we fetch
//! the hours. The sign-in follows the authorization-code flow with PKCE;
//! its state is random, works once within ten minutes, and only for whoever
//! started it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::Deserialize;
use serde_json::{json, Value};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::integrations::{enabled, SetupState};
use tiny_mail_core::oauth::{self, Provider, Tokens};
use tiny_mail_core::MailError;

use super::{integration_of, person_of, slot, Problem, Read, Settings, MAX_TIMES};
use crate::access::Reader;
use crate::convert::stamp;
use crate::db::{self, ClientRow, OutsideTime};
use crate::i18n::validation_err;
use crate::AppState;

const STATE_TTL: Duration = Duration::from_secs(600);
/// Google doesn't say how long a time span may be, so it gets short ones.
const GOOGLE_SPAN: SignedDuration = SignedDuration::from_hours(60 * 24);
/// Events in one answer of Microsoft, and answers at most.
const PER_PAGE: usize = 500;
const MAX_PAGES: usize = 40;
const MAX_FIELD: usize = 500;

pub(super) struct Pending {
    person: i64,
    kind: String,
    verifier: String,
    created: Instant,
}

pub(super) type PendingSignIns = Arc<Mutex<HashMap<String, Pending>>>;

fn client_slot(kind: &str) -> String {
    format!("outside_client:{kind}")
}

fn unknown() -> AppError {
    AppError::NotFound("no such provider".into())
}

fn provider(settings: &Settings, kind: &str, tenant: &str) -> Option<Provider> {
    let mut provider = match kind {
        OUTSIDE_GOOGLE => Provider { scopes: "https://www.googleapis.com/auth/calendar.freebusy openid email", ..Provider::google() },
        OUTSIDE_MICROSOFT => {
            let scopes = "https://graph.microsoft.com/Calendars.ReadBasic offline_access openid email";
            Provider { scopes, ..Provider::microsoft(tenant) }
        }
        _ => return None,
    };
    if let Some(url) = &settings.stand_in {
        provider.token_url = format!("{url}/token");
    }
    Some(provider)
}

/// Where the provider sends people back to; registered with the app there.
pub fn redirect_uri() -> String {
    format!("{}/outside/callback", crate::public_url())
}

// ---- Set up by an admin ----

pub struct Setup {
    pub client_id: String,
    pub has_secret: bool,
    pub tenant: String,
}

pub async fn setup(state: &AppState, kind: &str) -> AppResult<Setup> {
    let c = db::get_client(&state.pool, kind).await?.unwrap_or_default();
    Ok(Setup { client_id: c.client_id, has_secret: !c.client_secret.is_empty(), tenant: c.tenant })
}

/// An empty secret keeps the one there is.
pub async fn save_setup(state: &AppState, by: &str, kind: &str, client_id: &str, secret: &str, tenant: &str) -> AppResult<()> {
    integration_of(kind).ok_or_else(unknown)?;
    let (client_id, secret, tenant) = (client_id.trim(), secret.trim(), tenant.trim());
    let old = db::get_client(&state.pool, kind).await?.unwrap_or_default();
    if client_id.is_empty() || (secret.is_empty() && old.client_secret.is_empty()) {
        return Err(validation_err(ValidationError::new("outside-setup-incomplete")));
    }
    // The tenant becomes part of an address.
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.');
    if !tenant.chars().all(plain) || [client_id, secret, tenant].iter().any(|v| v.len() > MAX_FIELD) {
        return Err(validation_err(ValidationError::new("outside-setup-invalid")));
    }
    let client_secret =
        if secret.is_empty() { old.client_secret } else { state.outside.seal(&client_slot(kind), secret).map_err(Problem::error)? };
    db::set_client(&state.pool, kind, &ClientRow { client_id: client_id.into(), client_secret, tenant: tenant.into() }).await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.provider_set_up", kind, by);
    Ok(())
}

/// How an integration stands, for tiny-auth's overview. `None`: not ours.
pub async fn state_of(state: &AppState, integration: &str) -> AppResult<Option<SetupState>> {
    let Some(kind) = OUTSIDE_PROVIDERS.iter().find(|k| integration_of(k) == Some(integration)) else { return Ok(None) };
    let now = if !enabled(integration) {
        SetupState::OFF
    } else if !setup(state, kind).await?.has_secret {
        SetupState::SETUP
    } else if db::outside_has_problem(&state.pool, kind, Problem::Client.code()).await? {
        SetupState::ATTENTION
    } else {
        SetupState::ON
    };
    Ok(Some(SetupState { state: now.into() }))
}

/// The providers people can connect with now.
pub async fn ready(state: &AppState) -> AppResult<Vec<&'static str>> {
    let mut all = Vec::new();
    for kind in OUTSIDE_PROVIDERS {
        if integration_of(kind).is_some_and(enabled) && setup(state, kind).await?.has_secret {
            all.push(*kind);
        }
    }
    Ok(all)
}

// ---- Signing in ----

/// The page of the provider where the person agrees.
pub async fn start(state: &AppState, r: &Reader, kind: &str) -> AppResult<String> {
    let person = person_of(r)?;
    if !ready(state).await?.contains(&kind) {
        return Err(unknown());
    }
    let client = db::get_client(&state.pool, kind).await?.ok_or_else(unknown)?;
    let provider = provider(&state.outside, kind, &client.tenant).ok_or_else(unknown)?;
    let (verifier, challenge) = oauth::pkce_pair();
    let key = oauth::random_state();
    let mut pending = state.outside.pending.lock().expect("no panic while held");
    pending.retain(|_, p| p.created.elapsed() < STATE_TTL);
    pending.insert(key.clone(), Pending { person, kind: kind.into(), verifier, created: Instant::now() });
    drop(pending);
    Ok(provider.authorize_url(&client.client_id, &redirect_uri(), &key, &challenge, ""))
}

/// Back from the provider: keeps the sign-in and reads the calendar.
pub async fn finish(state: &AppState, r: &Reader, by: Option<&Caller>, key: &str, given: &str, zone: &TimeZone) -> AppResult<()> {
    let person = person_of(r)?;
    let pending = state.outside.pending.lock().expect("no panic while held").remove(key);
    let pending = pending.filter(|p| p.created.elapsed() < STATE_TTL && p.person == person);
    let pending = pending.ok_or_else(|| validation_err(ValidationError::new("outside-state-invalid")))?;
    let kind = pending.kind.as_str();
    // Switched off meanwhile.
    if !super::is_on(kind) {
        return Err(unknown());
    }
    let client = db::get_client(&state.pool, kind).await?.ok_or_else(unknown)?;
    let provider = provider(&state.outside, kind, &client.tenant).ok_or_else(unknown)?;
    let secret = state.outside.open(&client_slot(kind), &client.client_secret).map_err(Problem::error)?;
    let tokens =
        oauth::exchange_code(&state.outside.http, &provider, &client.client_id, &secret, given, &redirect_uri(), &pending.verifier).await;
    let tokens = tokens.map_err(|e| {
        tracing::warn!(kind, "a sign-in for a calendar failed: {e}");
        match problem_of(&e) {
            Problem::Client => Problem::Client.error(),
            _ => validation_err(ValidationError::new("outside-sign-in-failed")),
        }
    })?;
    let refresh =
        tokens.refresh_token.filter(|t| !t.is_empty()).ok_or_else(|| validation_err(ValidationError::new("outside-sign-in-failed")))?;
    let account = tokens
        .id_token
        .as_deref()
        .and_then(oauth::id_token_email)
        .ok_or_else(|| validation_err(ValidationError::new("outside-sign-in-failed")))?;

    let old = r.outside().await?.into_iter().find(|o| o.kind == kind && o.name == account);
    if old.is_none() {
        super::check_room(r).await?;
    }
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let (id, before) = match old {
        Some(row) => (row.id, row.secret),
        None => (db::insert_outside(&mut tx, person, kind, &account, &stamp(now)).await?, String::new()),
    };
    let sealed = state.outside.seal(&slot(id), &refresh).map_err(Problem::error)?;
    db::set_outside_secret(&mut tx, id, &before, &sealed).await?;
    let row = db::get_outside(&mut tx, id).await?.ok_or_else(unknown)?;
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.outside_added", outside_id = id, kind, by = %label);
    // A failure shows on the page, next to the calendar.
    super::read(state, &row, zone, now).await?;
    Ok(())
}

fn problem_of(e: &MailError) -> Problem {
    match e {
        MailError::Auth(why) if why.starts_with("oauth: invalid_grant") => Problem::SignedOut,
        MailError::Auth(_) => Problem::Client,
        _ => Problem::Unreachable,
    }
}

// ---- Reading ----

/// A fresh access token for a stored sign-in.
pub(super) async fn access(state: &AppState, kind: &str, refresh: &str) -> AppResult<Result<Tokens, Problem>> {
    let settings = &state.outside;
    let Some(client) = db::get_client(&state.pool, kind).await? else { return Ok(Err(Problem::Client)) };
    let Some(provider) = provider(settings, kind, &client.tenant) else { return Ok(Err(Problem::Client)) };
    let secret = match settings.open(&client_slot(kind), &client.client_secret) {
        Ok(secret) => secret,
        Err(problem) => return Ok(Err(problem)),
    };
    Ok(oauth::refresh(&settings.http, &provider, &client.client_id, &secret, refresh).await.map_err(|e| problem_of(&e)))
}

/// Sends a request and reads its JSON.
async fn ask<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder, token: &str) -> Result<T, Problem> {
    let answer = request.bearer_auth(token).send().await.map_err(|_| Problem::Unreachable)?;
    match answer.status().as_u16() {
        200 => answer.json().await.map_err(|_| Problem::Unreachable),
        401 => Err(Problem::SignedOut),
        403 => {
            // Google says so too when we ask too often.
            let body = answer.text().await.unwrap_or_default();
            let too_often = ["usageLimits", "rateLimitExceeded", "RateLimitExceeded"].iter().any(|word| body.contains(word));
            // Google's word for an API that isn't switched on in the project.
            let not_set_up = ["accessNotConfigured", "SERVICE_DISABLED"].iter().any(|word| body.contains(word));
            Err(match (not_set_up, too_often) {
                (true, _) => Problem::Client,
                (_, true) => Problem::Unreachable,
                _ => Problem::Denied,
            })
        }
        _ => Err(Problem::Unreachable),
    }
}

pub(super) async fn read(settings: &Settings, kind: &str, token: &str, window: (Timestamp, Timestamp)) -> Result<Read, Problem> {
    match kind {
        OUTSIDE_GOOGLE => google(settings, token, window).await,
        _ => microsoft(settings, token, window).await,
    }
}

async fn google(settings: &Settings, token: &str, (from, to): (Timestamp, Timestamp)) -> Result<Read, Problem> {
    #[derive(Deserialize)]
    struct Busy {
        start: String,
        end: String,
    }
    #[derive(Deserialize)]
    struct Found {
        #[serde(default)]
        busy: Vec<Busy>,
        #[serde(default)]
        errors: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Answer {
        calendars: HashMap<String, Found>,
    }
    let base = settings.stand_in.as_deref().unwrap_or("https://www.googleapis.com");
    let mut times = Vec::new();
    let mut start = from;
    while start < to {
        let end = start.saturating_add(GOOGLE_SPAN).unwrap_or(to).min(to);
        let body = json!({"timeMin": stamp(start), "timeMax": stamp(end), "items": [{"id": "primary"}]});
        let answer: Answer = ask(settings.http.post(format!("{base}/calendar/v3/freeBusy")).json(&body), token).await?;
        let found = answer.calendars.into_values().next().ok_or(Problem::Unreachable)?;
        if !found.errors.is_empty() {
            return Err(Problem::Unreachable);
        }
        for b in found.busy {
            let (Ok(first), Ok(last)) = (b.start.parse::<Timestamp>(), b.end.parse::<Timestamp>()) else {
                return Err(Problem::Unreachable);
            };
            // Cut in two where one span ends and the next begins.
            match times.last_mut() {
                Some(OutsideTime { ends_at, .. }) if stamp(first) == stamp(start) && *ends_at == stamp(start) => *ends_at = stamp(last),
                _ if first < last => times.push(OutsideTime { starts_at: stamp(first), ends_at: stamp(last), all_day: false }),
                _ => {}
            }
        }
        start = end;
    }
    Ok((times, 0))
}

async fn microsoft(settings: &Settings, token: &str, (from, to): (Timestamp, Timestamp)) -> Result<Read, Problem> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct At {
        date_time: String,
        time_zone: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Item {
        start: At,
        end: At,
        #[serde(default)]
        show_as: String,
        #[serde(default)]
        is_all_day: bool,
        #[serde(default)]
        is_cancelled: bool,
    }
    #[derive(Deserialize)]
    struct Page {
        value: Vec<Value>,
        #[serde(rename = "@odata.nextLink")]
        next: Option<String>,
    }
    let base = settings.stand_in.as_deref().unwrap_or("https://graph.microsoft.com");
    let query = oauth::form_encode(&[
        ("startDateTime", &stamp(from)),
        ("endDateTime", &stamp(to)),
        ("$select", "start,end,showAs,isAllDay,isCancelled"),
        ("$top", &PER_PAGE.to_string()),
    ]);
    let mut url = format!("{base}/v1.0/me/calendarView?{query}");
    let (mut times, mut skipped) = (Vec::new(), 0);
    for _ in 0..MAX_PAGES {
        let request = settings.http.get(&url).header("Prefer", "outlook.timezone=\"UTC\"");
        let page: Page = ask(request, token).await?;
        for item in page.value {
            let Ok(item) = serde_json::from_value::<Item>(item) else {
                skipped += 1;
                continue;
            };
            if item.is_cancelled || matches!(item.show_as.as_str(), "free" | "workingElsewhere") {
                continue;
            }
            // We asked for UTC; anything else would be hours off.
            if [&item.start, &item.end].iter().any(|at| at.time_zone != "UTC") {
                skipped += 1;
                continue;
            }
            let (Ok(start), Ok(end)) = (item.start.date_time.parse::<DateTime>(), item.end.date_time.parse::<DateTime>()) else {
                skipped += 1;
                continue;
            };
            let instant = |at: DateTime| TimeZone::UTC.to_timestamp(at).map(stamp).unwrap_or_default();
            let (starts_at, ends_at) =
                if item.is_all_day { (start.date().to_string(), end.date().to_string()) } else { (instant(start), instant(end)) };
            if starts_at < ends_at {
                times.push(OutsideTime { starts_at, ends_at, all_day: item.is_all_day });
            }
        }
        if times.len() > 2 * MAX_TIMES {
            return Err(Problem::TooLarge);
        }
        let Some(next) = page.next else { return Ok((times, skipped)) };
        // The token goes nowhere else.
        if !next.starts_with(&format!("{base}/")) {
            return Err(Problem::Unreachable);
        }
        url = next;
    }
    Err(Problem::TooLarge)
}
