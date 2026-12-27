//! The usual week, and filling a week from it or from another one
//! (ADR 99).

use std::collections::HashSet;

use jiff::civil::{date, Date};
use sqlx::{Sqlite, SqlitePool};
use tiny_core::db::begin_write;
use tiny_core::error::{AppError, AppResult};
use tiny_time_api::*;

use super::checks::Context;
use super::{bounds, clock_text, insert, shifts_of, touch, week_of, People};
use crate::access::Me;
use crate::i18n::validation_err;
use crate::{clock, AppState};

/// Stands for the usual week where dates are needed: a Monday.
pub const MONDAY: Date = date(2024, 1, 1);

fn on_weekday(weekday: i64) -> AppResult<String> {
    let day = usize::try_from(weekday - 1).ok().and_then(|i| clock::days(MONDAY).get(i).copied());
    day.map(|d| d.to_string()).ok_or_else(|| validation_err(ValidationError::new("date-invalid")))
}

async fn check(state: &AppState, me: &Me, input: &UsualShiftInput, before: Option<&UsualShift>) -> AppResult<()> {
    let i = input.clone();
    let shift = ShiftInput {
        user_id: i.user_id,
        date: on_weekday(i.weekday)?,
        start_time: i.start_time,
        end_time: i.end_time,
        break_minutes: i.break_minutes,
        position_id: i.position_id,
        note: i.note,
    };
    let before = before.map(|b| on_weekday(b.weekday).map(|date| b.on(date))).transpose()?;
    super::check(state, me, &shift, before.as_ref()).await
}

pub async fn list(pool: &SqlitePool, me: &Me) -> AppResult<Vec<UsualShift>> {
    me.require_planner()?;
    read(pool).await
}

async fn read<'e>(db: impl sqlx::Executor<'e, Database = Sqlite>) -> AppResult<Vec<UsualShift>> {
    Ok(sqlx::query_as("SELECT * FROM usual_shifts ORDER BY weekday, start_time, end_time, id").fetch_all(db).await?)
}

pub async fn get(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<UsualShift> {
    me.require_planner()?;
    Ok(sqlx::query_as("SELECT * FROM usual_shifts WHERE id = ?").bind(id).fetch_one(pool).await?)
}

/// Adds one shift, or the same one on several weekdays.
pub async fn add(state: &AppState, me: &Me, input: &UsualShiftInput, weekdays: &[i64]) -> AppResult<Vec<UsualShift>> {
    check(state, me, input, None).await?;
    let mut added = Vec::new();
    let mut tx = begin_write(&state.pool).await?;
    for weekday in weekdays {
        on_weekday(*weekday)?;
        let shift = sqlx::query_as(
            "INSERT INTO usual_shifts (user_id, weekday, start_time, end_time, break_minutes, position_id, note)
             VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *",
        )
        .bind(input.user_id)
        .bind(weekday)
        .bind(clock_text(&input.start_time))
        .bind(clock_text(&input.end_time))
        .bind(input.break_minutes)
        .bind(input.position_id)
        .bind(input.note.trim())
        .fetch_one(&mut *tx)
        .await?;
        added.push(shift);
    }
    tx.commit().await?;
    Ok(added)
}

pub async fn update(state: &AppState, me: &Me, id: i64, input: &UsualShiftInput) -> AppResult<UsualShift> {
    let before = get(&state.pool, me, id).await?;
    check(state, me, input, Some(&before)).await?;
    let changed = sqlx::query_as(
        "UPDATE usual_shifts SET user_id = ?, weekday = ?, start_time = ?, end_time = ?, break_minutes = ?, position_id = ?, note = ?
         WHERE id = ? RETURNING *",
    )
    .bind(input.user_id)
    .bind(input.weekday)
    .bind(clock_text(&input.start_time))
    .bind(clock_text(&input.end_time))
    .bind(input.break_minutes)
    .bind(input.position_id)
    .bind(input.note.trim())
    .bind(id);
    Ok(changed.fetch_one(&state.pool).await?)
}

pub async fn delete(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    me.require_planner()?;
    match sqlx::query("DELETE FROM usual_shifts WHERE id = ?").bind(id).execute(pool).await?.rows_affected() {
        0 => Err(AppError::NotFound("no such shift".into())),
        _ => Ok(()),
    }
}

// ---- Filling a week ----

/// Weeks before `week` that have shifts, the latest first.
pub async fn weeks_before(pool: &SqlitePool, me: &Me, week: &str, most: usize) -> AppResult<Vec<String>> {
    me.require_planner()?;
    let (monday, _) = bounds(week)?;
    let dates: Vec<String> = sqlx::query_scalar("SELECT DISTINCT date FROM shifts WHERE date < ? ORDER BY date DESC")
        .bind(monday.to_string())
        .fetch_all(pool)
        .await?;
    let mut weeks: Vec<String> = Vec::new();
    for date in dates {
        let week = week_of(&date)?;
        if weeks.last() != Some(&week) {
            if weeks.len() == most {
                break;
            }
            weeks.push(week);
        }
    }
    Ok(weeks)
}

/// The shifts to fill a week from, moved to its days.
async fn source(tx: &mut sqlx::SqliteConnection, from: Option<&str>, monday: Date) -> AppResult<Vec<Shift>> {
    let days: Vec<String> = clock::days(monday).iter().map(|d| d.to_string()).collect();
    let on = |weekday: i64| usize::try_from(weekday - 1).ok().and_then(|i| days.get(i).cloned()).unwrap_or_default();
    match from {
        None => Ok(read(&mut *tx).await?.iter().map(|s| s.on(on(s.weekday))).collect()),
        Some(week) => {
            let weekday = |s: &Shift| clock::parse_date(&s.date).map_or(0, |d| i64::from(d.weekday().to_monday_one_offset()));
            let shifts = shifts_of(&mut *tx, false, bounds(week)?).await?;
            Ok(shifts.into_iter().map(|s| Shift { date: on(weekday(&s)), ..s }).collect())
        }
    }
}

/// What filling a week does.
#[derive(Debug, Default, PartialEq)]
struct Filling {
    add: Vec<Shift>,
    /// Shifts that stay out, and why.
    left_out: Vec<(Shift, &'static str)>,
}

/// A day on which someone already has a shift stays as it is, and so does
/// an open shift that is there. So filling twice changes nothing.
fn filling(source: Vec<Shift>, there: &[Shift], why_not: impl Fn(&Shift) -> Option<&'static str>) -> Filling {
    let planned: HashSet<(i64, &str)> = there.iter().filter_map(|s| Some((s.user_id?, s.date.as_str()))).collect();
    let mut open: Vec<&Shift> = there.iter().filter(|s| s.user_id.is_none()).collect();
    let mut result = Filling::default();
    for s in source {
        let is_there = match s.user_id {
            Some(user) => planned.contains(&(user, s.date.as_str())),
            None => match open.iter().position(|o| super::same(o, &s)) {
                Some(i) => {
                    open.remove(i);
                    true
                }
                None => false,
            },
        };
        if is_there {
            continue;
        }
        match why_not(&s) {
            Some(reason) => result.left_out.push((s, reason)),
            None => result.add.push(s),
        }
    }
    result
}

async fn work_out(
    tx: &mut sqlx::SqliteConnection,
    context: &Context,
    people: &People,
    from: Option<&str>,
    (monday, sunday): (Date, Date),
) -> AppResult<Filling> {
    let source = source(tx, from, monday).await?;
    let there = shifts_of(&mut *tx, false, (monday, sunday)).await?;
    Ok(filling(source, &there, |s| {
        if s.user_id.is_some_and(|u| !people.names.contains_key(&u)) {
            return Some("no-account");
        }
        match s.user_id.and_then(|u| context.away(u, &s.date)) {
            Some(true) => Some("away-half"),
            Some(false) => Some("away"),
            None => clock::parse_date(&s.date).and_then(|d| context.holiday(s.user_id, d)).map(|_| "holiday"),
        }
    }))
}

fn views(left_out: Vec<(Shift, &'static str)>, people: &People) -> Vec<LeftOut> {
    let view = |(s, reason): (Shift, &str)| LeftOut {
        user_name: s.user_id.map(|u| people.name(u)),
        user_id: s.user_id,
        date: s.date,
        start_time: s.start_time,
        end_time: s.end_time,
        reason: reason.into(),
    };
    left_out.into_iter().map(view).collect()
}

/// Plans the shifts of the usual week, or of the week `from`, in `week`.
/// Days off and public holidays stay empty and are named.
pub async fn fill(state: &AppState, me: &Me, week: &str, from: Option<&str>) -> AppResult<FilledRoster> {
    me.require_planner()?;
    let window = bounds(week)?;
    let people = People::load(state).await;
    if people.down {
        return Err(AppError::Unavailable("tiny-auth can't be reached".into()));
    }
    let context = Context::load(&state.pool, window, None, None).await?;
    let mut tx = begin_write(&state.pool).await?;
    let filling = work_out(&mut tx, &context, &people, from, window).await?;
    for s in &filling.add {
        insert(&mut tx, s).await?;
    }
    if !filling.add.is_empty() {
        touch(&mut tx, week).await?;
    }
    tx.commit().await?;
    Ok(FilledRoster { added: filling.add.len(), left_out: views(filling.left_out, &people) })
}

/// What is still left out of a week that was filled.
pub async fn left_out(
    pool: &SqlitePool,
    me: &Me,
    people: &People,
    context: &Context,
    week: &str,
    from: Option<&str>,
) -> AppResult<Vec<LeftOut>> {
    me.require_planner()?;
    if people.down {
        return Ok(Vec::new());
    }
    let mut tx = pool.begin().await?;
    let filling = work_out(&mut tx, context, people, from, bounds(week)?).await?;
    Ok(views(filling.left_out, people))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_planned_stays_and_filling_twice_adds_nothing() {
        assert_eq!(MONDAY.weekday(), jiff::civil::Weekday::Monday);
        let shift = |user: Option<i64>, day: &str, start: &str| Shift {
            user_id: user,
            date: day.into(),
            start_time: start.into(),
            end_time: "23:00".into(),
            ..Default::default()
        };
        let source = vec![
            // Two shifts on a day, both of them.
            shift(Some(3), "2026-11-09", "08:00"),
            shift(Some(3), "2026-11-09", "18:00"),
            shift(Some(5), "2026-11-09", "08:00"),
            shift(None, "2026-11-10", "08:00"),
            shift(None, "2026-11-10", "08:00"),
            shift(Some(4), "2026-11-11", "08:00"),
        ];
        let there = [shift(Some(5), "2026-11-09", "12:00"), shift(None, "2026-11-10", "08:00")];
        let away = |s: &Shift| (s.user_id == Some(4)).then_some("away");
        let first = filling(source.clone(), &there, away);
        assert_eq!(first.add, [source[0].clone(), source[1].clone(), source[3].clone()]);
        assert_eq!(first.left_out, [(source[5].clone(), "away")]);
        let there: Vec<Shift> = there.into_iter().chain(first.add).collect();
        let again = filling(source.clone(), &there, away);
        assert!(again.add.is_empty() && again.left_out.len() == 1);
        // Once the planner has decided, it isn't named any more.
        let there: Vec<Shift> = there.into_iter().chain([shift(Some(4), "2026-11-11", "10:00")]).collect();
        assert_eq!(filling(source, &there, away), Filling::default());
    }
}
