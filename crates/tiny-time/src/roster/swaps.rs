//! People take open shifts and swap with each other (ADR 101). Whoever
//! has a shift offers it, a colleague asks for it, maybe with a shift in
//! return, and a planner decides. Only that changes the roster.

use std::collections::{BTreeSet, HashMap, HashSet};

use jiff::civil::DateTime;
use jiff::Timestamp;
use sqlx::{Sqlite, SqlitePool, Transaction};
use tiny_auth_client::api::{AdminNotice, NoticeText, UserNotice};
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Locale;
use tiny_time_api::*;

use super::{bounds, checks, position_names, shift_view, shifts_of, tell, touch, week_of, People};
use crate::access::Me;
use crate::i18n::validation_err;
use crate::{clock, db, AppState};

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    user_id: i64,
    terms: String,
    agreed: bool,
}

/// A request, with the shifts as they were when it was made.
struct Request {
    id: i64,
    user_id: i64,
    wanted: Shift,
    in_return: Option<Shift>,
    agreed: bool,
}

impl Request {
    fn terms(&self) -> impl Iterator<Item = &Shift> {
        std::iter::once(&self.wanted).chain(&self.in_return)
    }

    /// Whose the shifts would be.
    fn after(&self) -> impl Iterator<Item = (&Shift, Option<i64>)> {
        self.terms().zip([Some(self.user_id), self.wanted.user_id])
    }

    fn weeks(&self) -> AppResult<BTreeSet<String>> {
        self.terms().map(|s| week_of(&s.date)).collect()
    }
}

fn refused(code: &'static str) -> AppError {
    validation_err(ValidationError::new(code))
}

fn to_json(terms: &[&Shift]) -> AppResult<String> {
    serde_json::to_string(terms).map_err(|e| AppError::Internal(e.into()))
}

fn from_json(terms: &str) -> AppResult<Vec<Shift>> {
    serde_json::from_str(terms).map_err(|e| AppError::Internal(e.into()))
}

fn now() -> DateTime {
    tiny_core::fmt::tz().to_datetime(Timestamp::now())
}

fn starts_after(s: &Shift, now: DateTime) -> bool {
    clock::parse_date(&s.date).zip(parse_clock(&s.start_time).ok()).is_some_and(|(day, minutes)| {
        let start = day.at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0);
        start > now
    })
}

/// What can be given and taken: the published shifts that haven't begun,
/// and which of them their people offer.
struct Market {
    shifts: HashMap<i64, Shift>,
    offered: HashSet<i64>,
}

impl Market {
    async fn load(db: &mut sqlx::SqliteConnection) -> AppResult<Market> {
        let now = now();
        let all: Vec<Shift> =
            sqlx::query_as("SELECT * FROM published_shifts WHERE date >= ?").bind(now.date().to_string()).fetch_all(&mut *db).await?;
        let mut shifts = HashMap::new();
        // One that stands in two weeks waits until both are published.
        let mut twice = HashSet::new();
        for s in all {
            if let Some(other) = shifts.insert(s.id, s) {
                twice.insert(other.id);
            }
        }
        shifts.retain(|id, s| !twice.contains(id) && starts_after(s, now));
        let offers: Vec<(i64, String)> = sqlx::query_as("SELECT shift_id, terms FROM roster_offers").fetch_all(&mut *db).await?;
        let mut offered = HashSet::new();
        for (id, terms) in offers {
            if from_json(&terms)?.first() == shifts.get(&id) {
                offered.insert(id);
            }
        }
        Ok(Market { shifts, offered })
    }

    /// Open, or offered by its person.
    fn free(&self, s: &Shift) -> bool {
        s.user_id.is_none() || self.offered.contains(&s.id)
    }

    /// Nothing about its shifts has changed since.
    fn stands(&self, r: &Request) -> bool {
        r.terms().all(|s| self.shifts.get(&s.id) == Some(s)) && self.free(&r.wanted)
    }
}

async fn requests(db: &mut sqlx::SqliteConnection) -> AppResult<Vec<Request>> {
    let rows: Vec<Row> = sqlx::query_as("SELECT id, user_id, terms, agreed FROM roster_requests ORDER BY id").fetch_all(db).await?;
    let mut all = Vec::new();
    for r in rows {
        let mut terms = from_json(&r.terms)?.into_iter();
        let Some(wanted) = terms.next() else { continue };
        all.push(Request { id: r.id, user_id: r.user_id, wanted, in_return: terms.next(), agreed: r.agreed });
    }
    Ok(all)
}

/// One that still stands, else what the page says about it.
async fn request(tx: &mut Transaction<'_, Sqlite>, id: i64) -> AppResult<Request> {
    let found = requests(&mut *tx).await?.into_iter().find(|r| r.id == id).ok_or_else(|| refused("swap-gone"))?;
    if Market::load(&mut *tx).await?.stands(&found) {
        Ok(found)
    } else {
        Err(refused("swap-gone"))
    }
}

async fn switched_on(pool: &SqlitePool) -> AppResult<()> {
    if db::settings(pool).await?.roster_swaps {
        Ok(())
    } else {
        Err(AppError::NotFound("taking and swapping shifts is switched off".into()))
    }
}

// ---- Mails ----

/// Notes a mail to `to`, unless that is who caused it. `open`: it asks for
/// a decision, so it is pointless once the request is gone.
async fn message(tx: &mut Transaction<'_, Sqlite>, me: &Me, kind: &str, to: Option<i64>, r: &Request, open: bool) -> AppResult<()> {
    let Some(to) = to.filter(|to| me.user_id != Some(*to)) else { return Ok(()) };
    sqlx::query("INSERT INTO roster_messages (request_id, kind, user_id, about_id, terms, next_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(open.then_some(r.id))
        .bind(kind)
        .bind(to)
        .bind(r.user_id)
        .bind(to_json(&r.terms().collect::<Vec<_>>())?)
        .bind(Timestamp::now().to_string())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Tells whoever published the week of the shift last.
async fn ask_planner(tx: &mut Transaction<'_, Sqlite>, me: &Me, r: &Request) -> AppResult<()> {
    let publisher: Option<Option<i64>> = sqlx::query_scalar("SELECT publisher_id FROM roster_weeks WHERE week = ?")
        .bind(week_of(&r.wanted.date)?)
        .fetch_optional(&mut **tx)
        .await?;
    message(tx, me, "asked", publisher.flatten(), r, true).await
}

async fn forget(tx: &mut Transaction<'_, Sqlite>, id: i64) -> AppResult<()> {
    sqlx::query("DELETE FROM roster_messages WHERE request_id = ?").bind(id).execute(&mut **tx).await?;
    sqlx::query("DELETE FROM roster_requests WHERE id = ?").bind(id).execute(&mut **tx).await?;
    Ok(())
}

/// Ends offers and requests that no longer fit what is published, and
/// tells those who asked.
pub(super) async fn settle(tx: &mut Transaction<'_, Sqlite>, me: &Me) -> AppResult<()> {
    let market = Market::load(&mut *tx).await?;
    let offers: Vec<i64> = sqlx::query_scalar("SELECT shift_id FROM roster_offers").fetch_all(&mut **tx).await?;
    for id in offers.into_iter().filter(|id| !market.offered.contains(id)) {
        sqlx::query("DELETE FROM roster_offers WHERE shift_id = ?").bind(id).execute(&mut **tx).await?;
    }
    for r in requests(&mut *tx).await?.into_iter().filter(|r| !market.stands(r)) {
        forget(tx, r.id).await?;
        if starts_after(&r.wanted, now()) {
            message(tx, me, "lapsed", Some(r.user_id), &r, false).await?;
        }
    }
    Ok(())
}

fn text(locale: Locale, kind: &str, who: &str, terms: &[Shift], positions: &HashMap<i64, String>) -> NoticeText {
    let tr = crate::i18n::tr_for(locale);
    let fmt = Fmt::new(locale);
    let day = terms.first().map(|s| fmt.date(&s.date)).unwrap_or_default();
    let args = [("person".to_string(), who.to_string()), ("date".to_string(), day)];
    let line = |s: &Shift| super::line(&tr, &fmt, s, positions);
    let mut parts = vec![tr.t_code(&format!("swap-mail-{kind}"), &args)];
    parts.extend(terms.first().map(line));
    if let Some(given) = terms.get(1) {
        parts.push(tr.t("swap-mail-return"));
        parts.push(line(given));
    }
    parts.push(format!("{}/roster/swaps", super::base_url()));
    let subject = tr.t_code(&format!("swap-mail-subject-{kind}"), &args);
    NoticeText { locale: tr.lang().to_string(), subject, body: format!("{}\n", parts.join("\n\n")) }
}

#[derive(sqlx::FromRow)]
struct MessageRow {
    id: i64,
    kind: String,
    user_id: i64,
    about_id: i64,
    terms: String,
    tries: i64,
}

/// Mails what has been decided or has to be.
pub async fn send_messages(state: &AppState) -> AppResult<()> {
    if switched_on(&state.pool).await.is_err() {
        sqlx::query("DELETE FROM roster_messages").execute(&state.pool).await?;
        return Ok(());
    }
    let at = Timestamp::now();
    let rows: Vec<MessageRow> =
        sqlx::query_as("SELECT id, kind, user_id, about_id, terms, tries FROM roster_messages WHERE next_at <= ? ORDER BY id")
            .bind(at.to_string())
            .fetch_all(&state.pool)
            .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (people, positions) = (People::load(state).await, position_names(&state.pool).await?);
    for row in rows {
        let terms = from_json(&row.terms)?;
        // Nobody needs to hear of a shift that has begun.
        let mut done = !terms.first().is_some_and(|s| starts_after(s, now()));
        if !done {
            let who = people.name(row.about_id);
            let texts = Locale::ALL.iter().map(|l| text(*l, &row.kind, &who, &terms, &positions)).collect();
            let notice = UserNotice { user_id: row.user_id, notice: AdminNotice { texts }, members_only: true };
            done = super::mail(state, &notice, row.tries).await;
        }
        let query = match done {
            true => sqlx::query("DELETE FROM roster_messages WHERE id = ?"),
            false => sqlx::query("UPDATE roster_messages SET tries = tries + 1, next_at = ? WHERE id = ?")
                .bind(at.saturating_add(super::PAUSE).unwrap_or(at).to_string()),
        };
        query.bind(row.id).execute(&state.pool).await?;
    }
    Ok(())
}

// ---- What people do ----

/// Offers one of the caller's own shifts to the others.
pub async fn offer(pool: &SqlitePool, me: &Me, shift_id: i64) -> AppResult<()> {
    switched_on(pool).await?;
    let own = me.own()?;
    let mut tx = begin_write(pool).await?;
    let market = Market::load(&mut tx).await?;
    let shift = market.shifts.get(&shift_id).filter(|s| s.user_id == Some(own)).ok_or_else(|| refused("swap-gone"))?;
    sqlx::query("INSERT INTO roster_offers (shift_id, terms) VALUES (?1, ?2) ON CONFLICT(shift_id) DO UPDATE SET terms = ?2")
        .bind(shift_id)
        .bind(to_json(&[shift])?)
        .execute(&mut *tx)
        .await?;
    Ok(tx.commit().await?)
}

/// Takes an offer back. Those who asked for the shift are told.
pub async fn withdraw(pool: &SqlitePool, me: &Me, shift_id: i64) -> AppResult<()> {
    switched_on(pool).await?;
    let own = me.own()?;
    let mut tx = begin_write(pool).await?;
    let market = Market::load(&mut tx).await?;
    if market.offered.contains(&shift_id) && market.shifts.get(&shift_id).is_some_and(|s| s.user_id == Some(own)) {
        sqlx::query("DELETE FROM roster_offers WHERE shift_id = ?").bind(shift_id).execute(&mut *tx).await?;
        settle(&mut tx, me).await?;
    }
    Ok(tx.commit().await?)
}

/// Asks for a shift. Asking again replaces the first time.
pub async fn ask(pool: &SqlitePool, me: &Me, input: &ShiftRequestInput) -> AppResult<i64> {
    switched_on(pool).await?;
    let own = me.own()?;
    let mut tx = begin_write(pool).await?;
    let market = Market::load(&mut tx).await?;
    let gone = || refused("swap-gone");
    let wanted = market.shifts.get(&input.shift_id).filter(|s| market.free(s) && s.user_id != Some(own)).ok_or_else(gone)?;
    let in_return = match input.return_shift_id {
        Some(_) if wanted.user_id.is_none() => return Err(refused("swap-open-no-return")),
        Some(id) => Some(market.shifts.get(&id).filter(|s| s.user_id == Some(own)).ok_or_else(gone)?),
        None => None,
    };
    let before: Option<i64> = sqlx::query_scalar("SELECT id FROM roster_requests WHERE shift_id = ? AND user_id = ?")
        .bind(wanted.id)
        .bind(own)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(id) = before {
        forget(&mut tx, id).await?;
    }
    let agreed = in_return.is_none();
    let terms: Vec<&Shift> = std::iter::once(wanted).chain(in_return).collect();
    let id = sqlx::query("INSERT INTO roster_requests (user_id, shift_id, terms, agreed) VALUES (?, ?, ?, ?)")
        .bind(own)
        .bind(wanted.id)
        .bind(to_json(&terms)?)
        .bind(agreed)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    let request = Request { id, user_id: own, wanted: wanted.clone(), in_return: in_return.cloned(), agreed };
    match agreed {
        true => ask_planner(&mut tx, me, &request).await?,
        false => message(&mut tx, me, "swap", wanted.user_id, &request, true).await?,
    }
    tx.commit().await?;
    Ok(id)
}

/// Whoever has the shift agrees to the one given for it.
pub async fn agree(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    switched_on(pool).await?;
    let own = me.own()?;
    let mut tx = begin_write(pool).await?;
    let r = request(&mut tx, id).await?;
    if r.wanted.user_id != Some(own) || r.agreed {
        return Err(refused("swap-gone"));
    }
    sqlx::query("UPDATE roster_requests SET agreed = 1 WHERE id = ?").bind(id).execute(&mut *tx).await?;
    // The mail that asked has been answered.
    sqlx::query("DELETE FROM roster_messages WHERE request_id = ?").bind(id).execute(&mut *tx).await?;
    ask_planner(&mut tx, me, &r).await?;
    Ok(tx.commit().await?)
}

/// Withdraws one's own request, or declines someone else's: whoever has
/// the shift while they are asked, a planner from then on.
pub async fn end(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    switched_on(pool).await?;
    let own = me.own()?;
    let mut tx = begin_write(pool).await?;
    let r = request(&mut tx, id).await?;
    let decides = if r.agreed { me.plans } else { r.wanted.user_id == Some(own) };
    if r.user_id != own && !decides {
        return Err(refused("swap-gone"));
    }
    forget(&mut tx, id).await?;
    message(&mut tx, me, "declined", Some(r.user_id), &r, false).await?;
    Ok(tx.commit().await?)
}

/// A planner consents: the shifts change hands in the draft and in the
/// published week at once, and nothing else of the draft is published.
pub async fn approve(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    switched_on(pool).await?;
    me.require_planner()?;
    let mut tx = begin_write(pool).await?;
    let r = request(&mut tx, id).await?;
    if !r.agreed {
        return Err(refused("swap-gone"));
    }
    for s in r.terms() {
        let planned: Option<Shift> = sqlx::query_as("SELECT * FROM shifts WHERE id = ?").bind(s.id).fetch_optional(&mut *tx).await?;
        if planned.as_ref() != Some(s) {
            return Err(refused("swap-draft-changed"));
        }
    }
    for (s, user) in r.after() {
        for sql in ["UPDATE shifts SET user_id = ? WHERE id = ?", "UPDATE published_shifts SET user_id = ? WHERE id = ?"] {
            sqlx::query(sql).bind(user).bind(s.id).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM roster_offers WHERE shift_id = ?").bind(s.id).execute(&mut *tx).await?;
    }
    let at = Timestamp::now().to_string();
    let people: BTreeSet<i64> = [Some(r.user_id), r.wanted.user_id].into_iter().flatten().collect();
    for week in r.weeks()? {
        touch(&mut tx, &week).await?;
        super::mark_published(&mut tx, me, &week, &at).await?;
        tell(&mut tx, me, &week, &people, true, &at).await?;
    }
    forget(&mut tx, id).await?;
    settle(&mut tx, me).await?;
    tx.commit().await?;
    let (shift, swapped) = (r.wanted.id, r.in_return.is_some());
    tracing::info!(target: "audit", log = "audit", event = "time.roster_shift_passed_on", shift, swapped, by = %me.label);
    Ok(())
}

// ---- What people see ----

/// How many requests wait for the caller; none while this is off.
pub async fn waiting(pool: &SqlitePool, me: &Me) -> AppResult<Option<usize>> {
    if !db::settings(pool).await?.roster_swaps {
        return Ok(None);
    }
    let mut db = pool.acquire().await?;
    let market = Market::load(&mut db).await?;
    Ok(Some(requests(&mut db).await?.iter().filter(|r| market.stands(r) && decides(me, r)).count()))
}

fn decides(me: &Me, r: &Request) -> bool {
    if r.agreed {
        me.plans
    } else {
        me.user_id.is_some() && r.wanted.user_id == me.user_id
    }
}

/// What the draft would be warned of that it isn't yet.
async fn new_warnings(pool: &SqlitePool, r: &Request) -> AppResult<Vec<RosterWarning>> {
    let mut found = Vec::new();
    for week in r.weeks()? {
        let (monday, sunday) = bounds(&week)?;
        let context = checks::Context::load(pool, (monday, sunday), None, None).await?;
        let mut shifts = shifts_of(pool, false, (monday, sunday)).await?;
        let before = checks::warnings(pool, &context, monday, &shifts).await?;
        for (s, user) in r.after() {
            if let Some(planned) = shifts.iter_mut().find(|p| p.id == s.id) {
                planned.user_id = user;
            }
        }
        let after = checks::warnings(pool, &context, monday, &shifts).await?;
        found.extend(after.into_iter().filter(|w| w.user_id.is_some() && !before.contains(w)));
    }
    Ok(found)
}

/// Shifts to take, the caller's own, and the requests they made or have a
/// say in.
pub async fn view(state: &AppState, me: &Me) -> AppResult<Swaps> {
    switched_on(&state.pool).await?;
    let own = me.own()?;
    let mut tx = state.pool.begin().await?;
    let market = Market::load(&mut tx).await?;
    let standing: Vec<Request> = requests(&mut tx).await?.into_iter().filter(|r| market.stands(r)).collect();
    tx.commit().await?;
    let (people, positions) = (People::load(state).await, position_names(&state.pool).await?);
    let seen = |s: &Shift| shift_view(s.clone(), &people, &positions);

    let mut shifts: Vec<&Shift> = market.shifts.values().collect();
    shifts.sort_by_key(|s| (&s.date, &s.start_time, &s.end_time, s.id));
    let mine = |s: &&&Shift| s.user_id == Some(own);
    let mut found = Swaps {
        available: shifts.iter().filter(|s| !mine(s) && market.free(s)).map(|s| seen(s)).collect(),
        own: shifts.iter().filter(mine).map(|s| OwnShift { offered: market.offered.contains(&s.id), shift: seen(s) }).collect(),
        requests: Vec::new(),
    };
    for r in standing {
        let decides = decides(me, &r);
        if r.user_id != own && r.wanted.user_id != Some(own) && !decides {
            continue;
        }
        let warnings = if decides && r.agreed { Some(new_warnings(&state.pool, &r).await?) } else { None };
        found.requests.push(ShiftRequest {
            id: r.id,
            user_id: r.user_id,
            user_name: people.name(r.user_id),
            shift: seen(&r.wanted),
            in_return: r.in_return.as_ref().map(seen),
            agreed: r.agreed,
            decides,
            warnings,
        });
    }
    Ok(found)
}
