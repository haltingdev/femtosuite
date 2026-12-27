//! Invitations (ADR 93). Whoever may change an event invites colleagues
//! and people outside. Nothing enters a calendar by itself: a colleague who
//! accepts gets a copy in their own calendar, which follows the event, so
//! that their phone, their busy times and their reminders need to know
//! nothing of invitations. Someone outside gets a mail with the event and
//! an address to answer at.
//!
//! The mails go out from a job and not from the request, a minute after a
//! change, so that several changes in a row are one mail.

use std::collections::HashMap;
use std::time::Duration;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use sqlx::SqliteConnection;
use tiny_auth_client::api::{UserNotice, UserSummary, MAX_NOTICE_SUBJECT};
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_core::i18n::{default_locale, Tr};
use tiny_core::web::random_token;
use tiny_crm_client::TinyCrmClient;
use tiny_ical::{GuestChange, Method, Party, Series};

use crate::access::{self, series_of, Reader};
use crate::convert::{fields_of, ical_err, stamp};
use crate::db::{self, EventRow, GuestRow, NewGuest};
use crate::i18n::{tr_for, validation_err};
use crate::person::{event_zone, Person};
use crate::web::text;
use crate::{service, AppState};

/// Below this path nobody signs in; the token is the key.
pub const PREFIX: &str = "/invitation/";

const INVITE: &str = "invite";
const UPDATE: &str = "update";
const CANCEL: &str = "cancel";

/// Changes within this time are one mail.
const WAIT: SignedDuration = SignedDuration::from_secs(60);
/// How often a mail is tried that wasn't taken, and how far apart.
const TRIES: i64 = 3;
const PAUSE: SignedDuration = SignedDuration::from_mins(5);
/// Notes in a mail; the rest is on the page and in the calendar part.
const MAX_NOTES: usize = 1500;

fn invalid(code: &'static str) -> AppError {
    validation_err(ValidationError::new(code))
}

fn soon(now: Timestamp) -> String {
    stamp(now.saturating_add(WAIT).unwrap_or(now))
}

/// Whether nothing of an event is still to come.
fn is_over(series: &Series, now: Timestamp) -> bool {
    match series.bounds(&TimeZone::UTC) {
        Ok(Some((_, end))) => end.is_some_and(|end| end < now),
        _ => false,
    }
}

fn says_yes(answer: &str) -> bool {
    answer == ANSWER_ACCEPTED || answer == ANSWER_MAYBE
}

// ---- Copies in the calendars of colleagues ----

/// Puts the event into someone's own calendar. Nothing happens if it is
/// there already, such as from a file, or if they have no calendar.
async fn make_copy(tx: &mut SqliteConnection, guest: i64, person: i64, series: &Series, now: Timestamp) -> AppResult<()> {
    let Some(calendar) = db::personal_calendar(tx, person).await? else { return Ok(()) };
    if db::uid_in_use(tx, calendar, series.uid()).await? {
        return Ok(());
    }
    let copy = service::insert(tx, calendar, &series.for_guests(), Some(person), now).await?;
    Ok(db::set_copy(tx, guest, Some(copy)).await?)
}

/// Brings a copy up to date. Its alarms are the guest's own.
async fn write_copy(tx: &mut SqliteConnection, copy: i64, series: &Series, now: Timestamp) -> AppResult<()> {
    let Some(row) = access::event_unasked(tx, copy).await? else { return Ok(()) };
    let new = series.for_guests().with_alarms_of(&series_of(&row)?);
    service::write(tx, &row, &new, now).await
}

async fn drop_copy(tx: &mut SqliteConnection, copy: i64) -> AppResult<()> {
    if let Some(row) = access::event_unasked(tx, copy).await? {
        db::note_change(tx, row.calendar_id, &row.uid, true).await?;
        db::delete_event(tx, copy).await?;
    }
    Ok(())
}

/// A calendar program wrote a copy. The event is its organiser's, so only
/// the alarms count; the program gets the rest back the next time it asks.
pub async fn copy_written(tx: &mut SqliteConnection, row: &EventRow, sent: &Series, now: Timestamp) -> AppResult<()> {
    let new = series_of(row)?.for_guests().with_alarms_of(sent);
    service::write(tx, row, &new, now).await
}

/// A copy was deleted by whose it is, which declines. Tidying up what is
/// over says nothing.
pub async fn copy_deleted(tx: &mut SqliteConnection, guest: &GuestRow, row: &EventRow, now: Timestamp) -> AppResult<()> {
    drop_copy(tx, row.id).await?;
    if is_over(&series_of(row)?, now) {
        return Ok(());
    }
    set_answer(tx, guest, ANSWER_DECLINED, now, now).await
}

// ---- What happens to an event with guests ----

/// Tells whoever is invited of a change, where it concerns them.
pub async fn event_changed(tx: &mut SqliteConnection, row: &EventRow, new: &Series, now: Timestamp) -> AppResult<()> {
    let guests = db::list_guests(tx, row.id).await?;
    if guests.iter().all(|g| g.removed) {
        return Ok(());
    }
    let old = series_of(row)?;
    // What can't be compared is better asked again.
    let change = new.change_for_guests(&old).unwrap_or(GuestChange::Time);
    let shown = |s: &Series| s.all_details().into_iter().map(|d| (d.busy, d.private)).collect::<Vec<_>>();
    if change == GuestChange::Nothing && shown(&old) == shown(new) {
        return Ok(());
    }
    for copy in guests.iter().filter_map(|g| g.copy_id) {
        write_copy(tx, copy, new, now).await?;
    }
    if change == GuestChange::Nothing || (is_over(&old, now) && is_over(new, now)) {
        return Ok(());
    }
    db::next_invite_seq(tx, row.id).await?;
    Ok(db::guests_hear(tx, row.id, change == GuestChange::Time, &soon(now)).await?)
}

/// The later part of a series became an event of its own. `moved`: at
/// another time, so that everyone has to answer again.
pub async fn event_split(tx: &mut SqliteConnection, from: i64, to: i64, new: &Series, moved: bool, now: Timestamp) -> AppResult<()> {
    let by_mail = db::send_mailbox(tx).await?.is_some();
    for g in db::list_guests(tx, from).await?.into_iter().filter(|g| !g.removed) {
        let token = g.email.as_ref().map(|_| random_token());
        // For the program of someone outside it is a new event.
        let answer = if moved || g.email.is_some() { ANSWER_OPEN } else { &g.answer };
        let guest = NewGuest {
            event: to,
            person: g.person_id,
            email: g.email.as_deref(),
            token: token.as_deref(),
            answer,
            invited_by: g.invited_by,
            // Colleagues hear of the split from the event itself.
            pending: if g.email.is_some() { by_mail && g.answer != ANSWER_DECLINED } else { moved || g.answer == ANSWER_OPEN },
        };
        let id = db::insert_guest(tx, &guest, &soon(now)).await?;
        if let (Some(id), Some(person), true) = (id, g.person_id, g.copy_id.is_some()) {
            make_copy(tx, id, person, new, now).await?;
        }
    }
    Ok(())
}

/// The event, or its calendar, went to the trash.
pub async fn event_deleted(tx: &mut SqliteConnection, row: &EventRow, now: Timestamp) -> AppResult<()> {
    let guests = db::list_guests(tx, row.id).await?;
    if guests.is_empty() {
        return Ok(());
    }
    let over = is_over(&series_of(row)?, now);
    db::next_invite_seq(tx, row.id).await?;
    for g in guests {
        if let Some(copy) = g.copy_id {
            drop_copy(tx, copy).await?;
        }
        if !g.removed {
            let hears = g.mailed_at.is_some() && !over && g.answer != ANSWER_DECLINED;
            db::set_pending(tx, g.id, hears.then_some(CANCEL), false, &soon(now)).await?;
        }
    }
    Ok(())
}

/// And came back.
pub async fn event_restored(tx: &mut SqliteConnection, row: &EventRow, now: Timestamp) -> AppResult<()> {
    let guests = db::list_guests(tx, row.id).await?;
    if guests.is_empty() {
        return Ok(());
    }
    let series = series_of(row)?;
    let over = is_over(&series, now);
    let by_mail = db::send_mailbox(tx).await?.is_some();
    db::next_invite_seq(tx, row.id).await?;
    for g in guests.into_iter().filter(|g| !g.removed) {
        if let Some(person) = g.person_id.filter(|_| says_yes(&g.answer)) {
            make_copy(tx, g.id, person, &series, now).await?;
        }
        let pending = match g.mailed_at {
            _ if over || g.answer == ANSWER_DECLINED || g.person_id == Some(g.invited_by) => None,
            Some(_) => Some(UPDATE),
            None if g.person_id.is_some() || by_mail => Some(INVITE),
            None => None,
        };
        db::set_pending(tx, g.id, pending, false, &soon(now)).await?;
    }
    Ok(())
}

/// The event moved into a calendar whose owner may have been a guest.
pub async fn event_moved(tx: &mut SqliteConnection, event: i64, owner: Option<i64>) -> AppResult<()> {
    for g in db::list_guests(tx, event).await?.iter().filter(|g| owner.is_some() && g.person_id == owner) {
        db::delete_guest(tx, g.id).await?;
    }
    Ok(())
}

// ---- Inviting ----

/// Invites people to an event. Whoever is invited already stays so.
pub async fn invite(state: &AppState, r: &Reader, by: Option<&Caller>, id: i64, input: &Invite) -> AppResult<Event> {
    let who = service::member(by)?;
    let me = r.person().ok_or_else(|| AppError::Forbidden("only for people".into()))?;
    let addresses = input.addresses().map_err(validation_err)?;
    if input.person_ids.len() + addresses.len() > MAX_GUESTS {
        return Err(validation_err(ValidationError::new("guests-too-many").arg("max", MAX_GUESTS.to_string())));
    }
    let (mut people, mut emails) = (input.person_ids.clone(), Vec::new());
    // A colleague's address means the colleague.
    let known = if addresses.is_empty() { Vec::new() } else { users(state).await };
    for email in addresses {
        match known.iter().find(|u| u.email.eq_ignore_ascii_case(&email)) {
            Some(u) if is_colleague(state, u.id).await? => people.push(u.id),
            _ => emails.push(email),
        }
    }
    people.sort_unstable();
    people.dedup();
    for person in people.iter().filter(|p| **p != me) {
        if !is_colleague(state, *person).await? {
            return Err(invalid("guest-unknown"));
        }
    }

    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let row = r.event_to_change(&mut tx, id, false).await?;
    if db::guest_of_copy(&mut tx, id).await?.is_some() {
        return Err(invalid("event-is-invitation"));
    }
    let series = series_of(&row)?;
    if is_over(&series, now) {
        return Err(invalid("event-over"));
    }
    let owner = r.owner_of(row.calendar_id);
    if owner.is_some_and(|o| people.contains(&o)) {
        return Err(invalid("guest-owns-calendar"));
    }
    let by_mail = db::send_mailbox(&mut tx).await?.is_some();
    let there = db::list_guests(&mut tx, id).await?;
    let at = stamp(now);
    let all = people.iter().map(|p| (Some(*p), None)).chain(emails.iter().map(|e| (None, Some(e.as_str()))));
    for (person, email) in all {
        let own = person == Some(me);
        let pending = !own && (person.is_some() || by_mail);
        let same = |g: &&GuestRow| g.person_id == person && g.email.as_deref().map(str::to_lowercase).as_deref() == email;
        let guest = match there.iter().find(same) {
            Some(g) => {
                let unreached = g.mailed_at.is_none() && g.pending.is_none() && !own;
                if g.removed || g.failed || unreached {
                    db::invite_again(&mut tx, g.id, me, pending, &at).await?;
                }
                continue;
            }
            None => {
                let token = email.map(|_| random_token());
                // Whoever invites themself means yes.
                let answer = if own { ANSWER_ACCEPTED } else { ANSWER_OPEN };
                let guest = NewGuest { event: id, person, email, token: token.as_deref(), answer, invited_by: me, pending };
                db::insert_guest(&mut tx, &guest, &at).await?
            }
        };
        if let (true, Some(guest)) = (own, guest) {
            make_copy(&mut tx, guest, me, &series, now).await?;
        }
    }
    let count = db::list_guests(&mut tx, id).await?.iter().filter(|g| !g.removed).count();
    if count > MAX_GUESTS {
        return Err(validation_err(ValidationError::new("guests-too-many").arg("max", MAX_GUESTS.to_string())));
    }
    tx.commit().await?;
    let label = who.label();
    tracing::info!(target: "audit", log = "audit", event = "calendar.invited", event_id = id, people = people.len(), outside = emails.len(), by = %label);
    service::event(r, id).await
}

/// Members have a calendar of their own; guests of the suite don't.
async fn is_colleague(state: &AppState, id: i64) -> AppResult<bool> {
    match state.auth.user(id).await {
        Ok(user) => Ok(user.is_some_and(|u| !u.is_guest())),
        Err(ApiError::Status { status: 404, .. }) => Ok(false),
        Err(e) => Err(AppError::Unavailable(format!("asking tiny-auth for a person failed: {e}"))),
    }
}

/// Everyone in the suite, or nobody while tiny-auth can't be asked.
pub async fn users(state: &AppState) -> Vec<UserSummary> {
    state.auth.list_users().await.ok().flatten().unwrap_or_default()
}

/// Takes an invitation back. Whoever got a mail gets another one.
pub async fn uninvite(state: &AppState, r: &Reader, by: Option<&Caller>, id: i64, guest: i64) -> AppResult<()> {
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let row = r.event_to_change(&mut tx, id, false).await?;
    let guest = db::get_guest(&mut tx, guest).await?.filter(|g| g.event_id == id && !g.removed);
    let guest = guest.ok_or_else(|| AppError::NotFound("guest not found".into()))?;
    if let Some(copy) = guest.copy_id {
        drop_copy(&mut tx, copy).await?;
    }
    if guest.mailed_at.is_some() && guest.answer != ANSWER_DECLINED && !is_over(&series_of(&row)?, now) {
        db::next_invite_seq(&mut tx, id).await?;
        db::set_pending(&mut tx, guest.id, Some(CANCEL), true, &soon(now)).await?;
    } else {
        db::delete_guest(&mut tx, guest.id).await?;
    }
    tx.commit().await?;
    let label = by.map(Caller::label).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "calendar.uninvited", event_id = id, by = %label);
    Ok(())
}

/// Who is invited, for whoever reads the event. The address of an answer
/// page is for those who may pass it on.
pub async fn guests(r: &Reader, event: i64, can_edit: bool) -> AppResult<Vec<Guest>> {
    let shown = r.guests(event).await?.into_iter().map(|g| {
        let mail = match &g {
            _ if g.pending.is_some() => MAIL_WAITING,
            _ if g.failed => MAIL_FAILED,
            _ if g.mailed_at.is_some() => MAIL_SENT,
            _ => MAIL_NOT_SENT,
        };
        Guest {
            id: g.id,
            person_id: g.person_id,
            answer_url: g.token.as_deref().filter(|_| can_edit).map(answer_url),
            email: g.email,
            name: g.name,
            answer: g.answer,
            mail: mail.into(),
        }
    });
    Ok(shown.collect())
}

/// Fills in what colleagues are called.
pub async fn name_guests(state: &AppState, guests: &mut [Guest]) {
    if guests.iter().any(|g| g.person_id.is_some()) {
        let users = users(state).await;
        for g in guests.iter_mut().filter(|g| g.name.is_empty()) {
            if let Some(u) = users.iter().find(|u| Some(u.id) == g.person_id) {
                g.name.clone_from(&u.name);
            }
        }
    }
}

pub fn answer_url(token: &str) -> String {
    format!("{}{PREFIX}{token}", crate::public_url())
}

// ---- Answering ----

fn check_answer(answer: &str) -> AppResult<()> {
    if ANSWERS.contains(&answer) {
        Ok(())
    } else {
        let value: String = answer.chars().take(100).collect();
        Err(validation_err(ValidationError::new("answer-invalid").arg("value", value)))
    }
}

/// Notes an answer and whether whoever invited is to hear of it: of every
/// answer from outside, and of colleagues only when they decline or change
/// their mind about that. The others show on the event.
async fn set_answer(tx: &mut SqliteConnection, g: &GuestRow, answer: &str, at: Timestamp, now: Timestamp) -> AppResult<()> {
    let news = g.answer != answer;
    let tell = match g.person_id {
        Some(person) if person == g.invited_by => false,
        // Taken back before anyone heard of it.
        Some(_) if g.answer == ANSWER_DECLINED => news && !g.tell,
        Some(_) => (news && answer == ANSWER_DECLINED) || (!news && g.tell),
        None => news || g.tell,
    };
    Ok(db::set_answer(tx, g.id, answer, &stamp(at), tell, &stamp(now)).await?)
}

/// What a person is invited to and isn't over, by time.
pub async fn list(state: &AppState, r: &Reader, zone: &TimeZone) -> AppResult<Vec<Invitation>> {
    let now = Timestamp::now();
    let mut all = Vec::new();
    for (guest, row) in r.invitations().await? {
        match invitation(&guest, &row, now, zone) {
            Ok((_, true)) => {}
            Ok((invitation, false)) => all.push(invitation),
            Err(e) => tracing::error!(event_id = row.id, "an invitation can't be shown: {e}"),
        }
    }
    all.sort_by(|a, b| a.starts_at.cmp(&b.starts_at));
    if !all.is_empty() {
        let users = users(state).await;
        for i in &mut all {
            i.invited_by_name = users.iter().find(|u| u.id == i.invited_by).map(|u| u.name.clone());
        }
    }
    Ok(all)
}

/// How many wait for an answer.
pub async fn open_count(r: &Reader) -> AppResult<usize> {
    let now = Timestamp::now();
    let open = |(g, row): &(GuestRow, EventRow)| g.answer == ANSWER_OPEN && series_of(row).is_ok_and(|s| !is_over(&s, now));
    Ok(r.invitations().await?.iter().filter(|i| open(i)).count())
}

/// An invitation for whom it is for, and whether the event is over.
fn invitation(guest: &GuestRow, row: &EventRow, now: Timestamp, zone: &TimeZone) -> AppResult<(Invitation, bool)> {
    let series = series_of(row)?;
    let (when, details) = next_time(&series, now, zone)?;
    let (start, end) = when.instants(zone).map_err(ical_err)?;
    let repeat = series.repeat().map_err(ical_err)?;
    let shown = Invitation {
        id: guest.id,
        answer: guest.answer.clone(),
        invited_by: guest.invited_by,
        invited_by_name: None,
        event: fields_of(&details, &when, repeat.as_ref()),
        repeating: series.is_repeating(),
        starts_at: stamp(start),
        ends_at: stamp(end),
        event_id: guest.copy_id,
    };
    Ok((shown, is_over(&series, now)))
}

/// The occurrence that is on or comes next, or else the first.
fn next_time(series: &Series, now: Timestamp, zone: &TimeZone) -> AppResult<(tiny_ical::When, tiny_ical::Details)> {
    let year = now.saturating_add(SignedDuration::from_hours(MAX_WINDOW_DAYS * 24)).unwrap_or(now);
    let next = series.occurrences(now, year, zone).map_err(ical_err)?.into_iter().next();
    Ok(match next {
        Some(o) => (o.when, (*o.details).clone()),
        None => (series.when().map_err(ical_err)?, series.details()),
    })
}

/// One invitation, for its page.
pub async fn show(state: &AppState, r: &Reader, id: i64, zone: &TimeZone) -> AppResult<Invitation> {
    let mut conn = state.pool.acquire().await?;
    let (guest, row) = r.invitation_in(&mut conn, id).await?;
    drop(conn);
    let (mut shown, _) = invitation(&guest, &row, Timestamp::now(), zone)?;
    shown.invited_by_name = users(state).await.into_iter().find(|u| u.id == guest.invited_by).map(|u| u.name);
    Ok(shown)
}

/// A colleague answers. Yes and maybe put the event into their calendar,
/// no takes it out again; they can change their mind until it is over.
pub async fn answer(state: &AppState, r: &Reader, id: i64, answer: &str) -> AppResult<()> {
    check_answer(answer)?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let (guest, row) = r.invitation_in(&mut tx, id).await?;
    let series = series_of(&row)?;
    if is_over(&series, now) {
        return Err(invalid("event-over"));
    }
    match (guest.copy_id, guest.person_id) {
        (Some(copy), _) if !says_yes(answer) => drop_copy(&mut tx, copy).await?,
        (None, Some(person)) if says_yes(answer) => make_copy(&mut tx, id, person, &series, now).await?,
        _ => {}
    }
    set_answer(&mut tx, &guest, answer, now, now).await?;
    Ok(tx.commit().await?)
}

/// What someone outside sees behind the address in their mail.
pub struct Public {
    pub invitation: Invitation,
    pub over: bool,
    /// The clock the times are given on.
    pub zone: TimeZone,
    pub series: Series,
}

/// The time zone an event is kept in, for whoever has none of their own
/// here.
pub async fn by_token(state: &AppState, token: &str) -> AppResult<Public> {
    let mut conn = state.pool.acquire().await?;
    let (guest, row) = access::invited_by_token(&mut conn, token).await?;
    drop(conn);
    let series = series_of(&row)?;
    let zone = event_zone(&series);
    let (mut shown, over) = invitation(&guest, &row, Timestamp::now(), &zone)?;
    shown.invited_by_name = users(state).await.into_iter().find(|u| u.id == guest.invited_by).map(|u| u.name);
    Ok(Public { invitation: shown, over, zone, series: series.for_guests() })
}

pub async fn answer_by_token(state: &AppState, token: &str, answer: &str) -> AppResult<()> {
    check_answer(answer)?;
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let (guest, row) = access::invited_by_token(&mut tx, token).await?;
    if is_over(&series_of(&row)?, now) {
        return Err(invalid("event-over"));
    }
    set_answer(&mut tx, &guest, answer, now, now).await?;
    Ok(tx.commit().await?)
}

/// An answer that came by mail to tiny-crm, which has checked who sent it.
/// What isn't clearly an answer to one of ours is left for people to read.
pub async fn reply(state: &AppState, by: Option<&Caller>, input: &InvitationReply) -> AppResult<ReplyTaken> {
    if !matches!(by, Some(Caller::Stack | Caller::AuthDisabled)) {
        return Err(AppError::Forbidden("only for the suite's apps".into()));
    }
    let not_ours = Ok(ReplyTaken { taken: false });
    let Some(reply) = tiny_ical::read_reply(&input.calendar) else { return not_ours };
    let answer = match reply.answer {
        tiny_ical::Answer::Accepted => ANSWER_ACCEPTED,
        tiny_ical::Answer::Maybe => ANSWER_MAYBE,
        tiny_ical::Answer::Declined => ANSWER_DECLINED,
        tiny_ical::Answer::Open => return not_ours,
    };
    if reply.single || !input.from.trim().eq_ignore_ascii_case(&reply.email) {
        return not_ours;
    }
    let now = Timestamp::now();
    let mut tx = begin_write(&state.pool).await?;
    let Some(guest) = db::guest_by_uid(&mut tx, &reply.uid, &reply.email).await? else { return not_ours };
    // About a time that no longer holds.
    if reply.sequence < guest.asked_seq {
        return not_ours;
    }
    let at = reply.at.unwrap_or(now).min(now);
    let newer = guest.answered_at.as_deref().and_then(|t| t.parse::<Timestamp>().ok()).is_none_or(|last| at >= last);
    if newer {
        set_answer(&mut tx, &guest, answer, at, now).await?;
        tx.commit().await?;
        tracing::info!(target: "audit", log = "audit", event = "calendar.answered_by_mail", event_id = guest.event_id, guest_id = guest.id);
    }
    Ok(ReplyTaken { taken: true })
}

// ---- The mails ----

/// tiny-crm, whose mailboxes send to people outside. Sending takes a while.
pub fn crm(state: &AppState) -> Option<TinyCrmClient> {
    let app = state.apps.iter().find(|a| a.id == "crm")?;
    let client = TinyCrmClient::with_timeout(&app.url, Duration::from_secs(90));
    Some(match tiny_core::config::stack_secret_from_env() {
        Some(secret) => client.with_stack_secret(secret),
        None => client,
    })
}

/// What a mail says of an event: title, time, repeat, place and notes.
fn facts(tr: &Tr, series: &Series, zone: &TimeZone, name_zone: bool, now: Timestamp) -> AppResult<(String, String)> {
    let (when, details) = next_time(series, now, zone)?;
    let (start, end) = when.instants(zone).map_err(ical_err)?;
    let mut time = text::when(tr, when.all_day(), zone.to_datetime(start), zone.to_datetime(end));
    if let Some(name) = zone.iana_name().filter(|_| name_zone && !when.all_day()) {
        time = format!("{time} ({name})");
    }
    let title = text::one_line(&details.title);
    let title = if title.is_empty() { tr.t("event-untitled") } else { title };
    let mut lines = vec![title.clone(), time];
    let repeat = series.repeat().map_err(ical_err)?;
    match fields_of(&details, &when, repeat.as_ref()).repeat {
        Some(r) => lines.push(text::repeat(tr, &r)),
        None if series.is_repeating() => lines.push(tr.t("repeats-custom")),
        None => {}
    }
    lines.push(text::one_line(&details.location));
    lines.retain(|l| !l.is_empty());
    let mut text = lines.join("\n");
    let notes = details.notes.trim();
    if !notes.is_empty() {
        let cut: String = notes.chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_NOTES).collect();
        let more = if notes.chars().count() > MAX_NOTES { "…" } else { "" };
        text = format!("{text}\n\n{cut}{more}");
    }
    Ok((title, text))
}

/// What a mail is about, as the end of its message keys.
fn reason(kind: &str, guest: &GuestRow) -> &'static str {
    match kind {
        INVITE => "invite",
        CANCEL if guest.removed => "uninvite",
        CANCEL => "cancel",
        _ if guest.answer == ANSWER_OPEN => "moved",
        _ => "update",
    }
}

fn subject(tr: &Tr, reason: &str, title: String) -> String {
    tr.t_var(&format!("mail-subject-{reason}"), "title", title).chars().take(MAX_NOTICE_SUBJECT).collect()
}

fn greeting(tr: &Tr, name: &str) -> String {
    let name = if name.is_empty() { String::new() } else { format!(" {name}") };
    tr.t_var("reminder-greeting", "name", name)
}

/// One round of the job, with what it needs to ask only once.
struct Round<'a> {
    state: &'a AppState,
    now: Timestamp,
    /// Names of those who invite; empty once their account is gone.
    names: HashMap<i64, String>,
    /// The address and name invitations go out from, once asked for.
    sender: Option<Option<(TinyCrmClient, i64, String)>>,
}

impl Round<'_> {
    async fn name_of(&mut self, tr: &Tr, id: i64) -> AppResult<String> {
        if let std::collections::hash_map::Entry::Vacant(e) = self.names.entry(id) {
            e.insert(Person::ask(self.state, id).await?.map(|p| p.name).unwrap_or_default());
        }
        let name = self.names.get(&id).cloned().unwrap_or_default();
        Ok(if name.is_empty() { tr.t("mail-someone") } else { name })
    }

    /// `None`: no mailbox was chosen, or it is gone.
    async fn sender(&mut self) -> AppResult<Option<(TinyCrmClient, i64, String)>> {
        if self.sender.is_none() {
            let mut conn = self.state.pool.acquire().await?;
            let chosen = db::send_mailbox(&mut conn).await?;
            drop(conn);
            self.sender = Some(match (chosen, crm(self.state)) {
                (Some(id), Some(crm)) => {
                    let all = crm.mail_senders().await.map_err(|e| AppError::Unavailable(format!("asking tiny-crm for mailboxes: {e}")))?;
                    all.into_iter().find(|s| s.id == id).map(|s| (crm, id, s.address))
                }
                _ => None,
            });
        }
        Ok(self.sender.clone().flatten())
    }

    /// What became of a mail that was taken on.
    async fn sent(&self, g: &GuestRow, kind: Option<&str>, result: Result<(), ApiError>) -> AppResult<()> {
        let pool = &self.state.pool;
        match result {
            Ok(()) => {
                let what = kind.unwrap_or("answer");
                tracing::info!(target: "audit", log = "audit", event = "calendar.invitation_mailed", what, event_id = g.event_id, guest_id = g.id);
                if kind.is_some() {
                    db::mail_sent(pool, g.id, &stamp(self.now)).await?;
                }
            }
            Err(ApiError::Status { status, .. }) if g.tries + 1 < TRIES => {
                tracing::warn!(event_id = g.event_id, guest_id = g.id, status, "an invitation wasn't mailed, trying again");
                db::retry_mail(pool, g.id, kind, &stamp(self.now.saturating_add(PAUSE).unwrap_or(self.now))).await?;
            }
            // Perhaps it was sent: whoever invites sees that and decides.
            Err(e) => {
                tracing::error!(event_id = g.event_id, guest_id = g.id, "an invitation is lost: {e}");
                if kind.is_some() {
                    db::mail_failed(pool, g.id).await?;
                }
            }
        }
        Ok(())
    }

    /// The row and its event as they are once the mail is taken on, so
    /// that a change from now on makes another one.
    async fn claimed(&self, g: &GuestRow, kind: &str) -> AppResult<Option<(GuestRow, EventRow, i64)>> {
        if !db::claim_mail(&self.state.pool, g.id, kind).await? {
            return Ok(None);
        }
        let mut conn = self.state.pool.acquire().await?;
        let Some(guest) = db::get_guest(&mut conn, g.id).await? else { return Ok(None) };
        let Some(event) = access::event_unasked(&mut conn, g.event_id).await? else { return Ok(None) };
        let seq = db::invite_seq(&mut conn, g.event_id).await?;
        Ok(Some((guest, event, seq)))
    }

    async fn mail_colleague(&mut self, g: &GuestRow, person: i64, kind: &str) -> AppResult<()> {
        let Some(person) = Person::ask(self.state, person).await? else {
            let mut tx = begin_write(&self.state.pool).await?;
            db::delete_guest(&mut tx, g.id).await?;
            return Ok(tx.commit().await?);
        };
        let by = self.name_of(&person.tr, g.invited_by).await?;
        let Some((guest, event, _)) = self.claimed(g, kind).await? else { return Ok(()) };
        let tr = &person.tr;
        let reason = reason(kind, &guest);
        let series = series_of(&event)?;
        let (title, what) = facts(tr, &series, &person.zone_for(&series), false, self.now)?;
        let mut body = vec![greeting(tr, &person.name), tr.t_var(&format!("mail-{reason}"), "name", by), what];
        if kind != CANCEL {
            body.push(format!("{}/invitations/{}", crate::public_url(), guest.id));
            body.push(tr.t(if guest.answer == ANSWER_OPEN { "mail-answer-there" } else { "mail-see-there" }));
        }
        let notice = UserNotice { user_id: person.id, subject: subject(tr, reason, title), body: format!("{}\n", body.join("\n\n")) };
        let result = self.state.auth.notify_user(&notice).await.map(|_| ());
        self.sent(&guest, Some(kind), result).await
    }

    async fn mail_outside(&mut self, g: &GuestRow, email: &str, kind: &str) -> AppResult<()> {
        let sender = self.sender().await?;
        let tr = tr_for(default_locale());
        let by = self.name_of(&tr, g.invited_by).await?;
        let Some((guest, event, seq)) = self.claimed(g, kind).await? else { return Ok(()) };
        let Some((crm, mailbox, address)) = sender else {
            tracing::warn!(event_id = event.id, "there is no mailbox to send invitations from");
            return Ok(db::mail_failed(&self.state.pool, guest.id).await?);
        };
        let series = series_of(&event)?;
        let reason = reason(kind, &guest);
        let (title, what) = facts(&tr, &series, &event_zone(&series), true, self.now)?;
        let mut body = vec![tr.t("mail-out-greeting"), tr.t_var(&format!("mail-out-{reason}"), "name", by.clone()), what];
        if let Some(token) = guest.token.as_deref().filter(|_| kind != CANCEL) {
            body.push(format!("{}\n{}", tr.t("mail-out-answer"), answer_url(token)));
        }
        let method = if kind == CANCEL { Method::Cancel } else { Method::Request };
        let answer = match guest.answer.as_str() {
            ANSWER_ACCEPTED => tiny_ical::Answer::Accepted,
            ANSWER_MAYBE => tiny_ical::Answer::Maybe,
            ANSWER_DECLINED => tiny_ical::Answer::Declined,
            _ => tiny_ical::Answer::Open,
        };
        let organizer = Party { name: by, email: address };
        let party = Party { name: guest.name.clone(), email: email.to_string() };
        let ics = match series.invitation(method, &organizer, &party, answer, seq, self.now) {
            Ok(ics) => ics,
            Err(e) => {
                tracing::error!(event_id = event.id, "an invitation can't be written: {e}");
                return Ok(db::mail_failed(&self.state.pool, guest.id).await?);
            }
        };
        let kind_of_file = format!("text/calendar; method={}; charset=utf-8", method.as_str());
        let file = [("invite.ics".to_string(), kind_of_file, ics.into_bytes())];
        let body = format!("{}\n", body.join("\n\n"));
        let result = crm.send_mail(mailbox, vec![email.to_string()], &subject(&tr, reason, title), &body, &file).await;
        self.sent(&guest, Some(kind), result.map(|_| ())).await
    }

    /// Tells whoever invited how someone answered.
    async fn tell(&self, g: &GuestRow) -> AppResult<()> {
        let person = Person::ask(self.state, g.invited_by).await?;
        let guest = match (&g.email, g.person_id) {
            (Some(email), _) => email.clone(),
            (None, Some(id)) => Person::ask(self.state, id).await?.map(|p| p.name).unwrap_or_default(),
            (None, None) => String::new(),
        };
        if !db::claim_tell(&self.state.pool, g.id, &g.answer).await? {
            return Ok(());
        }
        let Some(person) = person else { return Ok(()) };
        let event = match person.reader.event(g.event_id).await {
            Ok((event, _)) => event,
            // In the trash meanwhile, or no longer theirs to read.
            Err(AppError::NotFound(_)) => return Ok(()),
            Err(e) => return Err(e),
        };
        let tr = &person.tr;
        let guest = if guest.is_empty() { tr.t("mail-someone") } else { guest };
        let series = series_of(&event)?;
        let (title, what) = facts(tr, &series, &person.zone_for(&series), false, self.now)?;
        let args = [("name".to_string(), guest), ("title".to_string(), title)];
        let subject = tr.t_code(&format!("mail-told-{}", g.answer), &args);
        let link = format!("{}/events/{}", crate::public_url(), event.id);
        let intro = tr.t_code(&format!("mail-told-{}-text", g.answer), &args);
        let notice = UserNotice {
            user_id: person.id,
            subject: subject.chars().take(MAX_NOTICE_SUBJECT).collect(),
            body: format!("{}\n", [greeting(tr, &person.name), intro, what, link].join("\n\n")),
        };
        let result = self.state.auth.notify_user(&notice).await.map(|_| ());
        self.sent(g, None, result).await
    }

    async fn one(&mut self, g: &GuestRow) -> AppResult<()> {
        if let Some(kind) = g.pending.as_deref() {
            match (g.person_id, g.email.as_deref()) {
                (Some(person), _) => self.mail_colleague(g, person, kind).await?,
                (None, Some(email)) => self.mail_outside(g, email, kind).await?,
                (None, None) => {}
            }
        }
        if g.tell {
            self.tell(g).await?;
        }
        Ok(())
    }
}

/// Sends what is due.
pub async fn run(state: &AppState, now: Timestamp) -> AppResult<()> {
    let mut round = Round { state, now, names: HashMap::new(), sender: None };
    for g in db::guests_due(&state.pool, &stamp(now)).await? {
        // The next round finds it as it was, unless it was taken on.
        if let Err(e) = round.one(&g).await {
            tracing::warn!(event_id = g.event_id, guest_id = g.id, "an invitation has to wait: {e}");
        }
    }
    Ok(db::forget_removed(&state.pool).await?)
}

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if !state.auth.is_enabled() {
            tracing::info!("invitations aren't mailed without tiny-auth");
            return;
        }
        let mut every = tokio::time::interval(Duration::from_secs(30));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            match tiny_core::lease::acquire(&state.pool, "invitations").await {
                Ok(Some(lease)) => {
                    if let Err(e) = run(&state, Timestamp::now()).await {
                        tracing::warn!("sending invitations failed: {e}");
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for invitations failed: {e}"),
            }
        }
    })
}
