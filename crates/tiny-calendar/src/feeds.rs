//! Subscriptions to a calendar at a secret address (ADR 83). Everyone who
//! sees a calendar can have an address of their own for it. It shows what
//! they may see at the time a program fetches it, and nothing any more
//! once their account is gone.

use jiff::{SignedDuration, Timestamp};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::security::is_token_shaped;
use tiny_core::web::random_token;

use crate::access::{Level, Reader};
use crate::convert::stamp;
use crate::person::Person;
use crate::{db, service, AppState};

/// Below this path nobody signs in; the token is the key.
pub const PREFIX: &str = "/feed/";

/// How often [`Feed::used_at`] is written at most.
const NOTED_EVERY: SignedDuration = SignedDuration::from_hours(1);

fn hash(token: &str) -> String {
    fundament_auth::token::hash(token)
}

fn not_found() -> AppError {
    AppError::NotFound("there is no calendar at this address".into())
}

fn person_of(r: &Reader) -> AppResult<i64> {
    r.person().ok_or_else(|| AppError::Forbidden("only for people".into()))
}

/// Makes the person's address for a calendar, in place of the one there
/// was. The answer is the only place the address appears.
pub async fn create(state: &AppState, by: Option<&Caller>, calendar: i64) -> AppResult<Feed> {
    let r = Reader::new(&state.pool, by).await?;
    let person = person_of(&r)?;
    r.require(calendar, Level::Busy)?;
    let token = random_token();
    let now = stamp(Timestamp::now());
    let mut tx = begin_write(&state.pool).await?;
    db::set_feed(&mut tx, calendar, person, &hash(&token), &now).await?;
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.feed_created", calendar_id = calendar, by = %label);
    let base = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "calendar").map(|a| a.public_url).unwrap_or_default();
    Ok(Feed { created_at: now, used_at: None, url: Some(format!("{}{PREFIX}{token}.ics", base.trim_end_matches('/'))) })
}

/// The address stops working at once. Also for a calendar the person no
/// longer sees.
pub async fn remove(state: &AppState, by: Option<&Caller>, calendar: i64) -> AppResult<()> {
    let r = Reader::new(&state.pool, by).await?;
    if db::delete_feed(&state.pool, calendar, person_of(&r)?).await? {
        let label = by.map(Caller::label).unwrap_or_default();
        tracing::info!(target: "audit", log = "audit", event = "calendar.feed_removed", calendar_id = calendar, by = %label);
    }
    Ok(())
}

/// The calendar behind an address, as an iCalendar file. When tiny-auth
/// can't be asked this is an error and not an empty calendar, so that
/// programs keep what they have.
pub async fn fetch(state: &AppState, token: &str, now: Timestamp) -> AppResult<String> {
    if !is_token_shaped(token) {
        return Err(not_found());
    }
    let hash = hash(token);
    let (calendar, id) = db::feed_owner(&state.pool, &hash).await?.ok_or_else(not_found)?;
    let Some(person) = Person::ask(state, id).await? else {
        db::delete_feeds_of(&state.pool, id).await?;
        return Err(not_found());
    };
    // No longer shared, or in the trash: that can change back.
    let all = service::calendars(state, Some(&person.caller)).await?;
    let shown = all.iter().find(|c| c.id == calendar).ok_or_else(not_found)?;
    let name = crate::web::calendar_label(&person.tr, shown);
    let series = person.reader.feed(calendar, &person.tr.t("busy"), now, &person.zone).await?;
    let text =
        tokio::task::spawn_blocking(move || tiny_ical::write_feed(&name, &series)).await.map_err(|e| AppError::Internal(e.into()))?;
    let before = now.checked_sub(NOTED_EVERY).unwrap_or(now);
    db::note_feed_used(&state.pool, &hash, &stamp(now), &stamp(before)).await?;
    Ok(text)
}
