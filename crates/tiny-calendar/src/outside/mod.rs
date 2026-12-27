//! Calendars people keep elsewhere, as taken time in their own (ADR 95):
//! one at a secret address (`address`), or one at Google or Microsoft
//! with their own sign-in there (`accounts`).
//!
//! Only hours are kept. They show wherever the person's own calendar
//! says when they are busy; nothing is written to the other side.

pub mod accounts;
mod address;

use std::sync::Arc;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::integrations::{enabled, GOOGLE_CALENDAR, MICROSOFT_CALENDAR};
use tiny_core::net::InternalHosts;
use tiny_core::seal::Sealer;

use crate::access::Reader;
use crate::convert::stamp;
use crate::db::{self, OutsideRow, OutsideTime};
use crate::i18n::validation_err;
use crate::person::Person;
use crate::AppState;

const KEY: &str = "TINY_CALENDAR_SECRET_KEY";
const KEY_LABEL: &str = "tiny-calendar secrets v1";

/// How far back and ahead a calendar is read.
const BACK: SignedDuration = SignedDuration::from_hours(31 * 24);
const AHEAD: SignedDuration = SignedDuration::from_hours(366 * 24);
/// How often: a file is large and often made anew only every few hours.
const ADDRESS_EVERY: SignedDuration = SignedDuration::from_hours(1);
const ACCOUNT_EVERY: SignedDuration = SignedDuration::from_mins(15);
/// After a failure that may pass, in minutes; the last one repeats.
const PAUSES: [i64; 4] = [5, 15, 60, 180];
/// After one that only a person can do something about.
const LONG_PAUSE: SignedDuration = SignedDuration::from_hours(12);
/// Most hours kept of one calendar.
const MAX_TIMES: usize = 5_000;
/// Most calendars read in one round, and at once.
const PER_ROUND: i64 = 200;
const AT_ONCE: usize = 8;

/// What the outside calendars need from the environment.
#[derive(Clone)]
pub struct Settings {
    /// `None`: addresses and sign-ins can't be stored.
    pub key: Option<Sealer>,
    pub hosts: InternalHosts,
    pub http: reqwest::Client,
    /// Stands in for Google and Microsoft (tests).
    pub stand_in: Option<String>,
    pending: accounts::PendingSignIns,
}

impl Settings {
    pub fn new(key: Option<Sealer>, hosts: InternalHosts) -> Self {
        let http = reqwest::Client::builder().timeout(address::TIMEOUT).redirect(reqwest::redirect::Policy::none());
        let http = http.build().expect("build reqwest client");
        Self { key, hosts, http, stand_in: None, pending: Arc::default() }
    }

    pub fn from_env() -> Result<Self, String> {
        Ok(Self::new(Sealer::from_env(KEY, KEY_LABEL)?, InternalHosts::from_env()))
    }

    /// With a key made of any value (tests).
    pub fn with_key(value: &str, hosts: InternalHosts) -> Result<Self, String> {
        Ok(Self::new(Some(Sealer::new(KEY, KEY_LABEL, value)?), hosts))
    }

    fn open(&self, slot: &str, sealed: &str) -> Result<String, Problem> {
        self.key.as_ref().and_then(|k| k.open(slot, sealed)).ok_or(Problem::Key)
    }

    fn seal(&self, slot: &str, plain: &str) -> Result<String, Problem> {
        Ok(self.key.as_ref().ok_or(Problem::Key)?.seal(slot, plain))
    }
}

fn slot(id: i64) -> String {
    format!("outside:{id}")
}

/// Fails when something stored can't be opened: starting anyway would only
/// show it as a row of broken calendars.
pub async fn startup_check(state: &AppState) -> Result<(), String> {
    for (slot, sealed) in db::sealed(&state.pool).await.map_err(|e| e.to_string())? {
        if state.outside.open(&slot, &sealed).is_err() {
            return Err(match state.outside.key {
                None => format!("{KEY} is not set, but calendars of other providers are stored with it"),
                Some(_) => format!("{slot} can't be decrypted (was {KEY} changed?)"),
            });
        }
    }
    Ok(())
}

/// Why a calendar couldn't be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// May pass by itself.
    Unreachable,
    /// The address doesn't exist (any more).
    Gone,
    /// Something is there, but no calendar.
    NoCalendar,
    TooLarge,
    /// An address inside the server's own network.
    Internal,
    /// One of our own addresses.
    Own,
    /// Not `https`, or no address at all.
    Address,
    /// The key is missing or another one.
    Key,
    /// The person has to sign in with the provider again.
    SignedOut,
    /// The provider knows the person but refuses.
    Denied,
    /// The provider doesn't accept the organisation's app.
    Client,
}

impl Problem {
    #[cfg(test)]
    const ALL: [Problem; 11] = [
        Self::Unreachable,
        Self::Gone,
        Self::NoCalendar,
        Self::TooLarge,
        Self::Internal,
        Self::Own,
        Self::Address,
        Self::Key,
        Self::SignedOut,
        Self::Denied,
        Self::Client,
    ];

    /// The code of its message; stored with the calendar.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unreachable => "outside-unreachable",
            Self::Gone => "outside-gone",
            Self::NoCalendar => "outside-no-calendar",
            Self::TooLarge => "outside-too-large",
            Self::Internal => "outside-internal",
            Self::Own => "outside-own",
            Self::Address => "outside-address-invalid",
            Self::Key => "outside-no-key",
            Self::SignedOut => "outside-signed-out",
            Self::Denied => "outside-denied",
            Self::Client => "outside-client",
        }
    }

    fn error(self) -> AppError {
        validation_err(ValidationError::new(self.code()))
    }
}

/// The integration a kind belongs to; none for an address.
pub fn integration_of(kind: &str) -> Option<&'static str> {
    match kind {
        OUTSIDE_GOOGLE => Some(GOOGLE_CALENDAR),
        OUTSIDE_MICROSOFT => Some(MICROSOFT_CALENDAR),
        _ => None,
    }
}

/// Whether calendars of this kind are read and shown.
pub fn is_on(kind: &str) -> bool {
    integration_of(kind).is_none_or(enabled)
}

/// What was read, and how many events were beyond us.
type Read = (Vec<OutsideTime>, usize);

fn window(now: Timestamp) -> (Timestamp, Timestamp) {
    (now.saturating_sub(BACK).unwrap_or(now), now.saturating_add(AHEAD).unwrap_or(now))
}

fn tidy(mut times: Vec<OutsideTime>) -> Result<Vec<OutsideTime>, Problem> {
    times.sort_unstable();
    times.dedup();
    if times.len() > MAX_TIMES {
        return Err(Problem::TooLarge);
    }
    Ok(times)
}

/// Reads a calendar and keeps what it takes. `Ok(None)`: it was removed
/// or connected anew meanwhile.
async fn read(state: &AppState, row: &OutsideRow, zone: &TimeZone, now: Timestamp) -> AppResult<Option<Problem>> {
    let mut secret = row.secret.clone();
    let found = match state.outside.open(&slot(row.id), &row.secret) {
        Err(problem) => Err(problem),
        Ok(plain) if row.kind == OUTSIDE_ADDRESS => address::read(&state.outside, &plain, zone, window(now)).await,
        Ok(plain) => match accounts::access(state, &row.kind, &plain).await? {
            Err(problem) => Err(problem),
            Ok(tokens) => {
                // Microsoft hands out a new one each time.
                if let Some(new) = tokens.refresh_token.as_deref().filter(|new| !new.is_empty() && *new != plain) {
                    if let Ok(sealed) = state.outside.seal(&slot(row.id), new) {
                        let mut tx = begin_write(&state.pool).await?;
                        if !db::set_outside_secret(&mut tx, row.id, &secret, &sealed).await? {
                            return Ok(None);
                        }
                        tx.commit().await?;
                        secret = sealed;
                    }
                }
                accounts::read(&state.outside, &row.kind, &tokens.access_token, window(now)).await
            }
        },
    };
    let after = |pause: SignedDuration| stamp(now.saturating_add(pause).unwrap_or(now));
    match found.and_then(|(times, skipped)| Ok((tidy(times)?, skipped))) {
        Ok((times, skipped)) => {
            let next = after(if row.kind == OUTSIDE_ADDRESS { ADDRESS_EVERY } else { ACCOUNT_EVERY });
            let mut tx = begin_write(&state.pool).await?;
            db::set_outside_times(&mut tx, row.id, &secret, &times, skipped as i64, &stamp(now), &next).await?;
            tx.commit().await?;
            Ok(None)
        }
        Err(problem) => {
            let pause = match problem {
                Problem::Unreachable => {
                    let nth = usize::try_from(row.tries).unwrap_or(0).min(PAUSES.len() - 1);
                    SignedDuration::from_mins(PAUSES[nth])
                }
                _ => LONG_PAUSE,
            };
            db::set_outside_problem(&state.pool, row.id, &secret, problem.code(), &after(pause)).await?;
            tracing::warn!(outside_id = row.id, kind = %row.kind, problem = problem.code(), "an outside calendar can't be read");
            Ok(Some(problem))
        }
    }
}

// ---- What a person does ----

fn person_of(r: &Reader) -> AppResult<i64> {
    // Guests have no calendar of their own that could be busy.
    r.person().filter(|_| r.own_calendar().is_some()).ok_or_else(|| AppError::Forbidden("this needs a calendar of one's own".into()))
}

fn not_found() -> AppError {
    AppError::NotFound("outside calendar not found".into())
}

fn show(row: &OutsideRow) -> OutsideCalendar {
    OutsideCalendar {
        id: row.id,
        kind: row.kind.clone(),
        name: row.name.clone(),
        created_at: row.created_at.clone(),
        fetched_at: row.fetched_at.clone(),
        problem: Some(row.problem.clone()).filter(|p| !p.is_empty()),
        skipped: row.skipped,
    }
}

pub async fn list(r: &Reader) -> AppResult<Vec<OutsideCalendar>> {
    person_of(r)?;
    Ok(r.outside().await?.iter().map(show).collect())
}

async fn check_room(r: &Reader) -> AppResult<()> {
    if r.outside().await?.len() >= MAX_OUTSIDE {
        return Err(validation_err(ValidationError::new("outside-too-many").arg("max", MAX_OUTSIDE.to_string())));
    }
    Ok(())
}

/// Adds the calendar at an address, if there is one.
pub async fn add_address(
    state: &AppState,
    r: &Reader,
    by: Option<&Caller>,
    new: &NewOutsideCalendar,
    zone: &TimeZone,
) -> AppResult<OutsideCalendar> {
    let person = person_of(r)?;
    validate_name(&new.name).map_err(validation_err)?;
    check_room(r).await?;
    let url = address::clean(&new.address).ok_or_else(|| Problem::Address.error())?;
    if state.outside.key.is_none() {
        return Err(Problem::Key.error());
    }
    // Before anything is kept, so that a slip of the pen shows at once.
    let now = Timestamp::now();
    let (times, skipped) = address::read(&state.outside, &url, zone, window(now)).await.map_err(Problem::error)?;
    let times = tidy(times).map_err(Problem::error)?;
    let next = stamp(now.saturating_add(ADDRESS_EVERY).unwrap_or(now));
    let mut tx = begin_write(&state.pool).await?;
    let id = db::insert_outside(&mut tx, person, OUTSIDE_ADDRESS, new.name.trim(), &stamp(now)).await?;
    let sealed = state.outside.seal(&slot(id), &url).map_err(Problem::error)?;
    db::set_outside_secret(&mut tx, id, "", &sealed).await?;
    db::set_outside_times(&mut tx, id, &sealed, &times, skipped as i64, &stamp(now), &next).await?;
    let row = db::get_outside(&mut tx, id).await?.ok_or_else(not_found)?;
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.outside_added", outside_id = id, kind = OUTSIDE_ADDRESS, by = %label);
    Ok(show(&row))
}

/// Reads it now instead of at its next turn.
pub async fn refresh(state: &AppState, r: &Reader, id: i64, zone: &TimeZone) -> AppResult<OutsideCalendar> {
    person_of(r)?;
    let find = |all: Vec<OutsideRow>| all.into_iter().find(|o| o.id == id).ok_or_else(not_found);
    let row = find(r.outside().await?)?;
    if is_on(&row.kind) {
        read(state, &row, zone, Timestamp::now()).await?;
    }
    Ok(show(&find(r.outside().await?)?))
}

pub async fn remove(state: &AppState, r: &Reader, by: Option<&Caller>, id: i64) -> AppResult<()> {
    if !db::delete_outside(&state.pool, person_of(r)?, id).await? {
        return Err(not_found());
    }
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.outside_removed", outside_id = id, by = %label);
    Ok(())
}

// ---- The job ----

async fn turn(state: &AppState, row: &OutsideRow, now: Timestamp) -> AppResult<()> {
    let later = stamp(now.saturating_add(ACCOUNT_EVERY).unwrap_or(now));
    if !is_on(&row.kind) {
        return Ok(db::wait_outside(&state.pool, row.id, &later).await?);
    }
    match Person::ask(state, row.person_id).await {
        Ok(Some(person)) => read(state, row, &person.zone, now).await.map(|_| ()),
        // Their account is gone, and with it the right to read this.
        Ok(None) => Ok(db::delete_outside_of(&state.pool, row.person_id).await?),
        Err(e) => {
            db::wait_outside(&state.pool, row.id, &later).await?;
            Err(e)
        }
    }
}

/// Reads everything whose turn it is.
pub async fn run(state: &AppState, now: Timestamp) -> AppResult<()> {
    let due = db::outside_due(&state.pool, &stamp(now), PER_ROUND).await?;
    for some in due.chunks(AT_ONCE) {
        let mut turns = tokio::task::JoinSet::new();
        for row in some.iter().cloned() {
            let state = state.clone();
            turns.spawn(async move {
                if let Err(e) = turn(&state, &row, now).await {
                    tracing::warn!(outside_id = row.id, "reading an outside calendar has to wait: {e}");
                }
            });
        }
        turns.join_all().await;
    }
    Ok(())
}

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(60));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if !tiny_core::features::job_may_run("calendar").await {
                continue;
            }
            match tiny_core::lease::acquire(&state.pool, "outside").await {
                Ok(Some(lease)) => {
                    if let Err(e) = run(&state, Timestamp::now()).await {
                        tracing::warn!("reading outside calendars failed: {e}");
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for outside calendars failed: {e}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_core::i18n::ftl_keys;

    #[test]
    fn every_problem_has_its_words() {
        for ftl in [crate::i18n::CALENDAR_FTL_EN, crate::i18n::CALENDAR_FTL_DE] {
            let keys = ftl_keys(ftl);
            for problem in Problem::ALL {
                assert!(keys.contains(problem.code()), "{}", problem.code());
            }
        }
    }
}
