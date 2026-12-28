//! Shift rosters (ADR 99): the draft planners work on, the published
//! weeks everyone else reads, and the mails that tell people about them.
//! The usual week is in `usual`, what planners are warned of in `checks`, and
//! how shifts change hands in `swaps`.

pub mod checks;
pub mod swaps;
pub mod usual;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use jiff::civil::{Date, DateTime};
use jiff::{SignedDuration, Timestamp, ToSpan};
use sqlx::{Sqlite, SqlitePool, Transaction};
use tiny_auth_client::api::{AdminNotice, NoticeText, UserNotice};
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::http::ApiError;
use tiny_core::i18n::{Locale, Tr};
use tiny_time_api::*;

use crate::access::Me;
use crate::i18n::validation_err;
use crate::worktime::{Span, Work};
use crate::{clock, db, AppState};

/// How often a mail is tried that tiny-auth couldn't send, and how far
/// apart.
const TRIES: i64 = 96;
const PAUSE: SignedDuration = SignedDuration::from_mins(15);

fn week_of(date: &str) -> AppResult<String> {
    clock::parse_date(date).map(clock::week_of).ok_or_else(|| validation_err(ValidationError::new("date-invalid")))
}

/// Monday and Sunday; only for a week written the way it is stored.
pub fn bounds(week: &str) -> AppResult<(Date, Date)> {
    clock::week_bounds(week).filter(|(monday, _)| clock::week_of(*monday) == week).ok_or_else(|| AppError::NotFound("no such week".into()))
}

// ---- People ----

/// Who can be planned: everyone with an account who isn't a guest.
#[derive(Default)]
pub struct People {
    pub names: BTreeMap<i64, String>,
    /// tiny-auth didn't answer, so nobody new can be planned.
    pub down: bool,
}

impl People {
    pub async fn load(state: &AppState) -> People {
        match state.auth.list_users().await {
            Ok(Some(users)) => {
                let name = |u: tiny_auth_client::api::UserSummary| (u.id, if u.name.trim().is_empty() { u.email } else { u.name });
                People { names: users.into_iter().filter(|u| !u.guest).map(name).collect(), down: false }
            }
            // Sign-in is off (dev mode).
            Ok(None) => People { names: [(crate::access::DEV_USER, "Dev".to_string())].into(), down: false },
            Err(e) => {
                tracing::warn!("the roster has no names, tiny-auth doesn't answer: {e}");
                People { names: BTreeMap::new(), down: true }
            }
        }
    }

    pub fn name(&self, id: i64) -> String {
        self.names.get(&id).cloned().unwrap_or_else(|| format!("#{id}"))
    }

    /// Fails unless `id` can be planned.
    fn check(&self, id: i64) -> AppResult<()> {
        if self.names.contains_key(&id) {
            Ok(())
        } else if self.down {
            Err(AppError::Unavailable("tiny-auth can't be reached".into()))
        } else {
            Err(validation_err(ValidationError::new("shift-person-unknown")))
        }
    }
}

// ---- Positions ----

pub async fn positions(pool: &SqlitePool) -> AppResult<Vec<Position>> {
    Ok(sqlx::query_as("SELECT * FROM roster_positions ORDER BY name").fetch_all(pool).await?)
}

async fn position(pool: &SqlitePool, id: i64) -> AppResult<Position> {
    Ok(sqlx::query_as("SELECT * FROM roster_positions WHERE id = ?").bind(id).fetch_one(pool).await?)
}

fn taken(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Database(d) if d.is_unique_violation() => validation_err(ValidationError::new("position-name-taken")),
        e => e.into(),
    }
}

/// Adds a position, or brings back a deleted one of that name.
pub async fn add_position(pool: &SqlitePool, me: &Me, input: &PositionInput) -> AppResult<Position> {
    me.require_planner()?;
    input.validate().map_err(validation_err)?;
    let name = input.name.trim();
    let back = sqlx::query_as("UPDATE roster_positions SET archived = 0, name = ?1 WHERE name = ?1 AND archived = 1 RETURNING *");
    if let Some(p) = back.bind(name).fetch_optional(pool).await? {
        return Ok(p);
    }
    sqlx::query_as("INSERT INTO roster_positions (name) VALUES (?) RETURNING *").bind(name).fetch_one(pool).await.map_err(taken)
}

pub async fn rename_position(pool: &SqlitePool, me: &Me, id: i64, input: &PositionInput) -> AppResult<Position> {
    me.require_planner()?;
    input.validate().map_err(validation_err)?;
    let renamed = sqlx::query_as("UPDATE roster_positions SET name = ? WHERE id = ? RETURNING *").bind(input.name.trim()).bind(id);
    renamed.fetch_one(pool).await.map_err(taken)
}

/// Takes a position off the list. Shifts that have it keep its name.
pub async fn delete_position(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    me.require_planner()?;
    let mut tx = begin_write(pool).await?;
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shifts WHERE position_id = ?1) OR EXISTS (SELECT 1 FROM published_shifts WHERE position_id = ?1)
             OR EXISTS (SELECT 1 FROM usual_shifts WHERE position_id = ?1)",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    let sql = if used { "UPDATE roster_positions SET archived = 1 WHERE id = ?" } else { "DELETE FROM roster_positions WHERE id = ?" };
    if sqlx::query(sql).bind(id).execute(&mut *tx).await?.rows_affected() == 0 {
        return Err(AppError::NotFound("no such position".into()));
    }
    Ok(tx.commit().await?)
}

// ---- Shifts ----

pub async fn shift(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<Shift> {
    me.require_planner()?;
    Ok(sqlx::query_as("SELECT * FROM shifts WHERE id = ?").bind(id).fetch_one(pool).await?)
}

/// Counts a change of the week's draft.
async fn touch(tx: &mut Transaction<'_, Sqlite>, week: &str) -> AppResult<()> {
    sqlx::query("INSERT INTO roster_weeks (week, revision) VALUES (?, 1) ON CONFLICT(week) DO UPDATE SET revision = revision + 1")
        .bind(week)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// `before`: the shift as it is, whose person and position may stay even
/// if they couldn't be chosen any more.
async fn check(state: &AppState, me: &Me, input: &ShiftInput, before: Option<&Shift>) -> AppResult<()> {
    me.require_planner()?;
    input.validate().map_err(validation_err)?;
    if let Some(user) = input.user_id.filter(|u| before.and_then(|b| b.user_id) != Some(*u)) {
        People::load(state).await.check(user)?;
    }
    if let Some(id) = input.position_id.filter(|p| before.and_then(|b| b.position_id) != Some(*p)) {
        let open = position(&state.pool, id).await.is_ok_and(|p| !p.archived);
        if !open {
            return Err(validation_err(ValidationError::new("shift-position-unknown")));
        }
    }
    Ok(())
}

fn clock_text(time: &str) -> String {
    parse_clock(time).map(format_clock).unwrap_or_default()
}

/// `s` with times as they are stored; its id doesn't matter.
async fn insert(tx: &mut Transaction<'_, Sqlite>, s: &Shift) -> AppResult<Shift> {
    let added = sqlx::query_as(
        "INSERT INTO shifts (user_id, date, start_time, end_time, break_minutes, position_id, note) VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *",
    );
    let added = added.bind(s.user_id).bind(&s.date).bind(&s.start_time).bind(&s.end_time);
    Ok(added.bind(s.break_minutes).bind(s.position_id).bind(&s.note).fetch_one(&mut **tx).await?)
}

/// Plans one shift, or the same one on several days, all or nothing.
pub async fn add_shifts(state: &AppState, me: &Me, input: &ShiftInput, dates: &[String]) -> AppResult<Vec<Shift>> {
    check(state, me, input, None).await?;
    for date in dates {
        check_date(date).map_err(validation_err)?;
    }
    let mut added = Vec::new();
    let mut tx = begin_write(&state.pool).await?;
    for date in dates {
        let shift = Shift {
            id: 0,
            user_id: input.user_id,
            date: date.clone(),
            start_time: clock_text(&input.start_time),
            end_time: clock_text(&input.end_time),
            break_minutes: input.break_minutes,
            position_id: input.position_id,
            note: input.note.trim().to_string(),
        };
        added.push(insert(&mut tx, &shift).await?);
        touch(&mut tx, &week_of(date)?).await?;
    }
    tx.commit().await?;
    Ok(added)
}

pub async fn update_shift(state: &AppState, me: &Me, id: i64, input: &ShiftInput) -> AppResult<Shift> {
    let before = shift(&state.pool, me, id).await?;
    check(state, me, input, Some(&before)).await?;
    let mut tx = begin_write(&state.pool).await?;
    let from: String = sqlx::query_scalar("SELECT date FROM shifts WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
    let after: Shift = sqlx::query_as(
        "UPDATE shifts SET user_id = ?, date = ?, start_time = ?, end_time = ?, break_minutes = ?, position_id = ?, note = ?
         WHERE id = ? RETURNING *",
    )
    .bind(input.user_id)
    .bind(&input.date)
    .bind(clock_text(&input.start_time))
    .bind(clock_text(&input.end_time))
    .bind(input.break_minutes)
    .bind(input.position_id)
    .bind(input.note.trim())
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    for week in BTreeSet::from([week_of(&from)?, week_of(&after.date)?]) {
        touch(&mut tx, &week).await?;
    }
    tx.commit().await?;
    Ok(after)
}

pub async fn delete_shift(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<Shift> {
    me.require_planner()?;
    let mut tx = begin_write(pool).await?;
    let gone: Shift = sqlx::query_as("DELETE FROM shifts WHERE id = ? RETURNING *").bind(id).fetch_one(&mut *tx).await?;
    touch(&mut tx, &week_of(&gone.date)?).await?;
    tx.commit().await?;
    Ok(gone)
}

// ---- Weeks ----

async fn shifts_of<'e>(db: impl sqlx::Executor<'e, Database = Sqlite>, published: bool, (from, to): (Date, Date)) -> AppResult<Vec<Shift>> {
    let sql = match published {
        true => "SELECT * FROM published_shifts WHERE date BETWEEN ? AND ? ORDER BY date, start_time, end_time, id",
        false => "SELECT * FROM shifts WHERE date BETWEEN ? AND ? ORDER BY date, start_time, end_time, id",
    };
    Ok(sqlx::query_as(sql).bind(from.to_string()).bind(to.to_string()).fetch_all(db).await?)
}

/// Someone's own published shifts, both days included.
pub async fn own_shifts(pool: &SqlitePool, me: &Me, window: (Date, Date)) -> AppResult<Vec<Shift>> {
    let own = me.own()?;
    let mut shifts = shifts_of(pool, true, window).await?;
    shifts.retain(|s| s.user_id == Some(own));
    Ok(shifts)
}

/// The shifts that are over at `now` and that no hours are recorded for:
/// nothing at that time, and nothing on that day without a time.
pub fn to_take_over(shifts: Vec<Shift>, entries: &[Entry], now: DateTime) -> Vec<Shift> {
    let wanted = |s: &Shift| {
        let (Some(day), Some(span)) = (clock::parse_date(&s.date), Span::of(&s.start_time, &s.end_time, 0)) else { return false };
        let over = day.at(0, 0, 0, 0).checked_add(span.to.minutes()).is_ok_and(|end| end <= now);
        let there = Work::of_entries(&entries.iter().filter(|e| e.date == s.date).collect::<Vec<_>>());
        over && there.untimed == 0 && !there.spans.iter().any(|e| e.overlaps(&span))
    };
    shifts.into_iter().filter(wanted).collect()
}

/// Where the break of a shift may have been: around the middle, starting
/// at a quarter of an hour. People correct it when they take the shift
/// over.
pub fn likely_break(s: &Shift) -> Option<(String, String)> {
    let span = Span::of(&s.start_time, &s.end_time, s.break_minutes).filter(|s| s.pause > 0)?;
    let from = span.from + (span.to - span.from - span.pause) / 2;
    // Never before the shift starts.
    let from = if from - from % 15 > span.from { from - from % 15 } else { from };
    let clock = |m: i64| format_clock(m.rem_euclid(24 * 60));
    Some((clock(from), clock(from + span.pause)))
}

/// Ids don't count.
fn same(a: &Shift, b: &Shift) -> bool {
    *a == Shift { id: a.id, ..b.clone() }
}

/// What publishing a draft would change.
#[derive(Debug, Default, PartialEq)]
pub struct Difference {
    /// Ids of shifts in the draft that aren't published like this.
    pub new: HashSet<i64>,
    /// Published shifts that aren't in the draft like this.
    pub gone: Vec<Shift>,
    /// Whose shifts differ. Open ones are nobody's.
    pub people: BTreeSet<i64>,
}

impl Difference {
    /// Ids don't count: a shift that was deleted and planned again the
    /// same way hasn't changed.
    fn between(published: &[Shift], draft: &[Shift]) -> Difference {
        let mut gone = published.to_vec();
        let mut new = HashSet::new();
        let mut people = BTreeSet::new();
        for s in draft {
            if let Some(i) = gone.iter().position(|p| same(p, s)) {
                gone.remove(i);
            } else {
                new.insert(s.id);
                people.extend(s.user_id);
            }
        }
        people.extend(gone.iter().filter_map(|s| s.user_id));
        Difference { new, gone, people }
    }

    pub fn is_empty(&self) -> bool {
        self.new.is_empty() && self.gone.is_empty()
    }
}

#[derive(sqlx::FromRow, Default)]
struct WeekRow {
    revision: i64,
    published_at: Option<String>,
}

async fn week_row<'e>(db: impl sqlx::Executor<'e, Database = Sqlite>, week: &str) -> AppResult<WeekRow> {
    let row = sqlx::query_as("SELECT revision, published_at FROM roster_weeks WHERE week = ?").bind(week).fetch_optional(db).await?;
    Ok(row.unwrap_or_default())
}

/// A week as someone may see it.
pub struct Week {
    pub from: Date,
    pub to: Date,
    pub published_at: Option<String>,
    pub everyone: bool,
    pub shifts: Vec<Shift>,
    /// Only for the draft.
    pub draft: Option<Draft>,
}

pub struct Draft {
    pub revision: i64,
    pub difference: Difference,
    /// How many people get a mail when it is published.
    pub to_tell: usize,
}

/// What the draft is checked against, and what that found.
pub struct Checked {
    pub context: checks::Context,
    pub warnings: Vec<RosterWarning>,
}

impl Checked {
    pub async fn load(pool: &SqlitePool, w: &Week) -> AppResult<Checked> {
        let context = checks::Context::load(pool, (w.from, w.to), None, None).await?;
        let warnings = checks::warnings(pool, &context, w.from, &w.shifts).await?;
        Ok(Checked { context, warnings })
    }
}

/// Who has to hear of a change: not who made it, and nobody once the week
/// is over.
fn to_tell(people: &BTreeSet<i64>, me: &Me, sunday: Date) -> Vec<i64> {
    if sunday < clock::today(&tiny_core::fmt::tz()) {
        return Vec::new();
    }
    people.iter().copied().filter(|u| me.user_id != Some(*u)).collect()
}

/// The draft, for planners.
pub async fn draft(pool: &SqlitePool, me: &Me, week: &str) -> AppResult<Week> {
    me.require_planner()?;
    let (from, to) = bounds(week)?;
    // One snapshot, so that the revision belongs to these shifts.
    let mut tx = pool.begin().await?;
    let row = week_row(&mut *tx, week).await?;
    let shifts = shifts_of(&mut *tx, false, (from, to)).await?;
    let published = shifts_of(&mut *tx, true, (from, to)).await?;
    tx.commit().await?;
    let difference = Difference::between(&published, &shifts);
    let to_tell = to_tell(&difference.people, me, to).len();
    let draft = Draft { revision: row.revision, difference, to_tell };
    Ok(Week { from, to, published_at: row.published_at, everyone: true, shifts, draft: Some(draft) })
}

/// The published week: everyone's shifts for planners and if the settings
/// say so, else the caller's own.
pub async fn published(pool: &SqlitePool, me: &Me, week: &str) -> AppResult<Week> {
    let own = me.own()?;
    let (from, to) = bounds(week)?;
    let everyone = me.plans || db::settings(pool).await?.roster_for_everyone;
    let row = week_row(pool, week).await?;
    let mut shifts = shifts_of(pool, true, (from, to)).await?;
    shifts.retain(|s| everyone || s.user_id == Some(own));
    Ok(Week { from, to, published_at: row.published_at, everyone, shifts, draft: None })
}

/// Publishes the draft as it was at `revision` and notes who has to hear
/// of it; [`send_notices`] mails them soon.
pub async fn publish(pool: &SqlitePool, me: &Me, week: &str, revision: i64) -> AppResult<()> {
    me.require_planner()?;
    let (from, to) = bounds(week)?;
    let mut tx = begin_write(pool).await?;
    let row = week_row(&mut *tx, week).await?;
    if row.revision != revision {
        let message = crate::i18n::tr_en().t("roster-changed-meanwhile");
        return Err(AppError::ConflictCode { code: "roster-changed-meanwhile".into(), args: Vec::new(), message });
    }
    let draft = shifts_of(&mut *tx, false, (from, to)).await?;
    let difference = Difference::between(&shifts_of(&mut *tx, true, (from, to)).await?, &draft);
    if difference.is_empty() && (row.published_at.is_some() || draft.is_empty()) {
        return Err(validation_err(ValidationError::new("roster-nothing-to-publish")));
    }
    let days = (from.to_string(), to.to_string());
    sqlx::query("DELETE FROM published_shifts WHERE date BETWEEN ? AND ?").bind(&days.0).bind(&days.1).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO published_shifts (id, user_id, date, start_time, end_time, break_minutes, position_id, note)
         SELECT id, user_id, date, start_time, end_time, break_minutes, position_id, note FROM shifts WHERE date BETWEEN ? AND ?",
    )
    .bind(&days.0)
    .bind(&days.1)
    .execute(&mut *tx)
    .await?;
    let now = Timestamp::now().to_string();
    mark_published(&mut tx, me, week, &now).await?;
    let told = tell(&mut tx, me, week, &difference.people, row.published_at.is_some(), &now).await?;
    swaps::settle(&mut tx, me).await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "time.roster_published", week, told, by = %me.label);
    Ok(())
}

async fn mark_published(tx: &mut Transaction<'_, Sqlite>, me: &Me, week: &str, now: &str) -> AppResult<()> {
    sqlx::query("UPDATE roster_weeks SET published_at = ?, published_by = ?, publisher_id = ? WHERE week = ?")
        .bind(now)
        .bind(&me.label)
        .bind(me.user_id)
        .bind(week)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Notes a mail with their shifts of the week for everyone among `people`
/// who has to hear of it, and says for how many. `again`: the week had
/// been published before.
async fn tell(tx: &mut Transaction<'_, Sqlite>, me: &Me, week: &str, people: &BTreeSet<i64>, again: bool, now: &str) -> AppResult<usize> {
    let told = to_tell(people, me, bounds(week)?.1);
    for user in &told {
        // A mail still waiting from the first time stays a first one.
        sqlx::query(
            "INSERT INTO roster_notices (week, user_id, again, created_at, next_at) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(week, user_id) DO UPDATE SET created_at = excluded.created_at, next_at = excluded.next_at, tries = 0",
        )
        .bind(week)
        .bind(user)
        .bind(again)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(told.len())
}

/// Position names by id, deleted ones included.
pub async fn position_names(pool: &SqlitePool) -> AppResult<HashMap<i64, String>> {
    Ok(positions(pool).await?.into_iter().map(|p| (p.id, p.name)).collect())
}

fn shift_view(shift: Shift, people: &People, positions: &HashMap<i64, String>) -> ShiftView {
    ShiftView {
        user_name: shift.user_id.map(|u| people.name(u)),
        position_name: shift.position_id.and_then(|p| positions.get(&p).cloned()),
        minutes: shift.minutes(),
        shift,
    }
}

/// Someone's own published shifts with their names.
pub async fn own_views(state: &AppState, me: &Me, window: (Date, Date)) -> AppResult<Vec<ShiftView>> {
    let (people, positions) = (People::load(state).await, position_names(&state.pool).await?);
    let shifts = own_shifts(&state.pool, me, window).await?;
    Ok(shifts.into_iter().map(|s| shift_view(s, &people, &positions)).collect())
}

/// A week for the REST API.
pub async fn view(state: &AppState, week: &str, w: Week) -> AppResult<Roster> {
    let people = People::load(state).await;
    let positions = position_names(&state.pool).await?;
    let checked = match &w.draft {
        Some(_) => Some(Checked::load(&state.pool, &w).await?),
        None => None,
    };
    let hours = checked.as_ref().map(|c| {
        let mut users: BTreeSet<i64> = people.names.keys().copied().collect();
        users.extend(w.shifts.iter().filter_map(|s| s.user_id));
        let hours = |user: i64| PlannedHours {
            user_id: user,
            user_name: people.name(user),
            planned_minutes: w.shifts.iter().filter(|s| s.user_id == Some(user)).map(Shift::minutes).sum(),
            contracted_minutes: c.context.contracted(user, w.from),
        };
        users.into_iter().map(hours).filter(|h| h.planned_minutes > 0 || h.contracted_minutes.is_some()).collect()
    });
    let shifts = w.shifts.into_iter().map(|shift| shift_view(shift, &people, &positions));
    Ok(Roster {
        week: week.to_string(),
        from: w.from.to_string(),
        to: w.to.to_string(),
        published_at: w.published_at,
        everyone: w.everyone,
        changed: w.draft.as_ref().map(|d| !d.difference.is_empty()),
        revision: w.draft.as_ref().map(|d| d.revision),
        warnings: checked.map(|c| c.warnings),
        hours,
        shifts: shifts.collect(),
    })
}

// ---- Mails ----

/// The times of a shift, and that it ends on the next day.
pub fn times(tr: &Tr, s: &Shift) -> String {
    let next_day = if s.end_time < s.start_time { format!(" ({})", tr.t("shift-next-day")) } else { String::new() };
    format!("{}–{}{next_day}", s.start_time, s.end_time)
}

/// Position, break and note of a shift.
pub fn details(tr: &Tr, s: &Shift, positions: &HashMap<i64, String>) -> String {
    let position = s.position_id.and_then(|p| positions.get(&p).cloned());
    let pause = (s.break_minutes > 0).then(|| tr.t_var("shift-break-of", "minutes", s.break_minutes));
    let note = Some(s.note.clone()).filter(|n| !n.is_empty());
    [position, pause, note].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

pub fn weekday(tr: &Tr, date: Date) -> String {
    tr.t(&format!("weekday-{}", date.weekday().to_monday_one_offset()))
}

/// A shift in a mail: its day, times and details.
fn line(tr: &Tr, fmt: &Fmt, s: &Shift, positions: &HashMap<i64, String>) -> String {
    let day = clock::parse_date(&s.date).map(|d| weekday(tr, d)).unwrap_or_default();
    let details = Some(details(tr, s, positions)).filter(|d| !d.is_empty()).map(|d| format!(" · {d}")).unwrap_or_default();
    format!("{day}, {}: {}{details}", fmt.date(&s.date), times(tr, s))
}

fn base_url() -> String {
    let url = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "time").map(|a| a.public_url).unwrap_or_default();
    url.trim_end_matches('/').to_string()
}

fn text(locale: Locale, week: &str, monday: Date, again: bool, shifts: &[&Shift], positions: &HashMap<i64, String>) -> NoticeText {
    let tr = crate::i18n::tr_for(locale);
    let fmt = Fmt::new(locale);
    let monday = fmt.date(&monday.to_string());
    let what = match shifts {
        [] => tr.t("roster-mail-none"),
        _ => shifts.iter().map(|s| line(&tr, &fmt, s, positions)).collect::<Vec<_>>().join("\n"),
    };
    let link = format!("{}/roster?week={week}", base_url());
    let (subject, intro) = match again {
        true => ("roster-mail-subject-again", "roster-mail-intro-again"),
        false => ("roster-mail-subject", "roster-mail-intro"),
    };
    let body = [tr.t_var(intro, "date", monday.as_str()), what, link].join("\n\n");
    NoticeText { locale: tr.lang().to_string(), subject: tr.t_var(subject, "date", monday.as_str()), body: format!("{body}\n") }
}

#[derive(sqlx::FromRow)]
struct NoticeRow {
    week: String,
    user_id: i64,
    again: bool,
    created_at: String,
    tries: i64,
}

/// Sends a mail that was tried `tries` times. `false`: try again later.
async fn mail(state: &AppState, notice: &UserNotice, tries: i64) -> bool {
    let Err(e) = state.auth.notify_user(notice).await else { return true };
    // An account that is gone won't come back.
    let refused = matches!(&e, ApiError::Status { status: 400..=499, .. });
    let given_up = refused || tries + 1 >= TRIES;
    tracing::warn!(user = notice.user_id, given_up, "a mail about the roster wasn't sent: {e}");
    given_up
}

/// Mails everyone who has to hear of a published week.
pub async fn send_notices(state: &AppState) -> AppResult<()> {
    let now = Timestamp::now();
    let rows: Vec<NoticeRow> = sqlx::query_as(
        "SELECT week, user_id, again, created_at, tries FROM roster_notices WHERE next_at <= ? ORDER BY created_at, user_id",
    )
    .bind(now.to_string())
    .fetch_all(&state.pool)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let today = clock::today(&tiny_core::fmt::tz());
    let positions = position_names(&state.pool).await?;
    for row in rows {
        let (monday, sunday) = bounds(&row.week)?;
        let mut done = sunday < today;
        if !done {
            let shifts = shifts_of(&state.pool, true, (monday, sunday)).await?;
            let own: Vec<&Shift> = shifts.iter().filter(|s| s.user_id == Some(row.user_id)).collect();
            let texts = Locale::ALL.iter().map(|l| text(*l, &row.week, monday, row.again, &own, &positions)).collect();
            let notice = UserNotice { user_id: row.user_id, notice: AdminNotice { texts }, members_only: true };
            done = mail(state, &notice, row.tries).await;
        }
        // Published again meanwhile: that mail is still to come.
        let query = match done {
            true => sqlx::query("DELETE FROM roster_notices WHERE week = ? AND user_id = ? AND created_at = ?"),
            false => {
                sqlx::query("UPDATE roster_notices SET tries = tries + 1, next_at = ? WHERE week = ? AND user_id = ? AND created_at = ?")
                    .bind(now.saturating_add(PAUSE).unwrap_or(now).to_string())
            }
        };
        query.bind(&row.week).bind(row.user_id).bind(&row.created_at).execute(&state.pool).await?;
    }
    Ok(())
}

/// Sends them from now on, one process at a time (ADR 70).
pub fn spawn_notices(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if !state.auth.is_enabled() {
            tracing::info!("nobody is mailed about the roster without tiny-auth");
            return;
        }
        let mut every = tokio::time::interval(Duration::from_secs(30));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            if !tiny_core::features::job_may_run("time.roster").await {
                continue;
            }
            match tiny_core::lease::acquire(&state.pool, "roster").await {
                Ok(Some(lease)) => {
                    for sent in [send_notices(&state).await, swaps::send_messages(&state).await] {
                        if let Err(e) = sent {
                            tracing::warn!("mails about the roster weren't sent: {e}");
                        }
                    }
                    lease.release().await;
                }
                Ok(None) => {}
                Err(e) => tracing::warn!("taking the lease for the roster failed: {e}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shift_is_offered_once_it_is_over_and_nothing_is_recorded() {
        let shift = |day: &str, start: &str, end: &str| Shift {
            date: day.into(),
            start_time: start.into(),
            end_time: end.into(),
            ..Default::default()
        };
        let entry = |day: &str, times: Option<(&str, &str)>| Entry {
            date: day.into(),
            minutes: 60,
            start_time: times.map(|t| t.0.to_string()),
            end_time: times.map(|t| t.1.to_string()),
            ..Default::default()
        };
        let all = vec![
            shift("2026-11-09", "08:00", "12:00"),
            shift("2026-11-09", "14:00", "18:00"),
            shift("2026-11-10", "08:00", "16:00"),
            shift("2026-11-11", "22:00", "06:00"),
        ];
        let entries = [entry("2026-11-09", Some(("12:00", "15:00"))), entry("2026-11-10", None)];
        let at = |text: &str| to_take_over(all.clone(), &entries, text.parse().unwrap());
        assert_eq!(at("2026-11-12T06:00"), [all[0].clone(), all[3].clone()]);
        assert_eq!(at("2026-11-12T05:59"), [all[0].clone()], "it ends the next morning");
        assert!(at("2026-11-09T11:00").is_empty());
    }

    #[test]
    fn the_break_is_proposed_around_the_middle() {
        let of = |start: &str, end: &str, pause| {
            likely_break(&Shift { start_time: start.into(), end_time: end.into(), break_minutes: pause, ..Default::default() })
        };
        let at = |from: &str, to: &str| Some((from.to_string(), to.to_string()));
        assert_eq!(of("08:00", "16:30", 30), at("12:00", "12:30"));
        assert_eq!(of("22:00", "06:00", 45), at("01:30", "02:15"));
        assert_eq!(of("09:10", "09:50", 20), at("09:15", "09:35"), "it stays within a short one");
        assert_eq!(of("08:00", "12:00", 0), None);
    }

    #[test]
    fn only_real_changes_count() {
        let shift = |id, user, start: &str| Shift {
            id,
            user_id: user,
            date: "2026-12-28".into(),
            start_time: start.into(),
            end_time: "17:00".into(),
            ..Default::default()
        };
        let before = [shift(1, Some(3), "08:00"), shift(2, Some(5), "09:00"), shift(3, None, "10:00")];
        let same = [shift(9, Some(5), "09:00"), shift(8, None, "10:00"), shift(7, Some(3), "08:00")];
        assert!(Difference::between(&before, &same).is_empty());
        let after = [shift(1, Some(3), "08:00"), shift(2, Some(6), "09:00"), shift(4, Some(3), "08:00")];
        let d = Difference::between(&before, &after);
        assert_eq!((d.new, d.people), (HashSet::from([2, 4]), BTreeSet::from([3, 5, 6])));
        assert_eq!(d.gone, [before[1].clone(), before[2].clone()]);
    }
}
