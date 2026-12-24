//! Service types, bill rates and the rounding of hours (plan
//! customer-billing.md step 5, B7, B8, B10, B22–B25): storage, the
//! changes with their audit events, and pricing invoice lines.

use sqlx::SqlitePool;
use tiny_orders_api::{
    resolve_rate, BillRate, CompanyRounding, LineInput, RateQuery, Rounding, RoundingSettings, SaveBillRate, SaveRounding, SaveServiceType,
    ServiceType, ValidationError,
};

use crate::invoices::Outcome;

/// A UNIQUE constraint failed: the same name or rate key exists.
fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.message().contains("UNIQUE"))
}

/// A foreign key refused: something still refers to the row.
fn is_fk_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.message().contains("FOREIGN KEY"))
}

// ---- Service types (B8) ----

pub async fn service_types(pool: &SqlitePool) -> Result<Vec<ServiceType>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM service_types ORDER BY archived, name COLLATE NOCASE").fetch_all(pool).await
}

pub async fn service_type(pool: &SqlitePool, id: i64) -> Result<ServiceType, sqlx::Error> {
    sqlx::query_as("SELECT * FROM service_types WHERE id = ?1").bind(id).fetch_one(pool).await
}

/// Create (`id` none) or change a service type.
pub async fn save_service_type(pool: &SqlitePool, id: Option<i64>, input: &SaveServiceType, by: &str) -> Outcome<ServiceType> {
    input.validate()?;
    let result = match id {
        None => {
            sqlx::query_as("INSERT INTO service_types (name, unit, archived) VALUES (?1, ?2, ?3) RETURNING *")
                .bind(input.name.trim())
                .bind(&input.unit)
                .bind(input.archived)
                .fetch_one(pool)
                .await
        }
        Some(id) => {
            sqlx::query_as("UPDATE service_types SET name = ?1, unit = ?2, archived = ?3 WHERE id = ?4 RETURNING *")
                .bind(input.name.trim())
                .bind(&input.unit)
                .bind(input.archived)
                .bind(id)
                .fetch_one(pool)
                .await
        }
    };
    let saved: ServiceType = match result {
        Err(e) if is_unique_violation(&e) => return Err(ValidationError::new("service-name-taken").into()),
        other => other?,
    };
    let event = if id.is_some() { "service_type.changed" } else { "service_type.created" };
    tracing::info!(target: "audit", log = "audit", event, service_type = saved.id, name = %saved.name, archived = saved.archived, by = %by);
    Ok(saved)
}

// ---- Bill rates (B7, B23) ----

/// All rates, the general ones first, then per company and project.
pub async fn rates(pool: &SqlitePool) -> Result<Vec<BillRate>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM bill_rates
         ORDER BY crm_company_id IS NOT NULL, crm_company_id, project_id IS NOT NULL, project_id,
                  service_type_id IS NOT NULL, service_type_id, currency, valid_from DESC",
    )
    .fetch_all(pool)
    .await
}

/// Ids of the rates that lines of invoices and quotes used.
pub async fn used_rates(pool: &SqlitePool) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT rate_id FROM invoice_lines WHERE rate_id IS NOT NULL
         UNION SELECT rate_id FROM quote_lines WHERE rate_id IS NOT NULL",
    )
    .fetch_all(pool)
    .await
}

async fn rate_in_use(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM invoice_lines WHERE rate_id = ?1) OR EXISTS (SELECT 1 FROM quote_lines WHERE rate_id = ?1)",
    )
    .bind(id)
    .fetch_one(pool)
    .await
}

/// Create (`id` none) or change a rate. A rate that a line of an invoice or quote used is
/// kept as it was: a new price gets a rate of its own from a later date.
pub async fn save_rate(pool: &SqlitePool, id: Option<i64>, input: &SaveBillRate, by: &str) -> Outcome<BillRate> {
    input.validate()?;
    if let Some(service) = input.service_type_id {
        if sqlx::query_scalar::<_, i64>("SELECT id FROM service_types WHERE id = ?1").bind(service).fetch_optional(pool).await?.is_none() {
            return Err(ValidationError::new("service-type-unknown").into());
        }
    }
    if let Some(id) = id {
        if rate_in_use(pool, id).await? {
            return Err(ValidationError::new("rate-in-use").into());
        }
    }
    let note = input.note.trim();
    let result =
        match id {
            None => sqlx::query_as(
                "INSERT INTO bill_rates (crm_company_id, project_id, service_type_id, currency, amount_cents, valid_from, note, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING *",
            )
            .bind(input.crm_company_id)
            .bind(input.project_id)
            .bind(input.service_type_id)
            .bind(input.currency.to_uppercase())
            .bind(input.amount_cents)
            .bind(&input.valid_from)
            .bind(note)
            .bind(by)
            .fetch_one(pool)
            .await,
            Some(id) => {
                sqlx::query_as(
                    "UPDATE bill_rates SET crm_company_id = ?1, project_id = ?2, service_type_id = ?3, currency = ?4,
                                       amount_cents = ?5, valid_from = ?6, note = ?7
                 WHERE id = ?8 RETURNING *",
                )
                .bind(input.crm_company_id)
                .bind(input.project_id)
                .bind(input.service_type_id)
                .bind(input.currency.to_uppercase())
                .bind(input.amount_cents)
                .bind(&input.valid_from)
                .bind(note)
                .bind(id)
                .fetch_one(pool)
                .await
            }
        };
    let rate: BillRate = match result {
        Err(e) if is_unique_violation(&e) => return Err(ValidationError::new("rate-duplicate").into()),
        other => other?,
    };
    let event = if id.is_some() { "rate.changed" } else { "rate.created" };
    tracing::info!(target: "audit", log = "audit", event, rate = rate.id, company = ?rate.crm_company_id, project = ?rate.project_id,
        service_type = ?rate.service_type_id, amount_cents = rate.amount_cents, currency = %rate.currency,
        valid_from = %rate.valid_from, by = %by);
    Ok(rate)
}

/// Delete a rate no invoice line used.
pub async fn delete_rate(pool: &SqlitePool, id: i64, by: &str) -> Outcome<()> {
    if rate_in_use(pool, id).await? {
        return Err(ValidationError::new("rate-in-use").into());
    }
    match sqlx::query("DELETE FROM bill_rates WHERE id = ?1").bind(id).execute(pool).await {
        Err(e) if is_fk_violation(&e) => return Err(ValidationError::new("rate-in-use").into()),
        Err(e) => return Err(e.into()),
        Ok(r) if r.rows_affected() == 0 => return Err(sqlx::Error::RowNotFound.into()),
        Ok(_) => {}
    }
    tracing::info!(target: "audit", log = "audit", event = "rate.deleted", rate = id, by = %by);
    Ok(())
}

/// The rate for a query (B7), or `None`.
pub async fn resolve(pool: &SqlitePool, q: &RateQuery) -> Result<Option<BillRate>, sqlx::Error> {
    let candidates: Vec<BillRate> = sqlx::query_as("SELECT * FROM bill_rates WHERE currency = ?1 AND valid_from <= ?2")
        .bind(&q.currency)
        .bind(&q.on)
        .fetch_all(pool)
        .await?;
    Ok(resolve_rate(&candidates, q).cloned())
}

// ---- Rounding (B10, B25) ----

pub async fn rounding(pool: &SqlitePool) -> Result<RoundingSettings, sqlx::Error> {
    let rows: Vec<CompanyRounding> =
        sqlx::query_as("SELECT crm_company_id, mode, minutes FROM billing_rounding ORDER BY crm_company_id").fetch_all(pool).await?;
    let default = rows.iter().find(|r| r.crm_company_id == 0).map(|r| Rounding { mode: r.mode.clone(), minutes: r.minutes });
    Ok(RoundingSettings { default: default.unwrap_or_default(), companies: rows.into_iter().filter(|r| r.crm_company_id != 0).collect() })
}

/// Set the default (no company) or a company's own rounding.
pub async fn save_rounding(pool: &SqlitePool, input: &SaveRounding, by: &str) -> Outcome<RoundingSettings> {
    let rounding = Rounding { mode: input.mode.clone(), minutes: input.minutes };
    rounding.validate()?;
    let company = input.crm_company_id.unwrap_or(0);
    if company < 0 {
        return Err(ValidationError::new("company-invalid").into());
    }
    sqlx::query(
        "INSERT INTO billing_rounding (crm_company_id, mode, minutes) VALUES (?1, ?2, ?3)
         ON CONFLICT(crm_company_id) DO UPDATE SET mode = excluded.mode, minutes = excluded.minutes",
    )
    .bind(company)
    .bind(&rounding.mode)
    .bind(rounding.minutes)
    .execute(pool)
    .await?;
    tracing::info!(target: "audit", log = "audit", event = "rounding.changed", company = ?input.crm_company_id, mode = %rounding.mode,
        minutes = rounding.minutes, by = %by);
    Ok(self::rounding(pool).await?)
}

/// A company goes back to the default.
pub async fn delete_company_rounding(pool: &SqlitePool, crm_company_id: i64, by: &str) -> Outcome<RoundingSettings> {
    if crm_company_id > 0 {
        sqlx::query("DELETE FROM billing_rounding WHERE crm_company_id = ?1").bind(crm_company_id).execute(pool).await?;
        tracing::info!(target: "audit", log = "audit", event = "rounding.changed", company = crm_company_id, mode = "default", by = %by);
    }
    Ok(rounding(pool).await?)
}

// ---- Pricing invoice lines (B24) ----

/// The rate for an invoice line with this service type, if any: for the
/// invoice's company and currency, on the end of its service period,
/// else today (B24). Contacts without a company get the general rates
/// (B23).
pub async fn rate_for_line(
    pool: &SqlitePool,
    crm_company_id: Option<i64>,
    currency: &str,
    service_to: Option<&str>,
    service_type_id: i64,
) -> Result<Option<BillRate>, sqlx::Error> {
    let on = service_to.map(str::to_string).unwrap_or_else(|| crate::clock::today().to_string());
    let q = RateQuery { crm_company_id, project_id: None, service_type_id: Some(service_type_id), currency: currency.to_uppercase(), on };
    resolve(pool, &q).await
}

/// Before saving a draft (an invoice's or a quote's): each line with a service type keeps the rate
/// its price came from, and no rate when the price was typed (B24).
/// Unknown service types are refused.
pub async fn mark_rates(
    pool: &SqlitePool,
    crm_company_id: Option<i64>,
    currency: &str,
    service_to: Option<&str>,
    lines: &mut [LineInput],
) -> Outcome<()> {
    for (i, line) in lines.iter_mut().enumerate() {
        let Some(service) = line.service_type_id else {
            line.rate_id = None;
            continue;
        };
        if sqlx::query_scalar::<_, i64>("SELECT id FROM service_types WHERE id = ?1").bind(service).fetch_optional(pool).await?.is_none() {
            return Err(ValidationError::new("service-type-unknown").arg("line", (i + 1).to_string()).into());
        }
        let rate = rate_for_line(pool, crm_company_id, currency, service_to, service).await?;
        line.rate_id = rate.filter(|r| r.amount_cents == line.unit_price_cents).map(|r| r.id);
    }
    Ok(())
}

// ---- tiny-projects (B7 levels 1–2) ----

/// tiny-projects' projects, for project rates; `None` when it can't be
/// reached. Called with the stack secret (ADR 17), `TINY_PROJECTS_URL`.
pub async fn projects() -> Option<Vec<tiny_projects_client::api::Project>> {
    projects_as(None).await
}

/// [`projects`] as the person with this session token: only the
/// projects they may see. Without a token, as the stack.
pub async fn projects_as(user_token: Option<String>) -> Option<Vec<tiny_projects_client::api::Project>> {
    let url = tiny_core::config::service_url("TINY_PROJECTS_URL", "http://127.0.0.1:3001");
    let client = tiny_projects_client::TinyProjectsClient::with_timeout(url, std::time::Duration::from_secs(2));
    let client = match (user_token, tiny_core::config::stack_secret_from_env()) {
        (Some(token), _) => client.with_user_token(token),
        (None, Some(secret)) => client.with_stack_secret(secret),
        (None, None) => client,
    };
    match client.list_projects().await {
        Ok(p) => Some(p),
        Err(e) => {
            tracing::warn!("tiny-projects didn't list its projects ({e}); project rates show by id");
            None
        }
    }
}
