//! German public holidays by state (plan time-tracking.md, question 6):
//! the nationwide ones and each state's own, from Easter where they
//! move. Holidays that only some towns keep (Mariä Himmelfahrt in
//! Bavaria, Augsburg's Friedensfest, Fronleichnam in parts of Saxony and
//! Thuringia) are left out.

use jiff::civil::{date, Date};

/// Holiday ids (locale keys `holiday-<id>`) and the states keeping them
/// (empty: everywhere).
const FIXED: &[(i8, i8, &str, &[&str])] = &[
    (1, 1, "new_year", &[]),
    (1, 6, "epiphany", &["BW", "BY", "ST"]),
    (3, 8, "womens_day", &["BE", "MV"]),
    (5, 1, "labour_day", &[]),
    (8, 15, "assumption", &["SL"]),
    (9, 20, "childrens_day", &["TH"]),
    (10, 3, "unity_day", &[]),
    (10, 31, "reformation_day", &["BB", "HB", "HH", "MV", "NI", "SN", "ST", "SH", "TH"]),
    (11, 1, "all_saints", &["BW", "BY", "NW", "RP", "SL"]),
    (12, 25, "christmas_day", &[]),
    (12, 26, "boxing_day", &[]),
];

/// Days after Easter Sunday.
const MOVABLE: &[(i64, &str, &[&str])] = &[
    (-2, "good_friday", &[]),
    (0, "easter_sunday", &["BB"]),
    (1, "easter_monday", &[]),
    (39, "ascension", &[]),
    (49, "whit_sunday", &["BB"]),
    (50, "whit_monday", &[]),
    (60, "corpus_christi", &["BW", "BY", "HE", "NW", "RP", "SL"]),
];

/// Easter Sunday (Gregorian; anonymous algorithm).
pub fn easter(year: i16) -> Date {
    let y = year as i32;
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    date(year, month as i8, day as i8)
}

/// The public holidays of a year in a state (`""`: nationwide only),
/// sorted by date.
pub fn of_year(year: i16, state: &str) -> Vec<(Date, &'static str)> {
    let applies = |states: &[&str]| states.is_empty() || states.contains(&state);
    let mut days: Vec<(Date, &'static str)> =
        FIXED.iter().filter(|(_, _, _, s)| applies(s)).map(|(m, d, id, _)| (date(year, *m, *d), *id)).collect();
    let sunday = easter(year);
    for (offset, id, states) in MOVABLE {
        if applies(states) {
            if let Ok(d) = sunday.checked_add(jiff::Span::new().days(*offset)) {
                days.push((d, id));
            }
        }
    }
    // Buß- und Bettag (Saxony): the Wednesday before 23 November.
    if state == "SN" {
        let mut d = date(year, 11, 22);
        while d.weekday() != jiff::civil::Weekday::Wednesday {
            d = d.yesterday().expect("in range");
        }
        days.push((d, "repentance_day"));
    }
    days.sort();
    days
}

/// The holiday on a day, if any.
pub fn on(day: Date, state: &str) -> Option<&'static str> {
    of_year(day.year(), state).into_iter().find(|(d, _)| *d == day).map(|(_, id)| id)
}

/// Every holiday id, for the locale guard.
pub fn ids() -> Vec<&'static str> {
    let mut ids: Vec<&str> = FIXED.iter().map(|f| f.2).chain(MOVABLE.iter().map(|m| m.1)).collect();
    ids.push("repentance_day");
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easter_and_states() {
        assert_eq!(easter(2026), date(2026, 4, 5));
        assert_eq!(easter(2027), date(2027, 3, 28));
        assert_eq!(easter(2024), date(2024, 3, 31));
        let nationwide = of_year(2026, "");
        assert_eq!(nationwide.len(), 9);
        assert_eq!(on(date(2026, 4, 3), ""), Some("good_friday"));
        assert_eq!(on(date(2026, 5, 14), ""), Some("ascension"));
        assert_eq!(on(date(2026, 6, 4), "BY"), Some("corpus_christi"));
        assert_eq!(on(date(2026, 6, 4), "HH"), None);
        assert_eq!(on(date(2026, 11, 18), "SN"), Some("repentance_day"));
        assert_eq!(on(date(2027, 11, 17), "SN"), Some("repentance_day"));
        assert_eq!(on(date(2026, 10, 31), "NI"), Some("reformation_day"));
        assert_eq!(of_year(2026, "BY").len(), 12);
    }

    #[test]
    fn every_holiday_has_a_name() {
        for locale in ["en", "de"] {
            let tr = if locale == "en" {
                crate::i18n::tr_en()
            } else {
                tiny_ui::translator(
                    tiny_core::i18n::Locale::De,
                    "time",
                    &[("en", crate::i18n::TIME_FTL_EN), ("de", crate::i18n::TIME_FTL_DE)],
                )
            };
            for id in ids() {
                let key = format!("holiday-{id}");
                assert_ne!(tr.t(&key), key, "{locale}: {key}");
            }
        }
    }
}
