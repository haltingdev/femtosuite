//! What a planner should look at before publishing (ADR 99): absences,
//! the working-time rules (`worktime.rs`) on planned shifts, and
//! contracted hours. They are hints; nothing here blocks.

use std::collections::{BTreeSet, HashMap};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::ToSpan;
use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_time_api::*;

use crate::worktime::{self, Work};
use crate::{clock, db, holidays, pay};

/// What is known about the people of a week.
pub struct Context {
    /// By person, oldest first.
    models: HashMap<i64, Vec<PayModel>>,
    /// Who is away on which day, and whether for half of it. Never why.
    away: HashMap<(i64, String), bool>,
}

impl Context {
    /// `pay_of` and `away_of`: only this person's, else everyone's.
    pub async fn load(pool: &SqlitePool, (from, to): (Date, Date), pay_of: Option<i64>, away_of: Option<i64>) -> AppResult<Context> {
        let models = match pay_of {
            Some(user) => db::pay_models(pool, user).await?,
            None => db::all_pay_models(pool).await?,
        };
        let mut by_person: HashMap<i64, Vec<PayModel>> = HashMap::new();
        for m in models {
            by_person.entry(m.user_id).or_default().push(m);
        }
        let away = db::away(pool, &from.to_string(), &to.to_string()).await?;
        let away = away.into_iter().filter(|a| away_of.is_none_or(|u| u == a.0)).map(|(user, date, half)| ((user, date), half));
        Ok(Context { models: by_person, away: away.collect() })
    }

    /// The holiday where someone works; for an open shift, a nationwide one.
    pub fn holiday(&self, user: Option<i64>, day: Date) -> Option<&'static str> {
        let models = user.and_then(|u| self.models.get(&u)).map(Vec::as_slice).unwrap_or_default();
        holidays::on(day, pay::model_on(models, &day.to_string()).map(|m| m.state.as_str()).unwrap_or(""))
    }

    /// Whether someone is away, and `true` if only for half of the day.
    pub fn away(&self, user: i64, date: &str) -> Option<bool> {
        self.away.get(&(user, date.to_string())).copied()
    }

    /// The hours to plan in a week. Every absence counts the same here, or
    /// the sum would tell why someone is away.
    pub fn contracted(&self, user: i64, monday: Date) -> Option<i64> {
        if !tiny_core::features::on("time.pay") {
            return None;
        }
        pay::target_of(self.models.get(&user)?, monday, |date| self.away(user, date))
    }
}

/// The end of the last shift as the rest rule wants it, in minutes from
/// the previous day's midnight: moved by as much as the clock changes
/// between it and the start on `day`.
fn end_for_rest(tz: &TimeZone, day: Date, end: i64, start: i64) -> Option<i64> {
    let at = |d: Date, m: i64| tz.to_timestamp(d.at(0, 0, 0, 0).checked_add(m.minutes()).ok()?).ok();
    let rest = at(day, start)?.duration_since(at(day.yesterday().ok()?, end)?).as_mins();
    Some(start + 24 * 60 - rest)
}

/// The warnings of a week's shifts, by date. `before` has the shifts of
/// the Sunday before it.
fn find(context: &Context, tz: &TimeZone, monday: Date, shifts: &[Shift], before: &[Shift]) -> Vec<RosterWarning> {
    let mut found = Vec::new();
    let mut check = |user: Option<i64>, day: Date, work: &Work, previous_end: Option<i64>| {
        let previous_end = previous_end.zip(work.spans.first()).and_then(|(end, first)| end_for_rest(tz, day, end, first.from));
        let codes = worktime::day(day, work, previous_end, context.holiday(user, day)).warnings;
        let away = user.and_then(|u| context.away(u, &day.to_string()));
        let away = away.map(|half| if half { "roster-away-half" } else { "roster-away" }.to_string());
        // Without a break there is also no stretch under six hours.
        let short = codes.iter().any(|c| c.starts_with("wt-break"));
        let codes = codes.into_iter().filter(|c| !(short && c == "wt-over-6h-straight"));
        let codes = codes.map(|c| if c == "wt-overlap" { "roster-overlap".to_string() } else { c });
        for code in away.into_iter().chain(codes) {
            let w = RosterWarning { user_id: user, date: day.to_string(), code };
            if !found.contains(&w) {
                found.push(w);
            }
        }
    };
    let people: BTreeSet<i64> = shifts.iter().filter_map(|s| s.user_id).collect();
    for day in clock::days(monday) {
        let on = |user: Option<i64>, date: Date| {
            let date = date.to_string();
            before.iter().chain(shifts).filter(move |s| s.user_id == user && s.date == date).collect::<Vec<&Shift>>()
        };
        // Open shifts are for different people.
        for s in on(None, day) {
            check(None, day, &Work::of_shifts(&[s]), None);
        }
        for user in &people {
            let today = on(Some(*user), day);
            if !today.is_empty() {
                let yesterday = day.yesterday().map(|d| on(Some(*user), d)).unwrap_or_default();
                check(Some(*user), day, &Work::of_shifts(&today), Work::of_shifts(&yesterday).last_end());
            }
        }
    }
    found
}

/// The warnings of a week of the draft.
pub async fn warnings(pool: &SqlitePool, context: &Context, monday: Date, shifts: &[Shift]) -> AppResult<Vec<RosterWarning>> {
    let sunday = monday.yesterday().map_err(|e| AppError::Internal(e.into()))?;
    let before = super::shifts_of(pool, false, (sunday, sunday)).await?;
    Ok(find(context, &tiny_core::fmt::tz(), monday, shifts, &before))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn shift(user: i64, day: &str, start: &str, end: &str, pause: i64) -> Shift {
        Shift {
            user_id: Some(user).filter(|u| *u > 0),
            date: day.into(),
            start_time: start.into(),
            end_time: end.into(),
            break_minutes: pause,
            ..Default::default()
        }
    }

    fn codes(context: &Context, monday: Date, shifts: &[Shift], before: &[Shift]) -> Vec<(i64, String, String)> {
        let tz = TimeZone::get("Europe/Berlin").unwrap();
        find(context, &tz, monday, shifts, before).into_iter().map(|w| (w.user_id.unwrap_or(0), w.date[5..].to_string(), w.code)).collect()
    }

    fn nothing() -> Context {
        Context { models: HashMap::new(), away: HashMap::new() }
    }

    fn w(user: i64, day: &str, code: &str) -> (i64, String, String) {
        (user, day.into(), code.into())
    }

    #[test]
    fn rest_is_measured_from_the_real_end() {
        let monday = date(2026, 11, 9);
        // A night shift ends on Tuesday at 6; the week before counts too.
        let shifts = [
            shift(3, "2026-11-09", "08:00", "12:00", 0),
            shift(3, "2026-11-10", "22:00", "06:00", 30),
            shift(3, "2026-11-11", "16:59", "20:00", 0),
            shift(5, "2026-11-12", "20:00", "23:00", 0),
            shift(3, "2026-11-13", "08:00", "12:00", 0),
        ];
        let before = [shift(3, "2026-11-08", "18:00", "22:00", 0)];
        assert_eq!(codes(&nothing(), monday, &shifts, &before), [w(3, "11-09", "wt-rest-11h"), w(3, "11-11", "wt-rest-11h")]);
        assert_eq!(codes(&nothing(), monday, &shifts, &[]), [w(3, "11-11", "wt-rest-11h")]);
    }

    #[test]
    fn the_night_the_clock_changes_is_shorter_or_longer() {
        // 21:00 to 08:00 looks like eleven hours. In March it is ten, in
        // October twelve.
        let night = |saturday: &str, sunday: &str, end: &str| [shift(3, saturday, "18:00", end, 0), shift(3, sunday, "08:00", "12:00", 0)];
        let march = codes(&nothing(), date(2026, 3, 23), &night("2026-03-28", "2026-03-29", "21:00"), &[]);
        assert_eq!(march, [w(3, "03-29", "wt-rest-11h"), w(3, "03-29", "wt-sunday")]);
        let october = codes(&nothing(), date(2026, 10, 19), &night("2026-10-24", "2026-10-25", "22:00"), &[]);
        assert_eq!(october, [w(3, "10-25", "wt-sunday")]);
    }

    #[test]
    fn open_shifts_are_checked_one_by_one() {
        let shifts = [
            shift(0, "2026-12-25", "08:00", "13:00", 0),
            shift(0, "2026-12-25", "08:00", "13:00", 0),
            shift(3, "2026-12-22", "08:00", "13:00", 0),
            shift(3, "2026-12-22", "12:00", "20:30", 0),
        ];
        let found = codes(&nothing(), date(2026, 12, 21), &shifts, &[]);
        assert_eq!(
            found,
            [w(3, "12-22", "roster-overlap"), w(3, "12-22", "wt-over-10h"), w(3, "12-22", "wt-break-45"), w(0, "12-25", "wt-holiday")]
        );
    }

    #[test]
    fn every_absence_takes_the_same_hours_off() {
        let model = PayModel {
            id: 1,
            user_id: 3,
            valid_from: "2026-01-01".into(),
            kind: "fixed".into(),
            weekly_minutes: Some(2400),
            working_days: "12345".into(),
            state: "BY".into(),
            currency: "EUR".into(),
            hourly_rate_cents: None,
            monthly_salary_cents: None,
            overtime_cap_minutes: None,
            created_at: String::new(),
        };
        let mut context = nothing();
        context.models.insert(3, vec![model]);
        // Epiphany is a holiday in Bavaria, but not everywhere.
        let monday = date(2027, 1, 4);
        assert_eq!((context.contracted(3, monday), context.contracted(5, monday)), (Some(4 * 480), None));
        assert_eq!((context.holiday(Some(3), date(2027, 1, 6)), context.holiday(None, date(2027, 1, 6))), (Some("epiphany"), None));
        context.away.insert((3, "2027-01-04".into()), false);
        context.away.insert((3, "2027-01-05".into()), true);
        assert_eq!(context.contracted(3, monday), Some(2 * 480 + 240));
        let shifts = [shift(3, "2027-01-04", "08:00", "12:00", 0), shift(3, "2027-01-05", "08:00", "12:00", 0)];
        assert_eq!(codes(&context, monday, &shifts, &[]), [w(3, "01-04", "roster-away"), w(3, "01-05", "roster-away-half")]);
    }
}
