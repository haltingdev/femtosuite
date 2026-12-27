//! Dates, times and repeats in words.

use jiff::civil::{Date, DateTime};
use tiny_calendar_api::EventRepeat;
use tiny_core::i18n::Tr;

/// Without line breaks, for a mail's subject and its list of facts.
pub fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

fn args(pairs: &[(&str, String)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
}

/// `mo` to `su`, as the keys and form fields have them.
pub const WEEKDAYS: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

fn weekday_code(d: Date) -> &'static str {
    WEEKDAYS[d.weekday().to_monday_zero_offset() as usize]
}

pub fn weekday(tr: &Tr, d: Date) -> String {
    tr.t(&format!("weekday-{}", weekday_code(d)))
}

pub fn weekday_short(tr: &Tr, d: Date) -> String {
    tr.t(&format!("weekday-short-{}", weekday_code(d)))
}

fn month(tr: &Tr, d: Date) -> String {
    tr.t(&format!("month-{}", d.month()))
}

/// Monday, 23 March 2026
pub fn day_long(tr: &Tr, d: Date) -> String {
    tr.t_code(
        "date-long",
        &args(&[("weekday", weekday(tr, d)), ("day", d.day().to_string()), ("month", month(tr, d)), ("year", d.year().to_string())]),
    )
}

/// March 2026
pub fn month_title(tr: &Tr, d: Date) -> String {
    format!("{} {}", month(tr, d), d.year())
}

/// 23–29 March 2026, with the second month or year where the days need it.
pub fn week_title(tr: &Tr, from: Date, to: Date) -> String {
    let one = |code: &str, d: Date| {
        tr.t_code(code, &args(&[("day", d.day().to_string()), ("month", month(tr, d)), ("year", d.year().to_string())]))
    };
    let first = match (from.year() == to.year(), from.month() == to.month()) {
        (true, true) => return format!("{}–{}", one("date-day", from), one("date-full", to)),
        (true, false) => one("date-day-month", from),
        _ => one("date-full", from),
    };
    format!("{first} – {}", one("date-full", to))
}

fn clock(t: DateTime) -> String {
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// `end` is exclusive, for whole days too.
pub fn when(tr: &Tr, all_day: bool, start: DateTime, end: DateTime) -> String {
    if all_day {
        let last = end.date().yesterday().unwrap_or(end.date()).max(start.date());
        return if last == start.date() {
            day_long(tr, last)
        } else {
            format!("{} – {}", day_long(tr, start.date()), day_long(tr, last))
        };
    }
    let first = format!("{}, {}", day_long(tr, start.date()), clock(start));
    if start == end {
        first
    } else if start.date() == end.date() {
        format!("{first}–{}", clock(end))
    } else {
        format!("{first} – {}, {}", day_long(tr, end.date()), clock(end))
    }
}

/// 09:00–10:00
pub fn hours(start: DateTime, end: DateTime) -> String {
    if start == end {
        clock(start)
    } else {
        format!("{}–{}", clock(start), clock(end))
    }
}

/// Every 2 weeks on Monday and Friday, until 31 December 2026
pub fn repeat(tr: &Tr, r: &EventRepeat) -> String {
    let every = r.interval.unwrap_or(1);
    let mut text = match r.frequency.as_str() {
        f @ ("daily" | "weekly" | "monthly" | "yearly") if every == 1 => tr.t(&format!("repeats-{f}")),
        f @ ("daily" | "weekly" | "monthly" | "yearly") => tr.t_code(&format!("repeats-{f}-every"), &args(&[("n", every.to_string())])),
        _ => return tr.t("repeats-custom"),
    };
    let days: Vec<String> = r
        .days
        .iter()
        .filter_map(|d| {
            let lower = d.to_ascii_lowercase();
            let code = WEEKDAYS.iter().find(|w| lower.ends_with(*w))?;
            let name = tr.t(&format!("weekday-{code}"));
            match lower.trim_end_matches(code) {
                "" => Some(name),
                "-1" => Some(tr.t_var("nth-last", "day", name)),
                n @ ("1" | "2" | "3" | "4" | "5") => Some(tr.t_var(&format!("nth-{n}"), "day", name)),
                n => Some(format!("{n} {name}")),
            }
        })
        .collect();
    if !days.is_empty() {
        text = tr.t_code("repeats-on", &args(&[("repeat", text), ("days", days.join(", "))]));
    }
    if let Some(d) = r.until.as_deref().and_then(|d| d.parse::<Date>().ok()) {
        text = tr.t_code("repeats-until", &args(&[("repeat", text), ("date", day_long(tr, d))]));
    } else if let Some(n) = r.count {
        let mut args = tiny_core::i18n::FluentArgs::new();
        args.set("repeat", text);
        args.set("n", n);
        text = tr.t_args("repeats-times", Some(&args));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::tr_for;
    use tiny_core::i18n::Locale;

    #[test]
    fn weeks_and_days_in_both_languages() {
        let d = |s: &str| s.parse::<Date>().unwrap();
        let (en, de) = (tr_for(Locale::En), tr_for(Locale::De));
        assert_eq!(week_title(&en, d("2026-03-23"), d("2026-03-29")), "23–29 March 2026");
        assert_eq!(week_title(&de, d("2026-03-23"), d("2026-03-29")), "23.–29. März 2026");
        assert_eq!(week_title(&en, d("2026-03-30"), d("2026-04-05")), "30 March – 5 April 2026");
        assert_eq!(week_title(&de, d("2026-12-28"), d("2027-01-03")), "28. Dezember 2026 – 3. Januar 2027");
        assert_eq!(day_long(&de, d("2026-03-23")), "Montag, 23. März 2026");
        let t = |s: &str| s.parse::<DateTime>().unwrap();
        assert_eq!(when(&en, true, t("2026-03-23T00:00"), t("2026-03-24T00:00")), "Monday, 23 March 2026");
        assert_eq!(when(&en, false, t("2026-03-23T09:00"), t("2026-03-23T10:30")), "Monday, 23 March 2026, 09:00–10:30");
    }

    #[test]
    fn repeats_in_words() {
        let en = tr_for(Locale::En);
        let r = EventRepeat { frequency: "weekly".into(), interval: Some(2), days: vec!["MO".into(), "FR".into()], ..Default::default() };
        assert_eq!(repeat(&en, &r), "Every 2 weeks on Monday, Friday");
        let r = EventRepeat { frequency: "monthly".into(), days: vec!["-1FR".into()], count: Some(3), ..Default::default() };
        assert_eq!(repeat(&en, &r), "Every month on the last Friday, 3 times");
    }
}
