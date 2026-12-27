//! A monthly statement as CSV for the payroll accountant (plan
//! time-tracking.md step 2). German files use `;` and decimal commas,
//! the way spreadsheets there open them.

use tiny_core::csv::{defuse, quote};
use tiny_core::i18n::Tr;
use tiny_time_api::{format_amount, format_balance, format_minutes, Statement};

/// Hours as a decimal number (`7,50` / `7.50`), for spreadsheets.
fn hours(minutes: i64, german: bool) -> String {
    let s = format!("{:.2}", minutes as f64 / 60.0);
    if german {
        s.replace('.', ",")
    } else {
        s
    }
}

/// One cell of an export. Spreadsheets run a cell that starts with `=`,
/// `+`, `-` or `@` as a formula, so what a person typed (a name, a
/// project or task title) must not reach them as written, while the
/// numbers written here (`-1:30`, `-12,50 EUR`) must.
enum Cell {
    /// Anything that is or may contain a person's words. The default:
    /// `String::into()` makes one.
    Text(String),
    /// A number this module formatted itself.
    Number(String),
}

impl From<String> for Cell {
    fn from(value: String) -> Self {
        Cell::Text(value)
    }
}

fn num(value: String) -> Cell {
    Cell::Number(value)
}

fn field(cell: &Cell, sep: char) -> String {
    match cell {
        Cell::Text(value) => quote(&defuse(value), sep),
        Cell::Number(value) => quote(value, sep),
    }
}

pub fn csv(s: &Statement, tr: &Tr, german: bool) -> String {
    let sep = if german { ';' } else { ',' };
    let mut out = String::new();
    let mut row = |cells: &[Cell]| {
        out.push_str(&cells.iter().map(|c| field(c, sep)).collect::<Vec<_>>().join(&sep.to_string()));
        out.push_str("\r\n");
    };
    let label = |key: &str| Cell::Text(tr.t(key));
    let money = |c: i64| num(format!("{} {}", format_amount(c, german), s.currency));
    let hours = |m: i64| num(hours(m, german));
    row(&[label("csv-person"), s.user_name.clone().into()]);
    row(&[label("csv-month"), s.month.clone().into()]);
    row(&[label("csv-status"), label(if s.closed { "month-closed" } else { "month-open" })]);
    if let Some(kind) = &s.kind {
        row(&[label("csv-pay-model"), tr.t_enum("pay-kind", kind).into()]);
    }
    row(&[label("csv-worked-hours"), hours(s.worked_minutes)]);
    row(&[label("csv-billable-hours"), hours(s.billable_minutes)]);
    if s.pending_minutes > 0 {
        row(&[label("csv-pending-hours"), hours(s.pending_minutes)]);
    }
    if let Some(p) = s.pay_cents {
        row(&[label("csv-pay"), money(p)]);
    }
    if s.kind.as_deref() == Some("fixed") {
        if let Some(sal) = s.salary_cents {
            row(&[label("csv-salary"), money(sal)]);
        }
        row(&[label("csv-target-hours"), hours(s.target_minutes)]);
        row(&[label("csv-difference"), num(format_balance(s.difference_minutes))]);
        if s.counted_minutes != s.difference_minutes {
            row(&[label("csv-counted"), num(format_balance(s.counted_minutes))]);
        }
        row(&[label("csv-paid-out"), num(format_minutes(s.paid_out_minutes))]);
        row(&[label("csv-opening-balance"), num(format_balance(s.opening_balance_minutes))]);
        row(&[label("csv-closing-balance"), num(format_balance(s.closing_balance_minutes))]);
    }
    let days = |d: f64| num(if german { format!("{d}").replace('.', ",") } else { format!("{d}") });
    row(&[label("csv-vacation-days"), days(s.vacation_days)]);
    row(&[label("csv-sick-days"), days(s.sick_days)]);
    row(&[label("csv-overtime-off-days"), days(s.overtime_off_days)]);
    if let Some(c) = s.cost_per_hour_cents {
        row(&[label("csv-cost-per-hour"), money(c)]);
    }
    row(&[]);
    row(&[label("field-work"), label("csv-hours")]);
    for l in &s.by_project {
        row(&[l.label.clone().into(), hours(l.minutes)]);
    }
    row(&[]);
    row(&[label("field-date"), label("csv-target-hours"), label("csv-worked-hours"), label("csv-note")]);
    for d in &s.days {
        let note = match (&d.holiday, &d.absence) {
            (Some(h), _) => tr.t(&format!("holiday-{h}")),
            (None, Some(a)) if d.half_day => format!("{} ({})", tr.t_enum("absence", a), tr.t("half-day")),
            (None, Some(a)) => tr.t_enum("absence", a),
            _ => String::new(),
        };
        row(&[d.date.clone().into(), hours(d.target_minutes), hours(d.worked_minutes), note.into()]);
    }
    out
}

/// A month's working-time sheet as CSV: one row per day worked, the
/// record German employers keep for two years.
pub fn worktime_csv(ws: &tiny_time_api::WorkSheet, tr: &Tr, german: bool) -> String {
    let sep = if german { ';' } else { ',' };
    let mut out = String::new();
    let mut row = |cells: &[Cell]| {
        out.push_str(&cells.iter().map(|c| field(c, sep)).collect::<Vec<_>>().join(&sep.to_string()));
        out.push_str("\r\n");
    };
    let label = |key: &str| Cell::Text(tr.t(key));
    row(&[label("csv-person"), ws.user_name.clone().into()]);
    row(&[label("csv-month"), ws.month.clone().into()]);
    row(&[label("csv-worked-hours"), num(hours(ws.worked_minutes, german))]);
    row(&[]);
    row(&[
        label("field-date"),
        label("wt-start"),
        label("wt-end"),
        label("wt-breaks"),
        label("csv-hours"),
        label("wt-rest"),
        label("wt-warnings"),
    ]);
    for d in ws.days.iter().filter(|d| d.worked_minutes > 0) {
        row(&[
            d.date.clone().into(),
            d.start.clone().unwrap_or_default().into(),
            d.end.clone().unwrap_or_default().into(),
            num(format_minutes(d.break_minutes)),
            num(hours(d.worked_minutes, german)),
            num(d.rest_minutes.map(format_minutes).unwrap_or_default()),
            d.warnings.iter().map(|w| tr.t(w)).collect::<Vec<_>>().join(" · ").into(),
        ]);
    }
    out
}

/// A week of the roster as CSV: one row per shift.
pub fn roster_csv(r: &tiny_time_api::Roster, tr: &Tr, german: bool) -> String {
    let sep = if german { ';' } else { ',' };
    let mut out = String::new();
    let mut row = |cells: &[Cell]| {
        out.push_str(&cells.iter().map(|c| field(c, sep)).collect::<Vec<_>>().join(&sep.to_string()));
        out.push_str("\r\n");
    };
    let label = |key: &str| Cell::Text(tr.t(key));
    row(&[
        label("field-date"),
        label("csv-weekday"),
        label("field-person"),
        label("wt-start"),
        label("wt-end"),
        label("csv-break-minutes"),
        label("csv-hours"),
        label("shift-position"),
        label("shift-note"),
    ]);
    for s in &r.shifts {
        let weekday = crate::clock::parse_date(&s.shift.date).map(|d| crate::roster::weekday(tr, d)).unwrap_or_default();
        row(&[
            s.shift.date.clone().into(),
            weekday.into(),
            s.user_name.clone().unwrap_or_else(|| tr.t("roster-open")).into(),
            s.shift.start_time.clone().into(),
            s.shift.end_time.clone().into(),
            num(s.shift.break_minutes.to_string()),
            num(hours(s.minutes, german)),
            s.position_name.clone().unwrap_or_default().into(),
            s.shift.note.clone().into(),
        ]);
    }
    out
}

/// A report as CSV: one row per group, with hours, billable hours and
/// the billable share.
pub fn report_csv(r: &tiny_time_api::Report, tr: &Tr, german: bool) -> String {
    let sep = if german { ';' } else { ',' };
    let mut out = String::new();
    let mut row = |cells: &[Cell]| {
        out.push_str(&cells.iter().map(|c| field(c, sep)).collect::<Vec<_>>().join(&sep.to_string()));
        out.push_str("\r\n");
    };
    let label = |key: &str| Cell::Text(tr.t(key));
    let hours = |m: i64| num(hours(m, german));
    let share = |part: i64, all: i64| num(if all > 0 { format!("{}", part * 100 / all) } else { String::new() });
    row(&[label("report-period"), format!("{} – {}", r.from, r.to).into()]);
    row(&[]);
    row(&[
        label(&format!("report-group-{}", r.group_by)),
        label("csv-hours"),
        label("csv-billable-hours"),
        label("report-billable-share"),
        label("report-budget-hours"),
        label("report-budget-used"),
    ]);
    for x in &r.rows {
        row(&[
            x.label.clone().into(),
            hours(x.minutes),
            hours(x.billable_minutes),
            share(x.billable_minutes, x.minutes),
            x.budget_minutes.map(hours).unwrap_or_else(|| num(String::new())),
            num(match (x.budget_used_minutes, x.budget_minutes) {
                (Some(u), Some(b)) if b > 0 => format!("{}", u * 100 / b),
                _ => String::new(),
            }),
        ]);
    }
    row(&[label("report-total"), hours(r.minutes), hours(r.billable_minutes), share(r.billable_minutes, r.minutes)]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_time_api::{Report, ReportRow};

    #[test]
    fn text_that_would_run_as_a_formula_is_defused() {
        for start in ["=", "+", "-", "@", "\t", "\r"] {
            let typed = format!("{start}HYPERLINK(\"http://evil.test\")");
            let cell = field(&Cell::Text(typed.clone()), ',');
            assert!(cell.starts_with("\"'") || cell.starts_with('\''), "{typed:?} became {cell:?}");
        }
        assert_eq!(field(&Cell::Text("=1+1".into()), ','), "'=1+1");
        // Defused first, quoted second: the `'` lies inside the quotes.
        assert_eq!(field(&Cell::Text("=SUM(A1,A2)".into()), ','), "\"'=SUM(A1,A2)\"");
        assert_eq!(field(&Cell::Text("@cmd|\"x\"".into()), ';'), "\"'@cmd|\"\"x\"\"\"");
    }

    #[test]
    fn other_text_and_numbers_stay_as_they_are() {
        assert_eq!(field(&Cell::Text("Website relaunch".into()), ','), "Website relaunch");
        assert_eq!(field(&Cell::Text("A = B".into()), ','), "A = B");
        assert_eq!(field(&Cell::Text("2026-12-14".into()), ','), "2026-12-14");
        assert_eq!(field(&Cell::Text(String::new()), ','), "");
        assert_eq!(field(&num(format_balance(-90)), ';'), "-1:30");
        assert_eq!(field(&num(format_balance(90)), ';'), "+1:30");
        assert_eq!(field(&num(hours(-90, false)), ';'), "-1.50");
        // A German amount in an English file still needs its quotes.
        assert_eq!(field(&num("-12,50 EUR".into()), ','), "\"-12,50 EUR\"");
    }

    #[test]
    fn report_defuses_labels_and_keeps_its_numbers() {
        let row = |label: &str| ReportRow {
            key: "project:1".into(),
            label: label.into(),
            minutes: 90,
            billable_minutes: 45,
            budget_minutes: Some(600),
            budget_used_minutes: Some(90),
        };
        let report = Report {
            from: "2026-12-01".into(),
            to: "2026-12-31".into(),
            group_by: "project".into(),
            rows: vec![row("=cmd|' /C calc'!A0"), row("-2+3"), row("Website")],
            minutes: 270,
            billable_minutes: 135,
        };
        let csv = report_csv(&report, &crate::i18n::tr_en(), false);
        let lines: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(lines[3], "'=cmd|' /C calc'!A0,1.50,0.75,50,10.00,15");
        assert_eq!(lines[4], "'-2+3,1.50,0.75,50,10.00,15");
        assert_eq!(lines[5], "Website,1.50,0.75,50,10.00,15");
    }
}
