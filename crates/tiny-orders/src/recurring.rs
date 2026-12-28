//! Recurring invoices (plan reminders-recurring.md, R3–R5): series made
//! from an invoice, and the daily run that drafts each due period once.

use jiff::civil::Date;
use sqlx::SqlitePool;
use tiny_core::error::AppError;
use tiny_orders_api::*;

use crate::db;
use crate::invoices::{self, Outcome};
use crate::AppState;

/// How far a run catches up per series (periods missed while the app
/// was down, or a start date in the past).
const MAX_CATCH_UP: i64 = 36;

fn months(interval: &str) -> i32 {
    match interval {
        "quarter" => 3,
        "year" => 12,
        _ => 1,
    }
}

/// Period `k` of a series: `start + k` intervals up to the day before
/// `start + k + 1` intervals. Counted from the start each time, so a
/// series starting on the 31st doesn't drift to the 28th.
pub fn period(start: Date, interval: &str, k: i64) -> (Date, Date) {
    let n = months(interval) as i64;
    let at = |i: i64| start.checked_add(jiff::Span::new().months(i * n)).unwrap_or(start);
    let from = at(k);
    let to = at(k + 1).yesterday().unwrap_or(from);
    (from, to)
}

/// The day period `(from, to)` is drafted.
pub fn draft_day(timing: &str, from: Date, to: Date) -> Date {
    if timing == "arrears" {
        to.tomorrow().unwrap_or(to)
    } else {
        from
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    template_json: String,
    interval: String,
    timing: String,
    start_date: String,
    drafted: i64,
    paused: bool,
    created_by: String,
    created_at: String,
}

fn start_of(row: &Row) -> Date {
    row.start_date.parse().unwrap_or_else(|_| crate::clock::today())
}

impl Row {
    fn into_api(self) -> RecurringInvoice {
        let (from, to) = period(start_of(&self), &self.interval, self.drafted);
        RecurringInvoice {
            template: serde_json::from_str(&self.template_json).unwrap_or_else(|_| empty_template()),
            next_from: from.to_string(),
            next_to: to.to_string(),
            next_draft_on: draft_day(&self.timing, from, to).to_string(),
            id: self.id,
            name: self.name,
            interval: self.interval,
            timing: self.timing,
            start_date: self.start_date,
            drafted: self.drafted,
            paused: self.paused,
            created_by: self.created_by,
            created_at: self.created_at,
        }
    }
}

fn empty_template() -> InvoiceDraft {
    InvoiceDraft {
        crm_company_id: None,
        crm_contact_id: None,
        currency: "EUR".into(),
        tax_case: "standard".into(),
        service_from: None,
        service_to: None,
        due_date: String::new(),
        note: String::new(),
        lines: vec![],
    }
}

/// An invoice as a series template (R5): no dates, and no time-entry
/// order or receipt sources, so nothing is billed twice.
async fn template_of(pool: &SqlitePool, invoice: &Invoice) -> Outcome<InvoiceDraft> {
    if invoice.is_credit_note() {
        return Err(ValidationError::new("recurring-from-credit-note").into());
    }
    let lines = db::invoice_lines(pool, invoice.id).await?;
    let mut t = invoices::draft_of(invoice, &lines);
    t.service_from = None;
    t.service_to = None;
    t.due_date = String::new();
    for l in &mut t.lines {
        l.source_kind = String::new();
        l.source_ids = Vec::new();
        l.rate_id = None;
    }
    Ok(t)
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("recurring invoice not found".into()),
        e => e.into(),
    }
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<RecurringInvoice>, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as("SELECT * FROM recurring_invoices ORDER BY paused, name, id").fetch_all(pool).await?;
    Ok(rows.into_iter().map(Row::into_api).collect())
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<RecurringInvoice, AppError> {
    let row: Row = sqlx::query_as("SELECT * FROM recurring_invoices WHERE id = ?").bind(id).fetch_one(pool).await.map_err(not_found)?;
    Ok(row.into_api())
}

/// The drafts and invoices a series made, newest first.
pub async fn invoices_of(pool: &SqlitePool, id: i64) -> Result<Vec<Invoice>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM invoices WHERE recurring_id = ? ORDER BY service_from DESC, id DESC").bind(id).fetch_all(pool).await
}

/// The first day of next month: the default start.
pub fn default_start(today: Date) -> Date {
    today.first_of_month().checked_add(jiff::Span::new().months(1)).unwrap_or(today)
}

/// A series from an invoice (R5).
pub async fn create(state: &AppState, input: &CreateRecurring, by: &str) -> Outcome<RecurringInvoice> {
    input.validate()?;
    let invoice = db::get_invoice(&state.pool, input.from_invoice_id).await?;
    let template = template_of(&state.pool, &invoice).await?;
    let start = match &input.start_date {
        Some(s) => s.parse::<Date>().map_err(|_| ValidationError::new("due-date-invalid").arg("value", s.as_str()))?,
        None => default_start(crate::clock::today()),
    };
    let name = Some(input.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| template.lines.first().map(|l| l.text.trim().to_string()).filter(|t| !t.is_empty()))
        .unwrap_or_else(|| invoice.number.clone().unwrap_or_else(|| format!("#{}", invoice.id)));
    let id = sqlx::query(
        "INSERT INTO recurring_invoices (name, template_json, interval, timing, start_date, created_by) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&name)
    .bind(serde_json::to_string(&template).map_err(|e| AppError::Internal(e.into()))?)
    .bind(&input.interval)
    .bind(&input.timing)
    .bind(start.to_string())
    .bind(by)
    .execute(&state.pool)
    .await?
    .last_insert_rowid();
    tracing::info!(target: "audit", log = "audit", event = "recurring.created", id, from_invoice = invoice.id, interval = %input.interval, by = %by);
    Ok(get(&state.pool, id).await?)
}

/// Name, timing and pause any time; interval and start only before the
/// first draft, so drafted periods keep their meaning.
pub async fn update(state: &AppState, id: i64, input: &UpdateRecurring, by: &str) -> Outcome<RecurringInvoice> {
    input.validate()?;
    if input.start_date.parse::<Date>().is_err() {
        return Err(ValidationError::new("due-date-invalid").arg("value", input.start_date.as_str()).into());
    }
    let current = get(&state.pool, id).await?;
    if current.drafted > 0 && (current.interval != input.interval || current.start_date != input.start_date) {
        return Err(ValidationError::new("recurring-schedule-locked").into());
    }
    sqlx::query("UPDATE recurring_invoices SET name = ?, interval = ?, timing = ?, start_date = ?, paused = ? WHERE id = ?")
        .bind(input.name.trim())
        .bind(&input.interval)
        .bind(&input.timing)
        .bind(&input.start_date)
        .bind(input.paused)
        .bind(id)
        .execute(&state.pool)
        .await?;
    tracing::info!(target: "audit", log = "audit", event = "recurring.updated", id, paused = input.paused, by = %by);
    Ok(get(&state.pool, id).await?)
}

/// Use an invoice's recipient, lines and note for the next drafts (R5).
pub async fn take_template(state: &AppState, id: i64, invoice_id: i64, by: &str) -> Outcome<RecurringInvoice> {
    get(&state.pool, id).await?;
    let invoice = db::get_invoice(&state.pool, invoice_id).await?;
    let template = template_of(&state.pool, &invoice).await?;
    sqlx::query("UPDATE recurring_invoices SET template_json = ? WHERE id = ?")
        .bind(serde_json::to_string(&template).map_err(|e| AppError::Internal(e.into()))?)
        .bind(id)
        .execute(&state.pool)
        .await?;
    tracing::info!(target: "audit", log = "audit", event = "recurring.template_taken", id, invoice = invoice_id, by = %by);
    Ok(get(&state.pool, id).await?)
}

/// Delete a series. Its drafts and invoices stay; they lose the link.
pub async fn delete(state: &AppState, id: i64, by: &str) -> Result<(), AppError> {
    get(&state.pool, id).await?;
    sqlx::query("DELETE FROM recurring_invoices WHERE id = ?").bind(id).execute(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "recurring.deleted", id, by = %by);
    Ok(())
}

/// Draft every period that is due by `today`, for every series not
/// paused (R3). Safe to run from two processes at once.
pub async fn run_due(state: &AppState, today: Date) -> Result<RecurringRun, AppError> {
    let mut run = RecurringRun::default();
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM recurring_invoices WHERE paused = 0 ORDER BY id").fetch_all(&state.pool).await?;
    for id in ids {
        for _ in 0..MAX_CATCH_UP {
            let Ok(row) = sqlx::query_as::<_, Row>("SELECT * FROM recurring_invoices WHERE id = ?").bind(id).fetch_one(&state.pool).await
            else {
                break;
            };
            if row.paused {
                break;
            }
            let (from, to) = period(start_of(&row), &row.interval, row.drafted);
            if draft_day(&row.timing, from, to) > today {
                break;
            }
            match draft_period(state, &row, from, to).await {
                Ok(Some(invoice_id)) => {
                    tracing::info!(target: "audit", log = "audit", event = "recurring.drafted", id, invoice = invoice_id, from = %from, to = %to);
                    run.drafted.push(invoice_id);
                }
                Ok(None) => {} // another process drafted it
                Err(e) => {
                    tracing::warn!(recurring = id, from = %from, error = ?e, "recurring draft failed; tried again on the next run");
                    break;
                }
            }
            // Counted once, by whoever gets there first.
            sqlx::query("UPDATE recurring_invoices SET drafted = drafted + 1 WHERE id = ? AND drafted = ?")
                .bind(id)
                .bind(row.drafted)
                .execute(&state.pool)
                .await?;
        }
    }
    Ok(run)
}

/// One period's draft, or `None` when it exists already.
async fn draft_period(state: &AppState, row: &Row, from: Date, to: Date) -> Outcome<Option<i64>> {
    let mut template: InvoiceDraft = serde_json::from_str(&row.template_json).map_err(|e| AppError::Internal(e.into()))?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM invoices WHERE recurring_id = ? AND service_from = ?)")
        .bind(row.id)
        .bind(from.to_string())
        .fetch_one(&state.pool)
        .await?;
    if exists {
        return Ok(None);
    }
    let created = invoices::create(
        state,
        &CreateInvoice {
            order_id: None,
            amount_cents: None,
            crm_company_id: template.crm_company_id,
            crm_contact_id: template.crm_contact_id,
            currency: Some(template.currency.clone()),
            due_date: None,
            status: "draft".into(),
        },
    )
    .await?;
    let claimed = sqlx::query("UPDATE invoices SET recurring_id = ?, service_from = ? WHERE id = ?")
        .bind(row.id)
        .bind(from.to_string())
        .bind(created.id)
        .execute(&state.pool)
        .await;
    if let Err(e) = claimed {
        invoices::discard(state, created.id).await?;
        return match e {
            sqlx::Error::Database(d) if d.is_unique_violation() => Ok(None),
            e => Err(e.into()),
        };
    }
    template.service_from = Some(from.to_string());
    template.service_to = Some(to.to_string());
    template.due_date = created.due_date.clone();
    if let Err(e) = invoices::save(state, created.id, &template).await {
        invoices::discard(state, created.id).await?;
        return Err(e);
    }
    Ok(Some(created.id))
}

/// The daily job (R3): a run at start, then every hour; each run drafts
/// only what is due, so the hour is just how soon a new day is noticed.
pub fn spawn_job(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            // Off: look again soon, so that what was missed is there
            // shortly after switching on.
            if !tiny_core::features::job_may_run("orders.recurring").await {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                continue;
            }
            match run_due(&state, crate::clock::today()).await {
                Ok(run) if !run.drafted.is_empty() => tracing::info!(drafts = run.drafted.len(), "recurring invoices drafted"),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = ?e, "recurring invoice run failed"),
            }
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn periods_count_from_the_start_and_do_not_drift() {
        assert_eq!(period(d("2027-01-01"), "month", 0), (d("2027-01-01"), d("2027-01-31")));
        assert_eq!(period(d("2027-01-01"), "month", 1), (d("2027-02-01"), d("2027-02-28")));
        assert_eq!(period(d("2027-01-31"), "month", 1), (d("2027-02-28"), d("2027-03-30")));
        assert_eq!(period(d("2027-01-31"), "month", 2), (d("2027-03-31"), d("2027-04-29")));
        assert_eq!(period(d("2027-01-01"), "quarter", 1), (d("2027-04-01"), d("2027-06-30")));
        assert_eq!(period(d("2027-01-01"), "year", 0), (d("2027-01-01"), d("2027-12-31")));
    }

    #[test]
    fn advance_drafts_on_the_first_day_arrears_the_day_after() {
        let (from, to) = period(d("2027-01-01"), "month", 0);
        assert_eq!(draft_day("advance", from, to), d("2027-01-01"));
        assert_eq!(draft_day("arrears", from, to), d("2027-02-01"));
        assert_eq!(default_start(d("2026-12-21")), d("2027-01-01"));
    }
}
