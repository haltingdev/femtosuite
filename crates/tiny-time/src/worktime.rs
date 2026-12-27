//! Working time and the ArbZG checks (plan time-tracking.md step 3,
//! ADR 38). German employers must record start, end and length of the
//! working time (BAG, 13 Sep 2022); the ArbZG sets the limits checked
//! here. They are warnings, not blocks: the law has exceptions (§§ 7,
//! 10, collective agreements) the app can't see.
//!
//! - § 3: at most 10 hours a day.
//! - § 4: a 30-minute break above 6 hours, 45 minutes above 9, in
//!   blocks of at least 15 minutes; never more than 6 hours in a row.
//! - § 5: 11 hours of rest between two working days.
//! - § 9: no work on Sundays and public holidays.
//!
//! Who sees a sheet: the person, approvers (who see the hours anyway)
//! and `time.pay.read`. Other apps don't get it.

use jiff::civil::Date;
use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_time_api::*;

use crate::access::Me;
use crate::names::Names;
use crate::{db, holidays, pay};

/// § 4: shorter gaps don't count as a break.
pub const MIN_BREAK: i64 = 15;
const MAX_DAY: i64 = 10 * 60;
const MAX_STRAIGHT: i64 = 6 * 60;
const MIN_REST: i64 = 11 * 60;

fn minutes_of(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.split_once(':')?;
    Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
}

fn clock_of(minutes: i64) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// A stretch of work, in minutes from the day's midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub from: i64,
    /// Past midnight it goes on counting.
    pub to: i64,
    /// A break somewhere within it (a planned shift says only how long).
    pub pause: i64,
}

impl Span {
    /// An end before the start is on the next day.
    pub fn of(start: &str, end: &str, pause: i64) -> Option<Span> {
        let (from, to) = (minutes_of(start)?, minutes_of(end)?);
        Some(Span { from, to: if to < from { to + 24 * 60 } else { to }, pause })
    }

    pub fn overlaps(&self, other: &Span) -> bool {
        self.from < other.to && other.from < self.to
    }
}

/// What someone works on a day, recorded or planned.
#[derive(Debug, Clone, Default)]
pub struct Work {
    /// Sorted.
    pub spans: Vec<Span>,
    pub minutes: i64,
    /// Of these, without a time of day.
    pub untimed: i64,
}

impl Work {
    /// Start and end in the same minute (a timer stopped right away) last
    /// the entry's minutes.
    pub fn of_entries(entries: &[&Entry]) -> Work {
        let span = |e: &&Entry| {
            let s = Span::of(e.start_time.as_deref()?, e.end_time.as_deref()?, 0)?;
            Some(Span { to: if s.to == s.from { s.from + e.minutes } else { s.to }, ..s })
        };
        let mut spans: Vec<Span> = entries.iter().filter_map(span).collect();
        spans.sort();
        let untimed = entries.iter().filter(|e| e.start_time.is_none() || e.end_time.is_none()).map(|e| e.minutes).sum();
        Work { spans, minutes: entries.iter().map(|e| e.minutes).sum(), untimed }
    }

    pub fn of_shifts(shifts: &[&Shift]) -> Work {
        let mut spans: Vec<Span> = shifts.iter().filter_map(|s| Span::of(&s.start_time, &s.end_time, s.break_minutes)).collect();
        spans.sort();
        Work { spans, minutes: shifts.iter().map(|s| s.minutes()).sum(), untimed: 0 }
    }

    pub fn last_end(&self) -> Option<i64> {
        self.spans.iter().map(|s| s.to).max()
    }
}

/// One day, given what is worked, the previous day's last end (minutes
/// from that day's midnight) and its holiday.
pub fn day(date: Date, work: &Work, previous_end: Option<i64>, holiday: Option<&str>) -> WorkDay {
    let mut d = WorkDay { date: date.to_string(), holiday: holiday.map(str::to_string), ..Default::default() };
    let spans = &work.spans;
    d.worked_minutes = work.minutes;
    d.untimed_minutes = work.untimed;
    if d.worked_minutes == 0 {
        return d;
    }
    let mut w = Vec::new();
    if let (Some(first), Some(last)) = (spans.first(), work.last_end()) {
        d.start = Some(clock_of(first.from));
        d.end = Some(clock_of(last));
        // Walk the intervals: overlaps, breaks, the longest stretch.
        let counted = |pause: i64| if pause >= MIN_BREAK { pause } else { 0 };
        let mut run = Span { pause: counted(first.pause), ..*first };
        // Where a planned break lies isn't known, so it may split the run.
        let straight = |run: &Span| if run.pause > 0 { 0 } else { run.to - run.from };
        let mut longest = 0;
        let mut overlap = false;
        d.break_minutes = run.pause;
        for s in &spans[1..] {
            if s.from < run.to {
                overlap = true;
            }
            let gap = s.from - run.to;
            if gap >= MIN_BREAK {
                d.break_minutes += gap;
                longest = longest.max(straight(&run));
                run = Span { from: s.from, to: run.to, pause: 0 };
            }
            run.to = run.to.max(s.to);
            run.pause += counted(s.pause);
            d.break_minutes += counted(s.pause);
        }
        longest = longest.max(straight(&run));
        if overlap {
            w.push("wt-overlap");
        }
        if longest > MAX_STRAIGHT {
            w.push("wt-over-6h-straight");
        }
        if let Some(prev) = previous_end {
            let rest = first.from + 24 * 60 - prev;
            d.rest_minutes = Some(rest);
            if rest < MIN_REST {
                w.push("wt-rest-11h");
            }
        }
    }
    if d.worked_minutes > MAX_DAY {
        w.push("wt-over-10h");
    }
    let needed = if d.worked_minutes > 9 * 60 {
        45
    } else if d.worked_minutes > 6 * 60 {
        30
    } else {
        0
    };
    if needed > 0 {
        if d.untimed_minutes > 0 {
            w.push("wt-breaks-unknown");
        } else if d.break_minutes < needed {
            w.push(if needed == 45 { "wt-break-45" } else { "wt-break-30" });
        }
    }
    if date.weekday() == jiff::civil::Weekday::Sunday {
        w.push("wt-sunday");
    } else if holiday.is_some() {
        w.push("wt-holiday");
    }
    d.warnings = w.into_iter().map(str::to_string).collect();
    d
}

/// The sheet for a month, from entries starting the day before (for the
/// rest period) and the pay models (state for public holidays).
pub fn sheet(user: i64, user_name: String, month: &str, first: Date, last: Date, entries: &[Entry], models: &[PayModel]) -> WorkSheet {
    let mut ws = WorkSheet { user_id: user, user_name, month: month.to_string(), ..Default::default() };
    let last_end = |date: &str| {
        let todays: Vec<&Entry> = entries.iter().filter(|e| e.date == date).collect();
        Work::of_entries(&todays).last_end()
    };
    let mut previous_end = first.yesterday().ok().and_then(|d| last_end(&d.to_string()));
    let mut date = first;
    loop {
        let key = date.to_string();
        let todays: Vec<&Entry> = entries.iter().filter(|e| e.date == key).collect();
        let state = pay::model_on(models, &key).map(|m| m.state.as_str()).unwrap_or("");
        let d = day(date, &Work::of_entries(&todays), previous_end, holidays::on(date, state));
        // Rest is measured from the last working day only if it was yesterday.
        previous_end = last_end(&key);
        ws.worked_minutes += d.worked_minutes;
        ws.warning_days += i64::from(!d.warnings.is_empty());
        ws.days.push(d);
        if date >= last {
            break;
        }
        match date.tomorrow() {
            Ok(n) => date = n,
            Err(_) => break,
        }
    }
    ws
}

/// A person's working-time sheet, as `me` may see it.
pub async fn load(pool: &SqlitePool, me: &Me, names: &Names, user: i64, month: &str) -> AppResult<WorkSheet> {
    me.read_worktime(user)?;
    let (first, last) = pay::month_bounds(month)?;
    let from = first.yesterday().unwrap_or(first).to_string();
    let p = ListEntriesParams { from: Some(from), to: Some(last.to_string()), ..Default::default() };
    let entries = db::list_entries(pool, Some(user), &p).await?;
    let models = db::pay_models(pool, user).await.map_err(AppError::from)?;
    Ok(sheet(user, names.user(user), month, first, last, &entries, &models))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn e(day: &str, from: Option<&str>, to: Option<&str>, minutes: i64) -> Entry {
        Entry {
            date: day.into(),
            minutes,
            start_time: from.map(str::to_string),
            end_time: to.map(str::to_string),
            status: "open".into(),
            ..Default::default()
        }
    }

    fn day(date: Date, entries: &[&Entry], previous_end: Option<i64>, holiday: Option<&str>) -> WorkDay {
        super::day(date, &Work::of_entries(entries), previous_end, holiday)
    }

    #[test]
    fn a_planned_break_counts_without_its_time() {
        let shift = |start: &str, end: &str, pause| Shift {
            start_time: start.into(),
            end_time: end.into(),
            break_minutes: pause,
            ..Default::default()
        };
        let check = |shifts: &[&Shift]| super::day(date(2026, 12, 14), &Work::of_shifts(shifts), None, None);
        let d = check(&[&shift("08:00", "16:30", 30)]);
        assert_eq!((d.worked_minutes, d.break_minutes, codes(&d)), (480, 30, vec![]));
        assert_eq!(codes(&check(&[&shift("08:00", "16:30", 10)])), ["wt-over-6h-straight", "wt-break-30"]);
        assert_eq!(codes(&check(&[&shift("21:00", "07:00", 30)])), ["wt-break-45"]);
        assert_eq!(codes(&check(&[&shift("08:00", "14:00", 0)])), [""; 0]);
        // Two shifts: the time between them is a break too.
        let d = check(&[&shift("08:00", "13:00", 0), &shift("17:00", "21:30", 0)]);
        assert_eq!((d.worked_minutes, d.break_minutes, codes(&d)), (570, 240, vec![]));
        assert_eq!(codes(&check(&[&shift("08:00", "12:00", 0), &shift("11:00", "13:00", 0)])), ["wt-overlap"]);
    }

    fn codes(d: &WorkDay) -> Vec<&str> {
        d.warnings.iter().map(String::as_str).collect()
    }

    #[test]
    fn breaks_and_long_days() {
        let day1 = date(2026, 12, 14); // Monday
                                       // 8:00–12:00, 12:30–16:30: 8 h, a 30-minute break.
        let a = e("2026-12-14", Some("08:00"), Some("12:00"), 240);
        let b = e("2026-12-14", Some("12:30"), Some("16:30"), 240);
        let d = day(day1, &[&a, &b], None, None);
        assert_eq!((d.start.as_deref(), d.end.as_deref(), d.break_minutes, codes(&d)), (Some("08:00"), Some("16:30"), 30, vec![]));

        // A 10-minute gap isn't a break: 7 h straight.
        let b = e("2026-12-14", Some("12:10"), Some("15:10"), 180);
        let d = day(day1, &[&a, &b], None, None);
        assert_eq!((d.break_minutes, codes(&d)), (0, vec!["wt-over-6h-straight", "wt-break-30"]));

        // 10.5 h with a 30-minute break: too long, and 45 minutes needed.
        let b = e("2026-12-14", Some("12:30"), Some("19:00"), 390);
        let d = day(day1, &[&a, &b], None, None);
        assert_eq!(codes(&d), vec!["wt-over-6h-straight", "wt-over-10h", "wt-break-45"]);

        // Untimed hours: breaks can't be checked.
        let c = e("2026-12-14", None, None, 420);
        assert_eq!(codes(&day(day1, &[&c], None, None)), vec!["wt-breaks-unknown"]);
        // Six hours or less need no break.
        let c = e("2026-12-14", None, None, 360);
        assert!(day(day1, &[&c], None, None).warnings.is_empty());

        // A timer stopped within the minute isn't a 24-hour shift.
        let t = e("2026-12-14", Some("11:52"), Some("11:52"), 1);
        let d = day(day1, &[&t], None, None);
        assert_eq!((d.end.as_deref(), codes(&d)), (Some("11:53"), vec![]));

        // Overlapping entries.
        let x = e("2026-12-14", Some("09:00"), Some("11:00"), 120);
        let y = e("2026-12-14", Some("10:30"), Some("11:30"), 60);
        assert_eq!(codes(&day(day1, &[&x, &y], None, None)), vec!["wt-overlap"]);
    }

    #[test]
    fn rest_sundays_and_holidays_over_a_month() {
        let entries = vec![
            e("2026-11-30", Some("14:00"), Some("23:00"), 480),
            e("2026-12-01", Some("07:00"), Some("12:00"), 300), // 8 h rest
            e("2026-12-02", Some("08:00"), Some("12:00"), 240), // 20 h rest
            e("2026-12-06", None, None, 60),                    // Sunday
            e("2026-12-25", Some("22:00"), Some("02:00"), 240), // holiday, past midnight
            e("2026-12-26", Some("10:00"), Some("12:00"), 120), // 8 h rest, holiday
        ];
        let ws = sheet(3, "Mara".into(), "2026-12", date(2026, 12, 1), date(2026, 12, 31), &entries, &[]);
        assert_eq!(ws.days.len(), 31);
        assert_eq!(ws.worked_minutes, 300 + 240 + 60 + 240 + 120);
        let at = |n: usize| &ws.days[n - 1];
        assert_eq!((at(1).rest_minutes, codes(at(1))), (Some(480), vec!["wt-rest-11h"]));
        assert_eq!((at(2).rest_minutes, codes(at(2))), (Some(1200), vec![]));
        assert_eq!(codes(at(6)), vec!["wt-sunday"]);
        assert_eq!((at(25).end.as_deref(), codes(at(25))), (Some("26:00"), vec!["wt-holiday"]));
        assert_eq!((at(26).rest_minutes, codes(at(26))), (Some(480), vec!["wt-rest-11h", "wt-holiday"]));
        assert_eq!(at(26).holiday.as_deref(), Some("boxing_day"));
        assert_eq!(ws.warning_days, 4);
        // Days without work carry nothing.
        assert_eq!(at(3), &WorkDay { date: "2026-12-03".into(), ..Default::default() });
    }
}
