//! Pay data (plan time-tracking.md step 2, ADR 38): pay models,
//! absences, overtime paid out, monthly statements and closing months.
//! Reading someone else's pay data needs `time.pay.read` and is audited;
//! changing it is for admins (see `access.rs`).

use std::collections::BTreeMap;

use jiff::civil::Date;
use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_time_api::*;

use crate::access::Me;
use crate::names::Names;
use crate::{clock, db, holidays};

fn invalid(e: ValidationError) -> AppError {
    crate::i18n::validation_err(e)
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("not found".into()),
        other => other.into(),
    }
}

fn closed_conflict() -> AppError {
    AppError::Conflict("the month is closed; an admin has to open it again first".into())
}

/// Entries with these statuses count towards worked hours.
pub const COUNTED: [&str; 2] = ["approved", "billed"];

/// The model valid on a day: the latest `valid_from` on or before it.
pub fn model_on<'a>(models: &'a [PayModel], day: &str) -> Option<&'a PayModel> {
    models.iter().filter(|m| m.valid_from.as_str() <= day).max_by(|a, b| a.valid_from.cmp(&b.valid_from))
}

/// First and last day of `YYYY-MM`.
pub fn month_bounds(month: &str) -> AppResult<(Date, Date)> {
    check_month(month).map_err(invalid)?;
    let first: Date = format!("{month}-01").parse().map_err(|_| invalid(ValidationError::new("month-invalid")))?;
    Ok((first, first.last_of_month()))
}

/// The month before or after.
pub fn shift_month(month: &str, delta: i32) -> String {
    let (first, _) = month_bounds(month).unwrap_or_else(|_| (jiff::civil::date(2000, 1, 1), jiff::civil::date(2000, 1, 31)));
    first.checked_add(jiff::Span::new().months(delta)).map(|d| d.strftime("%Y-%m").to_string()).unwrap_or_default()
}

// ---- Statements ----

/// What `statement` needs besides the database.
pub struct Context<'a> {
    pub names: &'a Names,
    /// Today in the reader's time zone (open months count up to it).
    pub today: Date,
    /// Label of hours without a project.
    pub no_project: String,
}

/// A person's month: stored if closed, otherwise worked out now. The
/// cost per hour is left out unless the reader has `time.pay.read`.
pub async fn statement(pool: &SqlitePool, me: &Me, ctx: &Context<'_>, user: i64, month: &str) -> AppResult<Statement> {
    me.read_pay(user)?;
    let mut s = load_or_compute(pool, ctx, user, month).await?;
    if !me.pay_read {
        s.cost_per_hour_cents = None;
    }
    Ok(s)
}

async fn load_or_compute(pool: &SqlitePool, ctx: &Context<'_>, user: i64, month: &str) -> AppResult<Statement> {
    month_bounds(month)?;
    if let Some((json, by, at)) = db::closed_month(pool, user, month).await? {
        let mut s: Statement = serde_json::from_str(&json).map_err(|e| AppError::Internal(anyhow::anyhow!("stored statement: {e}")))?;
        s.closed = true;
        s.closed_by = Some(by);
        s.closed_at = Some(at);
        return Ok(s);
    }
    compute(pool, ctx, user, month).await
}

/// Works a month out from entries, pay models, absences and bookings.
pub async fn compute(pool: &SqlitePool, ctx: &Context<'_>, user: i64, month: &str) -> AppResult<Statement> {
    let (first, last) = month_bounds(month)?;
    let (from, to) = (first.to_string(), last.to_string());
    let models = db::pay_models(pool, user).await?;
    let p = ListEntriesParams { from: Some(from.clone()), to: Some(to.clone()), ..Default::default() };
    let entries = db::list_entries(pool, Some(user), &p).await?;
    let absences = db::absences(pool, user, &from, &to).await?;
    let opening = match db::closed_before(pool, user, month).await? {
        Some(json) => serde_json::from_str::<Statement>(&json).map(|s| s.closing_balance_minutes).unwrap_or(0),
        None => 0,
    };
    let paid_out = db::paid_out(pool, user, month).await?;
    Ok(calculate(Inputs { user, month, first, last, models: &models, entries: &entries, absences: &absences, opening, paid_out }, ctx))
}

pub struct Inputs<'a> {
    pub user: i64,
    pub month: &'a str,
    pub first: Date,
    pub last: Date,
    pub models: &'a [PayModel],
    pub entries: &'a [Entry],
    pub absences: &'a [Absence],
    pub opening: i64,
    pub paid_out: i64,
}

/// The statement arithmetic (pure, for tests). Target hours of an open
/// month count up to today, so the balance means something mid-month.
pub fn calculate(i: Inputs<'_>, ctx: &Context<'_>) -> Statement {
    let through = if ctx.today < i.last { ctx.today } else { i.last };
    let end_model = model_on(i.models, &i.last.to_string());
    let mut days = Vec::new();
    let (mut target, mut worked, mut billable, mut pending) = (0i64, 0i64, 0i64, 0i64);
    let (mut fixed_worked, mut rate_minutes, mut holidays_n) = (0i64, 0i64, 0i64);
    let mut fixed = false;
    let (mut vacation, mut sick, mut off, mut other) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut by_project: BTreeMap<String, StatementLine> = BTreeMap::new();
    let mut day = i.first;
    loop {
        let date = day.to_string();
        let model = model_on(i.models, &date);
        let holiday = holidays::on(day, model.map(|m| m.state.as_str()).unwrap_or(""));
        let absence = i.absences.iter().find(|a| a.date == date);
        let weekday = day.weekday().to_monday_one_offset();
        fixed |= model.is_some_and(|m| m.kind == "fixed");
        let mut day_target = match model {
            Some(m) if m.kind == "fixed" && m.works_on(weekday) && holiday.is_none() && day <= through => m.daily_minutes(),
            _ => 0,
        };
        if let Some(a) = absence {
            let share = if a.half_day { 0.5 } else { 1.0 };
            match a.kind.as_str() {
                "vacation" => vacation += share,
                "sick" => sick += share,
                "overtime_off" => off += share,
                _ => other += share,
            }
            // Vacation, sick and other days lower the target; overtime off
            // keeps it, so the day comes out of the balance.
            if a.kind != "overtime_off" {
                day_target -= if a.half_day { day_target / 2 } else { day_target };
            }
        }
        if holiday.is_some() && model.is_some_and(|m| m.works_on(weekday)) {
            holidays_n += 1;
        }
        let mut day_worked = 0;
        for e in i.entries.iter().filter(|e| e.date == date) {
            if !COUNTED.contains(&e.status.as_str()) {
                pending += e.minutes;
                continue;
            }
            day_worked += e.minutes;
            if e.billable {
                billable += e.minutes;
            }
            let key = e.project_id.map(|p| format!("project:{p}")).unwrap_or_else(|| "none".into());
            let label = ctx.names.project(e.project_id).unwrap_or_else(|| ctx.no_project.clone());
            by_project.entry(key.clone()).or_insert(StatementLine { key, label, minutes: 0 }).minutes += e.minutes;
            match model {
                Some(m) if m.kind == "hourly" => rate_minutes += e.minutes * m.hourly_rate_cents.unwrap_or(0),
                Some(_) => fixed_worked += e.minutes,
                None => {}
            }
        }
        worked += day_worked;
        target += day_target;
        days.push(StatementDay {
            date,
            target_minutes: day_target,
            worked_minutes: day_worked,
            holiday: holiday.map(str::to_string),
            absence: absence.map(|a| a.kind.clone()),
            half_day: absence.is_some_and(|a| a.half_day),
        });
        if day >= i.last {
            break;
        }
        day = day.tomorrow().expect("in range");
    }
    let difference = if fixed { fixed_worked - target } else { 0 };
    let cap = end_model.and_then(|m| m.overtime_cap_minutes);
    let counted = match cap {
        Some(c) if difference > c => c,
        _ => difference,
    };
    let closing = if fixed { i.opening + counted - i.paid_out } else { i.opening };
    let mut lines: Vec<StatementLine> = by_project.into_values().collect();
    lines.sort_by(|a, b| b.minutes.cmp(&a.minutes).then(a.label.cmp(&b.label)));
    let salary = end_model.filter(|m| m.kind == "fixed").and_then(|m| m.monthly_salary_cents);
    let cost_per_hour = match end_model {
        Some(m) if m.kind == "hourly" => m.hourly_rate_cents,
        Some(_) if target > 0 => salary.map(|s| (s * 60 + target / 2) / target),
        _ => None,
    };
    Statement {
        user_id: i.user,
        user_name: ctx.names.user(i.user),
        month: i.month.to_string(),
        closed: false,
        closed_at: None,
        closed_by: None,
        kind: end_model.map(|m| m.kind.clone()),
        currency: end_model.map(|m| m.currency.clone()).unwrap_or_else(|| "EUR".into()),
        worked_minutes: worked,
        billable_minutes: billable,
        pending_minutes: pending,
        by_project: lines,
        days,
        pay_cents: (rate_minutes > 0 || end_model.is_some_and(|m| m.kind == "hourly")).then_some((rate_minutes + 30) / 60),
        salary_cents: salary,
        target_minutes: target,
        difference_minutes: difference,
        counted_minutes: counted,
        cap_minutes: cap,
        paid_out_minutes: i.paid_out,
        opening_balance_minutes: i.opening,
        closing_balance_minutes: closing,
        vacation_days: vacation,
        sick_days: sick,
        overtime_off_days: off,
        other_days: other,
        holidays: holidays_n,
        cost_per_hour_cents: cost_per_hour,
    }
}

// ---- Closing months ----

/// Closes a month: its entries, absences and bookings lock, and the
/// statement is kept as it is now. Months close in order, after they end.
pub async fn close(pool: &SqlitePool, me: &Me, ctx: &Context<'_>, user: i64, month: &str, force: bool) -> AppResult<Statement> {
    me.require_admin()?;
    let (_, last) = month_bounds(month)?;
    if last >= ctx.today {
        return Err(invalid(ValidationError::new("month-not-over")));
    }
    if db::closed_month(pool, user, month).await?.is_some() {
        return Err(AppError::Conflict("the month is already closed".into()));
    }
    if db::closed_months(pool, user).await?.first().is_some_and(|latest| latest.as_str() > month) {
        return Err(invalid(ValidationError::new("month-later-closed")));
    }
    if let Some(first) = earlier_open(pool, user, month).await? {
        return Err(invalid(ValidationError::new("month-earlier-open").arg("month", first)));
    }
    let mut s = compute(pool, ctx, user, month).await?;
    if s.pending_minutes > 0 && !force {
        return Err(invalid(ValidationError::new("month-pending").arg("hours", format_minutes(s.pending_minutes))));
    }
    s.closed = false;
    let json = serde_json::to_string(&s).map_err(|e| AppError::Internal(e.into()))?;
    db::close_month(pool, user, month, &json, &me.label).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.month_closed", user, month, by = %me.label);
    load_or_compute(pool, ctx, user, month).await
}

/// The month that has to close before `month`: the balance carries from
/// the latest closed month, so one left out in between would be lost.
/// Before the first closed month there is nothing to carry.
pub async fn earlier_open(pool: &SqlitePool, user: i64, month: &str) -> AppResult<Option<String>> {
    let latest = db::closed_months(pool, user).await?.into_iter().next();
    Ok(latest.map(|l| shift_month(&l, 1)).filter(|next| next.as_str() < month))
}

/// Opens the latest closed month again.
pub async fn reopen(pool: &SqlitePool, me: &Me, user: i64, month: &str) -> AppResult<()> {
    me.require_admin()?;
    match db::closed_months(pool, user).await?.first() {
        Some(latest) if latest == month => {}
        Some(_) => return Err(invalid(ValidationError::new("month-not-latest"))),
        None => return Err(AppError::NotFound("the month isn't closed".into())),
    }
    db::reopen_month(pool, user, month).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.month_reopened", user, month, by = %me.label);
    Ok(())
}

/// Refuses changes to a day of a closed month.
pub async fn check_open(pool: &SqlitePool, user: i64, date: &str) -> AppResult<()> {
    if db::is_closed(pool, user, date).await? {
        Err(closed_conflict())
    } else {
        Ok(())
    }
}

// ---- Pay models ----

pub async fn pay_models(pool: &SqlitePool, me: &Me, user: i64) -> AppResult<Vec<PayModel>> {
    me.read_pay(user)?;
    Ok(db::pay_models(pool, user).await?)
}

/// Adds a model (or replaces the one starting the same day). Models
/// starting in or before a closed month would contradict its statement.
pub async fn add_pay_model(pool: &SqlitePool, me: &Me, input: &PayModelInput) -> AppResult<PayModel> {
    me.require_admin()?;
    input.validate().map_err(invalid)?;
    check_open(pool, input.user_id, &input.valid_from).await?;
    if db::closed_months(pool, input.user_id).await?.first().is_some_and(|latest| latest.as_str() >= &input.valid_from[..7]) {
        return Err(closed_conflict());
    }
    let m = db::insert_pay_model(pool, input).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.pay_model_changed", user = input.user_id, valid_from = %input.valid_from, by = %me.label);
    Ok(m)
}

pub async fn delete_pay_model(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    me.require_admin()?;
    let m = db::get_pay_model(pool, id).await.map_err(not_found)?;
    if db::closed_months(pool, m.user_id).await?.first().is_some_and(|latest| latest.as_str() >= &m.valid_from[..7]) {
        return Err(closed_conflict());
    }
    db::delete_pay_model(pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.pay_model_deleted", user = m.user_id, valid_from = %m.valid_from, by = %me.label);
    Ok(())
}

// ---- Absences ----

pub async fn absences(pool: &SqlitePool, me: &Me, user: i64, from: &str, to: &str) -> AppResult<Vec<Absence>> {
    me.read_pay(user)?;
    check_date(from).and(check_date(to)).map_err(invalid)?;
    Ok(db::absences(pool, user, from, to).await?)
}

/// Records absences, one per working day of the period (a single day
/// is recorded whatever day it is).
pub async fn add_absences(pool: &SqlitePool, me: &Me, input: &AbsenceInput) -> AppResult<Vec<Absence>> {
    me.require_admin()?;
    input.validate().map_err(invalid)?;
    let from: Date = input.from.parse().map_err(|_| invalid(ValidationError::new("date-invalid")))?;
    let to: Date = input.to.as_deref().unwrap_or(&input.from).parse().map_err(|_| invalid(ValidationError::new("date-invalid")))?;
    if (to - from).get_days() > 366 {
        return Err(invalid(ValidationError::new("absence-period-invalid")));
    }
    let models = db::pay_models(pool, input.user_id).await?;
    let mut days = Vec::new();
    let mut day = from;
    while day <= to {
        let date = day.to_string();
        let model = model_on(&models, &date);
        let works = model.map(|m| m.works_on(day.weekday().to_monday_one_offset())).unwrap_or(day.weekday().to_monday_one_offset() <= 5);
        let holiday = holidays::on(day, model.map(|m| m.state.as_str()).unwrap_or(""));
        if from == to || (works && holiday.is_none()) {
            check_open(pool, input.user_id, &date).await?;
            days.push(date);
        }
        day = day.tomorrow().map_err(|e| AppError::Internal(e.into()))?;
    }
    if days.is_empty() {
        return Err(invalid(ValidationError::new("absence-no-working-days")));
    }
    let mut out = Vec::new();
    for d in days {
        out.push(db::put_absence(pool, input.user_id, &d, &input.kind, input.half_day, &input.note).await?);
    }
    tracing::info!(target: "audit", log = "audit", event = "time.absence_recorded", user = input.user_id, from = %input.from, days = out.len(), by = %me.label);
    Ok(out)
}

pub async fn delete_absence(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<Absence> {
    me.require_admin()?;
    let a = db::get_absence(pool, id).await.map_err(not_found)?;
    check_open(pool, a.user_id, &a.date).await?;
    db::delete_absence(pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.absence_deleted", user = a.user_id, date = %a.date, by = %me.label);
    Ok(a)
}

// ---- Overtime paid out ----

pub async fn overtime(pool: &SqlitePool, me: &Me, user: i64) -> AppResult<Vec<OvertimeBooking>> {
    me.read_pay(user)?;
    Ok(db::overtime_bookings(pool, user).await?)
}

pub async fn book_overtime(pool: &SqlitePool, me: &Me, input: &OvertimeInput) -> AppResult<OvertimeBooking> {
    me.require_admin()?;
    let minutes = input.resolve_minutes().map_err(invalid)?;
    if input.note.chars().count() > MAX_DESCRIPTION {
        return Err(invalid(ValidationError::new("entry-description-too-long").arg("max", MAX_DESCRIPTION.to_string())));
    }
    check_open(pool, input.user_id, &format!("{}-01", input.month)).await?;
    let b = db::insert_overtime_booking(pool, input.user_id, &input.month, minutes, &input.note, &me.label).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.overtime_paid_out", user = input.user_id, month = %input.month, minutes, by = %me.label);
    Ok(b)
}

pub async fn delete_overtime(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<OvertimeBooking> {
    me.require_admin()?;
    let b = db::get_overtime_booking(pool, id).await.map_err(not_found)?;
    check_open(pool, b.user_id, &format!("{}-01", b.month)).await?;
    db::delete_overtime_booking(pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.overtime_payout_deleted", user = b.user_id, month = %b.month, minutes = b.minutes, by = %me.label);
    Ok(b)
}

// ---- Team ----

/// Everyone with a pay model or entries, plus the directory: current
/// model, balance at the end of last month, last closed month.
pub async fn team(pool: &SqlitePool, me: &Me, ctx: &Context<'_>) -> AppResult<Vec<TeamMember>> {
    me.require_pay_read()?;
    let mut users: Vec<i64> = db::known_users(pool).await?;
    for id in ctx.names.users.keys() {
        if *id != crate::access::DEV_USER && !users.contains(id) {
            users.push(*id);
        }
    }
    let last_month = shift_month(&ctx.today.strftime("%Y-%m").to_string(), -1);
    let today = ctx.today.to_string();
    let mut out = Vec::new();
    for user in users {
        let models = db::pay_models(pool, user).await?;
        let model = model_on(&models, &today).cloned();
        let balance = if models.iter().any(|m| m.kind == "fixed") {
            Some(load_or_compute(pool, ctx, user, &last_month).await?.closing_balance_minutes)
        } else {
            None
        };
        out.push(TeamMember {
            user_id: user,
            user_name: ctx.names.user(user),
            model,
            balance_minutes: balance,
            last_closed: db::closed_months(pool, user).await?.into_iter().next(),
        });
    }
    out.sort_by_key(|a| a.user_name.to_lowercase());
    tracing::info!(target: "audit", log = "audit", event = "pay.viewed", user = "team", by = %me.label);
    Ok(out)
}

/// Target minutes of a week for a fixed-salary employee (My week), or
/// `None` without a fixed model.
pub async fn week_target(pool: &SqlitePool, user: i64, monday: Date) -> AppResult<Option<i64>> {
    let models = db::pay_models(pool, user).await?;
    let sunday = monday.checked_add(jiff::Span::new().days(6)).map_err(|e| AppError::Internal(e.into()))?;
    let absences = db::absences(pool, user, &monday.to_string(), &sunday.to_string()).await?;
    let off = |date: &str| absences.iter().find(|a| a.date == date && a.kind != "overtime_off").map(|a| a.half_day);
    Ok(target_of(&models, monday, off))
}

/// The hours someone's models ask for in a week. `off` says whether a day
/// is taken off, and `true` if only half of it is.
pub fn target_of(models: &[PayModel], monday: Date, off: impl Fn(&str) -> Option<bool>) -> Option<i64> {
    let mut target = 0;
    let mut fixed = false;
    for day in clock::days(monday) {
        let date = day.to_string();
        let Some(m) = model_on(models, &date).filter(|m| m.kind == "fixed") else { continue };
        fixed = true;
        if !m.works_on(day.weekday().to_monday_one_offset()) || holidays::on(day, &m.state).is_some() {
            continue;
        }
        let mut t = m.daily_minutes();
        if let Some(half) = off(&date) {
            t -= if half { t / 2 } else { t };
        }
        target += t;
    }
    fixed.then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(kind: &str, from: &str) -> PayModel {
        PayModel {
            id: 1,
            user_id: 3,
            valid_from: from.into(),
            kind: kind.into(),
            currency: "EUR".into(),
            hourly_rate_cents: (kind == "hourly").then_some(3000),
            monthly_salary_cents: (kind == "fixed").then_some(400000),
            weekly_minutes: (kind == "fixed").then_some(40 * 60),
            working_days: "12345".into(),
            state: "BY".into(),
            overtime_cap_minutes: None,
            created_at: String::new(),
        }
    }

    fn entry(date: &str, minutes: i64, status: &str) -> Entry {
        Entry {
            id: 0,
            user_id: 3,
            date: date.into(),
            minutes,
            start_time: None,
            end_time: None,
            description: String::new(),
            project_id: Some(7),
            task_id: None,
            crm_company_id: None,
            crm_contact_id: None,
            billable: true,
            status: status.into(),
            return_note: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
            ..Default::default()
        }
    }

    fn absence(date: &str, kind: &str, half: bool) -> Absence {
        Absence { id: 0, user_id: 3, date: date.into(), kind: kind.into(), half_day: half, note: String::new(), created_at: String::new() }
    }

    fn run(models: &[PayModel], entries: &[Entry], absences: &[Absence], month: &str, opening: i64, paid_out: i64) -> Statement {
        let names = Names::default();
        let ctx = Context { names: &names, today: jiff::civil::date(2027, 1, 15), no_project: "—".into() };
        let (first, last) = month_bounds(month).unwrap();
        calculate(Inputs { user: 3, month, first, last, models, entries, absences, opening, paid_out }, &ctx)
    }

    #[test]
    fn fixed_salary_target_and_balance() {
        // December 2026 in Bavaria: 23 weekdays, Christmas and Boxing Day
        // on Friday and Saturday → 22 working days, 8 h each.
        let models = [model("fixed", "2026-01-01")];
        let mut entries: Vec<Entry> = (1..=31)
            .map(|d| format!("2026-12-{d:02}"))
            .filter(|d| d.as_str() <= "2026-12-04")
            .map(|d| entry(&d, 9 * 60, "approved"))
            .collect();
        entries.push(entry("2026-12-07", 60, "open"));
        let absences =
            [absence("2026-12-08", "vacation", false), absence("2026-12-09", "sick", true), absence("2026-12-10", "overtime_off", false)];
        let s = run(&models, &entries, &absences, "2026-12", 120, 60);
        assert_eq!(s.holidays, 1, "Boxing Day is a Saturday");
        assert_eq!(s.target_minutes, (22 * 8 - 8 - 4) * 60, "vacation and half a sick day lower the target, overtime off doesn't");
        assert_eq!((s.worked_minutes, s.pending_minutes), (4 * 9 * 60, 60));
        assert_eq!(s.difference_minutes, 36 * 60 - s.target_minutes);
        assert_eq!(s.closing_balance_minutes, 120 + s.difference_minutes - 60);
        assert_eq!((s.vacation_days, s.sick_days, s.overtime_off_days), (1.0, 0.5, 1.0));
        assert_eq!(s.cost_per_hour_cents, Some((400000 * 60 + s.target_minutes / 2) / s.target_minutes));
        assert_eq!(s.by_project[0].minutes, 36 * 60);
    }

    #[test]
    fn caps_hourly_pay_and_open_months() {
        let mut capped = model("fixed", "2026-01-01");
        capped.overtime_cap_minutes = Some(600);
        capped.weekly_minutes = Some(60);
        capped.working_days = "1".into();
        // Mondays in November 2026: 2, 9, 16, 23, 30 → target 5 h.
        let entries = [entry("2026-11-02", 20 * 60, "approved")];
        let s = run(&[capped], &entries, &[], "2026-11", 0, 0);
        assert_eq!((s.target_minutes, s.difference_minutes, s.counted_minutes, s.closing_balance_minutes), (300, 900, 600, 600));

        let hourly = [model("hourly", "2026-11-16")];
        let entries = [entry("2026-11-10", 120, "approved"), entry("2026-11-20", 90, "approved"), entry("2026-11-21", 30, "submitted")];
        let s = run(&hourly, &entries, &[], "2026-11", 0, 0);
        assert_eq!(s.pay_cents, Some(4500), "only days with an hourly model are paid: 1.5 h × 30");
        assert_eq!((s.target_minutes, s.closing_balance_minutes, s.cost_per_hour_cents), (0, 0, Some(3000)));

        // January 2027 is open on the 15th: target up to today only.
        let s = run(&[model("fixed", "2026-01-01")], &[], &[], "2027-01", 0, 0);
        // Fridays-to-Fridays: 1 Jan holiday, 6 Jan Epiphany (BY) → 11 weekdays to the 15th minus 2.
        assert_eq!(s.target_minutes, 9 * 8 * 60);
    }
}
