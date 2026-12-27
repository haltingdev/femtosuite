//! The rules of tiny-time (ADR 38): who changes which entry, the timer,
//! submitting and approving weeks, reports. REST, MCP and the web UI
//! all go through here.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_time_api::*;

use crate::access::Me;
use crate::names::{Names, Sight};
use crate::{clock, db};

fn invalid(e: ValidationError) -> AppError {
    crate::i18n::validation_err(e)
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("entry not found".into()),
        other => other.into(),
    }
}

fn locked() -> AppError {
    AppError::Conflict("the entry is submitted or approved; only open entries can be changed".into())
}

// ---- Entries ----

/// An entry the caller may read (404 otherwise, so ids don't leak).
pub async fn entry(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<Entry> {
    let e = db::get_entry(pool, id).await.map_err(not_found)?;
    if me.may_read(e.user_id) {
        Ok(e)
    } else {
        Err(AppError::NotFound("entry not found".into()))
    }
}

pub async fn list(pool: &SqlitePool, me: &Me, p: &ListEntriesParams) -> AppResult<Vec<Entry>> {
    p.validate().map_err(invalid)?;
    Ok(db::list_entries(pool, me.scope(p.user_id), p).await?)
}

/// Books an entry. On a project only if the caller sees it (400
/// `entry-project-unknown` otherwise, as for an id that doesn't exist).
pub async fn create(pool: &SqlitePool, me: &Me, sight: &Sight, input: &EntryInput) -> AppResult<Entry> {
    let user_id = me.own()?;
    let minutes = input.resolve_minutes().map_err(invalid)?;
    if let Some(project) = input.project_id {
        sight.check(project).await?;
    }
    crate::pay::check_open(pool, user_id, &input.date).await?;
    Ok(db::insert_entry(pool, db::NewEntry { user_id, input, minutes }).await?)
}

/// Books an entry with a start and an end, and with a break as two: one
/// before it and one after it, both or none.
pub async fn create_around_break(
    pool: &SqlitePool,
    me: &Me,
    sight: &Sight,
    input: &EntryInput,
    (from, to): (&str, &str),
) -> AppResult<Vec<Entry>> {
    let user_id = me.own()?;
    let parts = split_at_break(input, from, to).map_err(invalid)?;
    if let Some(project) = input.project_id {
        sight.check(project).await?;
    }
    for part in &parts {
        crate::pay::check_open(pool, user_id, &part.date).await?;
    }
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let mut added = Vec::new();
    for part in &parts {
        let minutes = part.resolve_minutes().map_err(invalid)?;
        added.push(db::insert_entry(&mut *tx, db::NewEntry { user_id, input: part, minutes }).await?);
    }
    tx.commit().await?;
    Ok(added)
}

/// What comes after a break past midnight belongs to the next day.
fn split_at_break(input: &EntryInput, from: &str, to: &str) -> Result<Vec<EntryInput>, ValidationError> {
    const DAY: i64 = 24 * 60;
    check_date(&input.date)?;
    let time = |t: &Option<String>| t.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(parse_clock).transpose();
    let (Some(start), Some(end)) = (time(&input.start_time)?, time(&input.end_time)?) else {
        return Err(ValidationError::new("entry-times-both"));
    };
    let whole = EntryInput { minutes: None, duration: None, ..input.clone() };
    let (from, to) = match (from.trim(), to.trim()) {
        ("", "") => return Ok(vec![whole]),
        ("", _) | (_, "") => return Err(ValidationError::new("entry-break-both")),
        (from, to) => (parse_clock(from)?, parse_clock(to)?),
    };
    // In minutes after the start.
    let (from, to) = ((from - start).rem_euclid(DAY), (to - start).rem_euclid(DAY));
    if from == 0 || to <= from || to >= span(start, end) {
        return Err(ValidationError::new("entry-break-outside"));
    }
    let clock = |after: i64| Some(format_clock((start + after) % DAY));
    let after = clock::parse_date(&input.date).filter(|_| start + to >= DAY).and_then(|d| d.tomorrow().ok());
    Ok(vec![
        EntryInput { end_time: clock(from), ..whole.clone() },
        EntryInput { start_time: clock(to), date: after.map(|d| d.to_string()).unwrap_or(whole.date.clone()), ..whole },
    ])
}

/// The caller's own open entry, for changing it.
async fn own_open(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<Entry> {
    let e = db::get_entry(pool, id).await.map_err(not_found)?;
    if Some(e.user_id) != me.user_id {
        return Err(if me.may_read(e.user_id) {
            AppError::Forbidden("only the owner changes an entry".into())
        } else {
            AppError::NotFound("entry not found".into())
        });
    }
    if e.status != "open" {
        return Err(locked());
    }
    crate::pay::check_open(pool, e.user_id, &e.date).await?;
    Ok(e)
}

/// Changes the caller's open entry. Moving it to another project needs
/// sight of that project; an entry on a project its owner no longer sees
/// keeps it, so the week can still be corrected and submitted.
pub async fn update(pool: &SqlitePool, me: &Me, sight: &Sight, id: i64, input: &EntryInput) -> AppResult<Entry> {
    let e = own_open(pool, me, id).await?;
    let minutes = input.resolve_minutes().map_err(invalid)?;
    if let Some(project) = input.project_id.filter(|p| e.project_id != Some(*p)) {
        sight.check(project).await?;
    }
    crate::pay::check_open(pool, e.user_id, &input.date).await?;
    if !db::update_open_entry(pool, id, input, minutes).await? {
        return Err(locked());
    }
    Ok(db::get_entry(pool, id).await?)
}

pub async fn delete(pool: &SqlitePool, me: &Me, id: i64) -> AppResult<()> {
    own_open(pool, me, id).await?;
    if !db::delete_open_entry(pool, id).await? {
        return Err(locked());
    }
    Ok(())
}

/// Input for an entry from an existing one (to change a field or two).
pub fn input_of(e: &Entry) -> EntryInput {
    EntryInput {
        date: e.date.clone(),
        minutes: Some(e.minutes),
        duration: None,
        start_time: e.start_time.clone(),
        end_time: e.end_time.clone(),
        description: e.description.clone(),
        project_id: e.project_id,
        task_id: e.task_id,
        crm_company_id: e.crm_company_id,
        crm_contact_id: e.crm_contact_id,
        billable: e.billable,
        service_id: e.service_id,
    }
}

// ---- Timer ----

pub async fn timer(pool: &SqlitePool, me: &Me) -> AppResult<Option<Timer>> {
    Ok(db::get_timer(pool, me.own()?).await?)
}

/// Starts the caller's timer, on a project only if they see it. Stopping
/// doesn't ask again: the hours were worked, and a timer that can't be
/// stopped would lose them.
pub async fn start_timer(pool: &SqlitePool, me: &Me, sight: &Sight, input: &StartTimer) -> AppResult<Timer> {
    let user = me.own()?;
    if input.description.chars().count() > MAX_DESCRIPTION {
        return Err(invalid(ValidationError::new("entry-description-too-long").arg("max", MAX_DESCRIPTION.to_string())));
    }
    if let Some(project) = input.project_id {
        sight.check(project).await?;
    }
    let now = jiff::Timestamp::now().to_string();
    if !db::start_timer(pool, user, &now, input).await? {
        return Err(AppError::Conflict("a timer is already running; stop it first".into()));
    }
    Ok(db::get_timer(pool, user).await?.expect("just started"))
}

/// Stops the timer and records an entry on the start's local date, with
/// start and end time, rounded up to the rounding step.
pub async fn stop_timer(pool: &SqlitePool, me: &Me, tz: &TimeZone) -> AppResult<Entry> {
    let user = me.own()?;
    let Some(t) = db::get_timer(pool, user).await? else {
        return Err(AppError::NotFound("no timer is running".into()));
    };
    let settings = db::settings(pool).await?;
    let started: jiff::Timestamp = t.started_at.parse().map_err(|e| AppError::Internal(anyhow::anyhow!("bad timer start: {e}")))?;
    let now = jiff::Timestamp::now();
    let input = timer_entry(&t, started, now, settings.rounding_minutes, tz);
    // A closed month keeps the timer running, so nothing is lost.
    crate::pay::check_open(pool, user, &input.date).await?;
    if db::take_timer(pool, user).await?.is_none() {
        return Err(AppError::NotFound("no timer is running".into()));
    }
    let minutes = input.minutes.unwrap_or(1);
    Ok(db::insert_entry(pool, db::NewEntry { user_id: user, input: &input, minutes }).await?)
}

/// The entry a timer makes (pure, for tests).
pub fn timer_entry(t: &Timer, started: jiff::Timestamp, stopped: jiff::Timestamp, step: i64, tz: &TimeZone) -> EntryInput {
    let seconds = (stopped.as_second() - started.as_second()).max(0);
    let step = step.clamp(1, 60);
    let rounded = ((seconds + step * 60 - 1) / (step * 60)).max(1) * step;
    let minutes = rounded.min(MAX_MINUTES);
    let start = tz.to_datetime(started);
    let end = tz.to_datetime(stopped);
    EntryInput {
        date: start.date().to_string(),
        minutes: Some(minutes),
        duration: None,
        start_time: Some(format!("{:02}:{:02}", start.hour(), start.minute())),
        end_time: Some(format!("{:02}:{:02}", end.hour(), end.minute())),
        description: t.description.clone(),
        project_id: t.project_id,
        task_id: t.task_id,
        crm_company_id: None,
        crm_contact_id: None,
        billable: t.billable,
        service_id: t.service_id,
    }
}

pub async fn discard_timer(pool: &SqlitePool, me: &Me) -> AppResult<()> {
    db::take_timer(pool, me.own()?).await?;
    Ok(())
}

// ---- Weeks ----

fn bounds(week: &str) -> AppResult<(String, String)> {
    let (m, s) = clock::week_bounds(week).ok_or_else(|| invalid(ValidationError::new("week-invalid")))?;
    Ok((m.to_string(), s.to_string()))
}

/// One person's week, as the caller may see it.
pub async fn week(pool: &SqlitePool, me: &Me, user: i64, week: &str) -> AppResult<Week> {
    if !me.may_read(user) {
        return Err(AppError::NotFound("week not found".into()));
    }
    let (from, to) = bounds(week)?;
    let p = ListEntriesParams { from: Some(from.clone()), to: Some(to.clone()), ..Default::default() };
    let entries = db::list_entries(pool, Some(user), &p).await?;
    Ok(summarize(week, user, from, to, &entries))
}

pub fn summarize(week: &str, user: i64, from: String, to: String, entries: &[Entry]) -> Week {
    let mut statuses: Vec<&str> = entries.iter().map(|e| e.status.as_str()).collect();
    statuses.sort_unstable();
    statuses.dedup();
    let status = match statuses.as_slice() {
        [] => "empty",
        [one] => one,
        _ => "mixed",
    };
    Week {
        week: week.to_string(),
        user_id: user,
        user_name: None,
        from,
        to,
        status: status.to_string(),
        minutes: entries.iter().map(|e| e.minutes).sum(),
        entries: entries.len() as i64,
        return_note: entries
            .iter()
            .find(|e| e.status == "open" && !e.return_note.is_empty())
            .map(|e| e.return_note.clone())
            .unwrap_or_default(),
    }
}

/// Submits the caller's open entries of a week. Without approval they
/// are approved at once.
pub async fn submit(pool: &SqlitePool, me: &Me, week_id: &str) -> AppResult<Week> {
    let user = me.own()?;
    let (from, to) = bounds(week_id)?;
    let target = if db::settings(pool).await?.approval_required { "submitted" } else { "approved" };
    if db::set_status(pool, user, &from, &to, "open", target, "").await? == 0 {
        return Err(invalid(ValidationError::new("week-nothing-to-submit")));
    }
    tracing::info!(target: "audit", log = "audit", event = "time.week_submitted", user, week = week_id, status = target);
    week(pool, me, user, week_id).await
}

/// Takes a submitted week back before it is approved.
pub async fn withdraw(pool: &SqlitePool, me: &Me, week_id: &str) -> AppResult<Week> {
    let user = me.own()?;
    let (from, to) = bounds(week_id)?;
    if db::set_status(pool, user, &from, &to, "submitted", "open", "").await? == 0 {
        return Err(AppError::Conflict("nothing in this week is waiting for approval".into()));
    }
    week(pool, me, user, week_id).await
}

/// Approves someone else's submitted week; one's own is refused.
pub async fn approve(pool: &SqlitePool, me: &Me, user: i64, week_id: &str) -> AppResult<Week> {
    me.require_approver_of(user)?;
    let (from, to) = bounds(week_id)?;
    if db::set_status(pool, user, &from, &to, "submitted", "approved", "").await? == 0 {
        return Err(AppError::Conflict("nothing in this week is waiting for approval".into()));
    }
    tracing::info!(target: "audit", log = "audit", event = "time.week_approved", user, week = week_id, by = %me.label);
    week(pool, me, user, week_id).await
}

/// Sends a submitted week back to its owner with a note. Not one's own:
/// its owner withdraws it instead.
pub async fn return_week(pool: &SqlitePool, me: &Me, user: i64, week_id: &str, note: &str) -> AppResult<Week> {
    me.require_approver_of(user)?;
    let (from, to) = bounds(week_id)?;
    let note: String = note.trim().chars().take(MAX_DESCRIPTION).collect();
    if db::set_status(pool, user, &from, &to, "submitted", "open", &note).await? == 0 {
        return Err(AppError::Conflict("nothing in this week is waiting for approval".into()));
    }
    tracing::info!(target: "audit", log = "audit", event = "time.week_returned", user, week = week_id, by = %me.label);
    week(pool, me, user, week_id).await
}

/// Admins open an approved week again (billed entries stay locked).
pub async fn reopen(pool: &SqlitePool, me: &Me, user: i64, week_id: &str) -> AppResult<Week> {
    me.require_admin()?;
    let (from, to) = bounds(week_id)?;
    crate::pay::check_open(pool, user, &from).await?;
    crate::pay::check_open(pool, user, &to).await?;
    if db::set_status(pool, user, &from, &to, "approved", "open", "").await? == 0 {
        return Err(AppError::Conflict("nothing in this week is approved".into()));
    }
    tracing::info!(target: "audit", log = "audit", event = "time.week_reopened", user, week = week_id, by = %me.label);
    week(pool, me, user, week_id).await
}

/// Weeks waiting for approval: (user, week), oldest first.
pub async fn pending(pool: &SqlitePool, me: &Me) -> AppResult<Vec<(i64, String)>> {
    me.require_approver()?;
    let mut weeks: Vec<(i64, String)> = Vec::new();
    for (user, date) in db::dates_with_status(pool, "submitted").await? {
        if let Some(d) = clock::parse_date(&date) {
            let w = (user, clock::week_of(d));
            if !weeks.contains(&w) {
                weeks.push(w);
            }
        }
    }
    Ok(weeks)
}

// ---- Settings ----

pub async fn save_settings(pool: &SqlitePool, me: &Me, s: &Settings) -> AppResult<Settings> {
    me.require_settings()?;
    s.validate().map_err(invalid)?;
    db::save_settings(pool, s, &me.label).await?;
    Ok(db::settings(pool).await?)
}

// ---- Report ----

/// A report group's label, as the reader sees names.
pub fn label(names: &Names, key: &str, e: &Entry, none: &str) -> String {
    match key.split_once(':') {
        Some(("project", _)) => names.project(e.project_id).unwrap_or_default(),
        Some(("task", _)) => names.task(e.task_id).unwrap_or_default(),
        Some(("user", _)) => names.user(e.user_id),
        Some(("customer", id)) => id.parse().map(|id| names.company(id)).unwrap_or_default(),
        _ if key == "none" => none.to_string(),
        _ => key.to_string(),
    }
}

/// Fails with 503 when an app an answer depends on didn't answer.
fn needs(up: bool, app: &str) -> AppResult<()> {
    if up {
        Ok(())
    } else {
        Err(AppError::Unavailable(format!("{app} can't be reached")))
    }
}

/// Hours over a period, grouped; `none` labels hours outside any group.
/// By customer (as group or filter) it is 503 while tiny-projects, which
/// knows whose project an entry is on, doesn't answer: the hours would
/// be listed for the wrong customer.
pub async fn report(pool: &SqlitePool, me: &Me, p: &ReportParams, names: &Names, none: &str) -> AppResult<Report> {
    p.validate().map_err(invalid)?;
    let params = ListEntriesParams { from: Some(p.from.clone()), to: Some(p.to.clone()), project_id: p.project_id, ..Default::default() };
    let entries = db::list_entries(pool, me.scope(p.user_id), &params).await?;
    if p.crm_company_id.is_some() || p.grouping() == "customer" {
        needs(names.projects_up || entries.iter().all(|e| e.project_id.is_none()), "tiny-projects")?;
    }
    let entries: Vec<Entry> =
        entries.into_iter().filter(|e| p.crm_company_id.is_none() || names.customer_of(e) == p.crm_company_id).collect();
    let group = p.grouping().to_string();
    let mut rows: BTreeMap<String, ReportRow> = BTreeMap::new();
    for e in &entries {
        let key = match group.as_str() {
            "task" => e.task_id.map(|t| format!("task:{t}")),
            "customer" => names.customer_of(e).map(|c| format!("customer:{c}")),
            "user" => Some(format!("user:{}", e.user_id)),
            "day" => Some(e.date.clone()),
            _ => e.project_id.map(|p| format!("project:{p}")),
        }
        .unwrap_or_else(|| "none".to_string());
        let row = rows.entry(key.clone()).or_insert_with(|| ReportRow {
            label: label(names, &key, e, none),
            key,
            minutes: 0,
            billable_minutes: 0,
            budget_minutes: None,
            budget_used_minutes: None,
        });
        row.minutes += e.minutes;
        if e.billable {
            row.billable_minutes += e.minutes;
        }
    }
    let mut rows: Vec<ReportRow> = rows.into_values().collect();
    if group == "project" {
        // Budgets are for the whole project: compare all hours ever booked.
        for row in &mut rows {
            let Some(id) = row.key.strip_prefix("project:").and_then(|i| i.parse::<i64>().ok()) else { continue };
            if let Some(budget) = names.budget(id) {
                row.budget_minutes = Some(budget);
                row.budget_used_minutes = Some(db::project_minutes(pool, id).await?);
            }
        }
    }
    if group != "day" {
        rows.sort_by(|a, b| b.minutes.cmp(&a.minutes).then(a.label.cmp(&b.label)));
    }
    Ok(Report {
        from: p.from.clone(),
        to: p.to.clone(),
        group_by: group,
        minutes: rows.iter().map(|r| r.minutes).sum(),
        billable_minutes: rows.iter().map(|r| r.billable_minutes).sum(),
        rows,
    })
}

// ---- Hours on a project or for a customer (plan step 4) ----

/// All-time hours on a project (by task) or for a customer (by
/// project), for the panels in tiny-projects and tiny-crm. Everyone's
/// hours, totals only, for projects the reader may see in tiny-projects
/// (ADR 37); other apps and approvers see all. An unseen project is 404.
/// While tiny-projects doesn't answer, this is 503: which projects are
/// the customer's, and which the reader sees, would be a guess.
pub async fn hours(pool: &SqlitePool, me: &Me, names: &Names, p: &HoursParams, today: jiff::civil::Date, none: &str) -> AppResult<Hours> {
    let sees = |id: i64| me.sees_all || names.sees_project(id);
    let month = today.strftime("%Y-%m").to_string();
    needs(names.projects_up || (p.project_id.is_none() && !db::any_project_entries(pool).await?), "tiny-projects")?;
    let entries: Vec<Entry> = match (p.project_id, p.crm_company_id) {
        (Some(project), _) => {
            if !sees(project) {
                return Err(AppError::NotFound("not found".into()));
            }
            db::list_entries(pool, None, &ListEntriesParams { project_id: Some(project), ..Default::default() }).await?
        }
        (None, Some(company)) => {
            let projects: Vec<i64> =
                names.project_meta.iter().filter(|(id, m)| m.0 == Some(company) && sees(**id)).map(|(id, _)| *id).collect();
            db::entries_for_customer(pool, &projects, company)
                .await?
                .into_iter()
                .filter(|e| e.project_id.is_none_or(|p| sees(p) && names.customer_of(e) == Some(company)))
                .collect()
        }
        (None, None) => return Err(invalid(ValidationError::new("hours-target-required"))),
    };
    let by_task = p.project_id.is_some();
    let mut h = Hours { budget_minutes: p.project_id.and_then(|id| names.budget(id)), ..Default::default() };
    let mut lines: BTreeMap<String, HoursLine> = BTreeMap::new();
    for e in &entries {
        h.minutes += e.minutes;
        if e.billable {
            h.billable_minutes += e.minutes;
        }
        if e.date.starts_with(&month) {
            h.month_minutes += e.minutes;
        }
        let key = if by_task { e.task_id.map(|t| format!("task:{t}")) } else { e.project_id.map(|p| format!("project:{p}")) }
            .unwrap_or_else(|| "none".into());
        let line = lines.entry(key.clone()).or_insert_with(|| HoursLine { label: label(names, &key, e, none), key, minutes: 0 });
        line.minutes += e.minutes;
    }
    h.lines = lines.into_values().collect();
    h.lines.sort_by(|a, b| b.minutes.cmp(&a.minutes).then(a.label.cmp(&b.label)));
    Ok(h)
}

/// Billable hours for customer billing (plan step 5): approved,
/// billable, not billed yet. Approvers may look; billers
/// (`orders.invoices.issue`, other apps) too. Projects the reader
/// can't see in tiny-projects are left out (404 when asked for).
///
/// These hours end up on an invoice, so nothing is guessed: when an app
/// that knows the customer or a name the lines use doesn't answer, this
/// is 503 instead of a partial list or one for the wrong customer.
pub async fn billable(pool: &SqlitePool, me: &Me, names: &Names, p: &BillableParams) -> AppResult<Billable> {
    if !(me.bills || me.sees_all) {
        return Err(AppError::Forbidden("billable hours need orders.invoices.issue or time.entries.approve".into()));
    }
    for d in [&p.from, &p.to].into_iter().flatten() {
        check_date(d).map_err(invalid)?;
    }
    if p.project_id.is_none() && p.crm_company_id.is_none() {
        return Err(invalid(ValidationError::new("billable-target-required")));
    }
    let sees = |id: i64| me.sees_all || names.sees_project(id);
    if let Some(project) = p.project_id {
        needs(names.projects_up, "tiny-projects")?;
        if !sees(project) {
            return Err(AppError::NotFound("not found".into()));
        }
    }
    let unbilled = db::unbilled(pool, p.from.as_deref(), p.to.as_deref()).await?;
    // Any of them could belong to the customer: only its project tells.
    needs(names.projects_up || unbilled.iter().all(|e| e.project_id.is_none()), "tiny-projects")?;
    let entries: Vec<BillableEntry> = unbilled
        .into_iter()
        .filter(|e| p.project_id.is_none_or(|x| e.project_id == Some(x)))
        .filter(|e| e.project_id.is_none_or(sees))
        .filter(|e| p.crm_company_id.is_none_or(|c| names.customer_of(e) == Some(c)))
        .map(|e| BillableEntry { customer_id: names.customer_of(&e), entry: names.view(e) })
        .collect();
    needs(names.tasks_up || entries.iter().all(|e| e.entry.entry.task_id.is_none()), "tiny-projects")?;
    needs(names.users_up || entries.is_empty(), "tiny-auth")?;
    let minutes = entries.iter().map(|e| e.entry.entry.minutes).sum();
    Ok(Billable { entries, minutes })
}

/// Marking and giving back is tiny-orders' call (stack secret), never
/// a person's, whatever they may do in tiny-orders.
fn biller(me: &Me) -> AppResult<()> {
    if me.marks_billed {
        Ok(())
    } else {
        Err(AppError::Forbidden("hours are marked billed by tiny-orders, not by people".into()))
    }
}

pub async fn mark_billed(pool: &SqlitePool, me: &Me, m: &MarkBilled) -> AppResult<BillingResult> {
    biller(me)?;
    let mut ids = m.entry_ids.clone();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() || m.invoice_id <= 0 {
        return Err(invalid(ValidationError::new("billing-invalid")));
    }
    let Some((entries, minutes)) = db::mark_billed(pool, m.invoice_id, &ids).await? else {
        return Err(AppError::Conflict("some entries are not approved, not billable or already billed".into()));
    };
    tracing::info!(target: "audit", log = "audit", event = "time.entries_billed", invoice = m.invoice_id, entries, minutes, by = %me.label);
    Ok(BillingResult { entries, minutes })
}

pub async fn unbill(pool: &SqlitePool, me: &Me, u: &Unbill) -> AppResult<BillingResult> {
    biller(me)?;
    let (entries, minutes) = db::unbill(pool, u.invoice_id, u.entry_ids.as_deref()).await?;
    tracing::info!(target: "audit", log = "audit", event = "time.entries_unbilled", invoice = u.invoice_id, entries, minutes, by = %me.label);
    Ok(BillingResult { entries, minutes })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_break_makes_two_entries() {
        let input = |start: &str, end: &str| EntryInput {
            date: "2026-11-11".into(),
            start_time: Some(start.into()),
            end_time: Some(end.into()),
            duration: Some("9:00".into()),
            ..Default::default()
        };
        let split = |start: &str, end: &str, from: &str, to: &str| match split_at_break(&input(start, end), from, to) {
            Ok(parts) => {
                let text = |p: &EntryInput| {
                    let time = |t: &Option<String>| t.clone().unwrap();
                    format!("{} {}-{} {}", &p.date[8..], time(&p.start_time), time(&p.end_time), p.resolve_minutes().unwrap())
                };
                parts.iter().map(text).collect::<Vec<_>>().join(", ")
            }
            Err(e) => e.code.to_string(),
        };
        assert_eq!(split("08:00", "16:30", "12:00", "12:30"), "11 08:00-12:00 240, 11 12:30-16:30 240");
        assert_eq!(split("08:00", "16:30", " ", ""), "11 08:00-16:30 510", "the times count, not the length typed");
        assert_eq!(split("22:00", "06:00", "01:30", "02:15"), "11 22:00-01:30 210, 12 02:15-06:00 225");
        assert_eq!(split("22:00", "06:00", "23:30", "00:00"), "11 22:00-23:30 90, 12 00:00-06:00 360");
        assert_eq!(split("22:00", "06:00", "23:00", "23:30"), "11 22:00-23:00 60, 11 23:30-06:00 390");
        for (from, to) in [("07:00", "08:30"), ("08:00", "08:30"), ("16:00", "16:30"), ("12:30", "12:00"), ("12:00", "12:00")] {
            assert_eq!(split("08:00", "16:30", from, to), "entry-break-outside", "{from} to {to}");
        }
        assert_eq!(split("08:00", "16:30", "12:00", ""), "entry-break-both");
        assert_eq!(split("08:00", "", "12:00", "12:30"), "entry-times-both");
    }

    #[test]
    fn timer_rounds_up_and_keeps_local_times() {
        let t = Timer {
            user_id: 1,
            started_at: String::new(),
            description: "Review".into(),
            project_id: Some(3),
            task_id: None,
            billable: true,
            service_id: Some(5),
        };
        let tz = TimeZone::get("Europe/Berlin").unwrap();
        let start: jiff::Timestamp = "2026-12-14T07:58:10Z".parse().unwrap();
        let stop: jiff::Timestamp = "2026-12-14T09:05:20Z".parse().unwrap();
        let e = timer_entry(&t, start, stop, 1, &tz);
        assert_eq!(e.service_id, Some(5), "the entry keeps the timer's service type");
        assert_eq!(
            (e.minutes, e.date.as_str(), e.start_time.as_deref(), e.end_time.as_deref()),
            (Some(68), "2026-12-14", Some("08:58"), Some("10:05"))
        );
        assert_eq!(timer_entry(&t, start, stop, 15, &tz).minutes, Some(75));
        assert_eq!(timer_entry(&t, start, start, 15, &tz).minutes, Some(15), "at least one step");
        let late: jiff::Timestamp = "2026-12-14T23:30:00Z".parse().unwrap();
        assert_eq!(timer_entry(&t, late, stop, 1, &tz).date, "2026-12-15", "local date of the start");
    }
}
