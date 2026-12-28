//! Database queries for tiny-time. Rules (who, which status) live in
//! `service.rs`; these only read and write.

use sqlx::SqlitePool;
use tiny_time_api::*;

/// A validated entry, ready to store.
pub struct NewEntry<'a> {
    pub user_id: i64,
    pub input: &'a EntryInput,
    pub minutes: i64,
}

fn clean(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| match parse_clock(s) {
        Ok(m) => format_clock(m),
        Err(_) => s.to_string(),
    })
}

pub async fn get_entry(pool: &SqlitePool, id: i64) -> Result<Entry, sqlx::Error> {
    sqlx::query_as("SELECT * FROM entries WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn list_entries(pool: &SqlitePool, user: Option<i64>, p: &ListEntriesParams) -> Result<Vec<Entry>, sqlx::Error> {
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM entries WHERE 1 = 1");
    if let Some(u) = user {
        qb.push(" AND user_id = ").push_bind(u);
    }
    if let Some(d) = &p.from {
        qb.push(" AND date >= ").push_bind(d);
    }
    if let Some(d) = &p.to {
        qb.push(" AND date <= ").push_bind(d);
    }
    if let Some(x) = p.project_id {
        qb.push(" AND project_id = ").push_bind(x);
    }
    if let Some(x) = p.task_id {
        qb.push(" AND task_id = ").push_bind(x);
    }
    if let Some(s) = &p.status {
        qb.push(" AND status = ").push_bind(s);
    }
    qb.push(" ORDER BY date DESC, COALESCE(start_time, '') DESC, id DESC");
    qb.build_query_as().fetch_all(pool).await
}

/// All minutes ever booked on a project (budgets).
pub async fn project_minutes(pool: &SqlitePool, project: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE(SUM(minutes), 0) FROM entries WHERE project_id = ?").bind(project).fetch_one(pool).await
}

/// Entries on any of `projects`, or booked on the company directly.
pub async fn entries_for_customer(pool: &SqlitePool, projects: &[i64], company: i64) -> Result<Vec<Entry>, sqlx::Error> {
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM entries WHERE crm_company_id = ");
    qb.push_bind(company);
    if !projects.is_empty() {
        qb.push(" OR project_id IN (");
        let mut sep = qb.separated(", ");
        for p in projects {
            sep.push_bind(*p);
        }
        qb.push(")");
    }
    qb.push(" ORDER BY date DESC, id DESC");
    qb.build_query_as().fetch_all(pool).await
}

/// Whether any hours are booked on a project at all.
pub async fn any_project_entries(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entries WHERE project_id IS NOT NULL)").fetch_one(pool).await
}

pub async fn insert_entry<'e>(db: impl sqlx::Executor<'e, Database = sqlx::Sqlite>, e: NewEntry<'_>) -> Result<Entry, sqlx::Error> {
    let i = e.input;
    sqlx::query_as(
        "INSERT INTO entries (user_id, date, minutes, start_time, end_time, description, project_id, task_id,
                              crm_company_id, crm_contact_id, billable, service_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING *",
    )
    .bind(e.user_id)
    .bind(&i.date)
    .bind(e.minutes)
    .bind(clean(&i.start_time))
    .bind(clean(&i.end_time))
    .bind(i.description.trim())
    .bind(i.project_id)
    .bind(i.task_id)
    .bind(i.crm_company_id)
    .bind(i.crm_contact_id)
    .bind(i.billable)
    .bind(i.service_id)
    .fetch_one(db)
    .await
}

/// Changes an entry while it is still open (the status check is part of
/// the update, so a concurrent submit wins).
pub async fn update_open_entry(pool: &SqlitePool, id: i64, i: &EntryInput, minutes: i64) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE entries SET date = ?, minutes = ?, start_time = ?, end_time = ?, description = ?, project_id = ?,
                task_id = ?, crm_company_id = ?, crm_contact_id = ?, billable = ?, service_id = ?,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ? AND status = 'open'",
    )
    .bind(&i.date)
    .bind(minutes)
    .bind(clean(&i.start_time))
    .bind(clean(&i.end_time))
    .bind(i.description.trim())
    .bind(i.project_id)
    .bind(i.task_id)
    .bind(i.crm_company_id)
    .bind(i.crm_contact_id)
    .bind(i.billable)
    .bind(i.service_id)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn delete_open_entry(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM entries WHERE id = ? AND status = 'open'").bind(id).execute(pool).await?.rows_affected() == 1)
}

/// Moves one person's entries in a period from one status to another.
pub async fn set_status(pool: &SqlitePool, user: i64, from: &str, to: &str, old: &str, new: &str, note: &str) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE entries SET status = ?, return_note = ?, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE user_id = ? AND date >= ? AND date <= ? AND status = ?",
    )
    .bind(new)
    .bind(note)
    .bind(user)
    .bind(from)
    .bind(to)
    .bind(old)
    .execute(pool)
    .await?
    .rows_affected())
}

/// People with entries in `status`, and the dates of those entries.
pub async fn dates_with_status(pool: &SqlitePool, status: &str) -> Result<Vec<(i64, String)>, sqlx::Error> {
    sqlx::query_as("SELECT DISTINCT user_id, date FROM entries WHERE status = ? ORDER BY date").bind(status).fetch_all(pool).await
}

// ---- Timer ----

pub async fn get_timer(pool: &SqlitePool, user: i64) -> Result<Option<Timer>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM timers WHERE user_id = ?").bind(user).fetch_optional(pool).await
}

/// Starts a timer; `false` if one is running already.
pub async fn start_timer(pool: &SqlitePool, user: i64, started_at: &str, t: &StartTimer) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO timers (user_id, started_at, description, project_id, task_id, billable, service_id)
         VALUES (?, ?, ?, ?, ?, ?, ?) ON CONFLICT(user_id) DO NOTHING",
    )
    .bind(user)
    .bind(started_at)
    .bind(t.description.trim())
    .bind(t.project_id)
    .bind(t.task_id)
    .bind(t.billable)
    .bind(t.service_id)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Removes and returns the running timer.
pub async fn take_timer(pool: &SqlitePool, user: i64) -> Result<Option<Timer>, sqlx::Error> {
    sqlx::query_as("DELETE FROM timers WHERE user_id = ? RETURNING *").bind(user).fetch_optional(pool).await
}

// ---- Settings ----

/// The app's switches, through the suite's key/value helper; keys
/// never saved read as `Settings::default()`.
pub async fn settings(pool: &SqlitePool) -> Result<Settings, sqlx::Error> {
    let saved = tiny_core::settings::Settings::load(pool).await?;
    let d = Settings::default();
    Ok(Settings {
        approval_required: saved.flag("approval_required", d.approval_required),
        rounding_minutes: saved.number("rounding_minutes", d.rounding_minutes),
        roster_for_everyone: saved.flag("roster_for_everyone", d.roster_for_everyone),
        roster_swaps: saved.flag("roster_swaps", d.roster_swaps),
    })
}

/// Saves the switches; logs a `settings.changed` audit event per
/// changed key.
pub async fn save_settings(pool: &SqlitePool, s: &Settings, by: &str) -> Result<(), sqlx::Error> {
    let values = [
        ("approval_required", s.approval_required.to_string()),
        ("rounding_minutes", s.rounding_minutes.to_string()),
        ("roster_for_everyone", s.roster_for_everyone.to_string()),
        ("roster_swaps", s.roster_swaps.to_string()),
    ];
    tiny_core::settings::save(pool, "time", &values, by).await?;
    Ok(())
}

// ---- Pay (step 2) ----

pub async fn pay_models(pool: &SqlitePool, user: i64) -> Result<Vec<PayModel>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM pay_models WHERE user_id = ? ORDER BY valid_from").bind(user).fetch_all(pool).await
}

/// Everyone's pay models (team page).
pub async fn all_pay_models(pool: &SqlitePool) -> Result<Vec<PayModel>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM pay_models ORDER BY user_id, valid_from").fetch_all(pool).await
}

pub async fn get_pay_model(pool: &SqlitePool, id: i64) -> Result<PayModel, sqlx::Error> {
    sqlx::query_as("SELECT * FROM pay_models WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn insert_pay_model(pool: &SqlitePool, m: &PayModelInput) -> Result<PayModel, sqlx::Error> {
    let fixed = m.kind == "fixed";
    sqlx::query(
        "INSERT INTO pay_models (user_id, valid_from, kind, currency, hourly_rate_cents, monthly_salary_cents,
                                 weekly_minutes, working_days, state, overtime_cap_minutes)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(user_id, valid_from) DO UPDATE SET kind = excluded.kind, currency = excluded.currency,
             hourly_rate_cents = excluded.hourly_rate_cents, monthly_salary_cents = excluded.monthly_salary_cents,
             weekly_minutes = excluded.weekly_minutes, working_days = excluded.working_days, state = excluded.state,
             overtime_cap_minutes = excluded.overtime_cap_minutes",
    )
    .bind(m.user_id)
    .bind(&m.valid_from)
    .bind(&m.kind)
    .bind(&m.currency)
    .bind(if fixed { None } else { m.hourly_rate_cents })
    .bind(if fixed { m.monthly_salary_cents } else { None })
    .bind(if fixed { m.weekly_minutes } else { None })
    .bind(&m.working_days)
    .bind(&m.state)
    .bind(if fixed { m.overtime_cap_minutes } else { None })
    .execute(pool)
    .await?;
    sqlx::query_as("SELECT * FROM pay_models WHERE user_id = ? AND valid_from = ?")
        .bind(m.user_id)
        .bind(&m.valid_from)
        .fetch_one(pool)
        .await
}

pub async fn delete_pay_model(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM pay_models WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn absences(pool: &SqlitePool, user: i64, from: &str, to: &str) -> Result<Vec<Absence>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM absences WHERE user_id = ? AND date >= ? AND date <= ? ORDER BY date")
        .bind(user)
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await
}

/// Who is away on which days: person, date, half day. Kind and note stay
/// where they are (ADR 94).
pub async fn away(pool: &SqlitePool, from: &str, to: &str) -> Result<Vec<(i64, String, bool)>, sqlx::Error> {
    sqlx::query_as("SELECT user_id, date, half_day FROM absences WHERE date BETWEEN ? AND ? ORDER BY date, user_id")
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await
}

pub async fn get_absence(pool: &SqlitePool, id: i64) -> Result<Absence, sqlx::Error> {
    sqlx::query_as("SELECT * FROM absences WHERE id = ?").bind(id).fetch_one(pool).await
}

/// Records an absence on a day (replacing one already there).
pub async fn put_absence(pool: &SqlitePool, user: i64, date: &str, kind: &str, half_day: bool, note: &str) -> Result<Absence, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO absences (user_id, date, kind, half_day, note) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(user_id, date) DO UPDATE SET kind = excluded.kind, half_day = excluded.half_day, note = excluded.note
         RETURNING *",
    )
    .bind(user)
    .bind(date)
    .bind(kind)
    .bind(half_day)
    .bind(note.trim())
    .fetch_one(pool)
    .await
}

pub async fn delete_absence(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM absences WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn overtime_bookings(pool: &SqlitePool, user: i64) -> Result<Vec<OvertimeBooking>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM overtime_bookings WHERE user_id = ? ORDER BY month DESC, id DESC").bind(user).fetch_all(pool).await
}

pub async fn get_overtime_booking(pool: &SqlitePool, id: i64) -> Result<OvertimeBooking, sqlx::Error> {
    sqlx::query_as("SELECT * FROM overtime_bookings WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn insert_overtime_booking(
    pool: &SqlitePool,
    user: i64,
    month: &str,
    minutes: i64,
    note: &str,
    by: &str,
) -> Result<OvertimeBooking, sqlx::Error> {
    sqlx::query_as("INSERT INTO overtime_bookings (user_id, month, minutes, note, created_by) VALUES (?, ?, ?, ?, ?) RETURNING *")
        .bind(user)
        .bind(month)
        .bind(minutes)
        .bind(note.trim())
        .bind(by)
        .fetch_one(pool)
        .await
}

pub async fn delete_overtime_booking(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM overtime_bookings WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn paid_out(pool: &SqlitePool, user: i64, month: &str) -> Result<i64, sqlx::Error> {
    let (m,): (i64,) = sqlx::query_as("SELECT COALESCE(SUM(minutes), 0) FROM overtime_bookings WHERE user_id = ? AND month = ?")
        .bind(user)
        .bind(month)
        .fetch_one(pool)
        .await?;
    Ok(m)
}

/// A closed month's statement (JSON) and who closed it when.
pub async fn closed_month(pool: &SqlitePool, user: i64, month: &str) -> Result<Option<(String, String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT statement, closed_by, closed_at FROM closed_months WHERE user_id = ? AND month = ?")
        .bind(user)
        .bind(month)
        .fetch_optional(pool)
        .await
}

/// The closed months of a person, newest first.
pub async fn closed_months(pool: &SqlitePool, user: i64) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT month FROM closed_months WHERE user_id = ? ORDER BY month DESC").bind(user).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// The latest closed month before `month`, with its statement.
pub async fn closed_before(pool: &SqlitePool, user: i64, month: &str) -> Result<Option<String>, sqlx::Error> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT statement FROM closed_months WHERE user_id = ? AND month < ? ORDER BY month DESC LIMIT 1")
            .bind(user)
            .bind(month)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|r| r.0))
}

pub async fn is_closed(pool: &SqlitePool, user: i64, date: &str) -> Result<bool, sqlx::Error> {
    let month = date.get(..7).unwrap_or(date);
    let row: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM closed_months WHERE user_id = ? AND month = ?").bind(user).bind(month).fetch_optional(pool).await?;
    Ok(row.is_some())
}

pub async fn close_month(pool: &SqlitePool, user: i64, month: &str, statement: &str, by: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO closed_months (user_id, month, statement, closed_by) VALUES (?, ?, ?, ?)")
        .bind(user)
        .bind(month)
        .bind(statement)
        .bind(by)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn reopen_month(pool: &SqlitePool, user: i64, month: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM closed_months WHERE user_id = ? AND month = ?").bind(user).bind(month).execute(pool).await?.rows_affected()
        == 1)
}

/// The users with any entries or pay models (team page, besides the
/// directory).
pub async fn known_users(pool: &SqlitePool) -> Result<Vec<i64>, sqlx::Error> {
    let rows: Vec<(i64,)> =
        sqlx::query_as("SELECT user_id FROM pay_models UNION SELECT user_id FROM entries ORDER BY 1").fetch_all(pool).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// Approved, billable entries not billed yet, in a period.
pub async fn unbilled(pool: &SqlitePool, from: Option<&str>, to: Option<&str>) -> Result<Vec<Entry>, sqlx::Error> {
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM entries WHERE status = 'approved' AND billable = 1 AND invoice_id IS NULL");
    if let Some(d) = from {
        qb.push(" AND date >= ").push_bind(d);
    }
    if let Some(d) = to {
        qb.push(" AND date <= ").push_bind(d);
    }
    qb.push(" ORDER BY date, COALESCE(start_time, ''), id");
    qb.build_query_as().fetch_all(pool).await
}

fn in_list(qb: &mut sqlx::QueryBuilder<sqlx::Sqlite>, ids: &[i64]) {
    qb.push(" (");
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(*id);
    }
    qb.push(")");
}

/// Marks entries billed on `invoice`, all or nothing: in one
/// transaction, every id must be approved, billable and unbilled, or
/// already billed on this invoice. `Ok(None)` when one isn't.
pub async fn mark_billed(pool: &SqlitePool, invoice: i64, ids: &[i64]) -> Result<Option<(i64, i64)>, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM entries WHERE id IN");
    in_list(&mut qb, ids);
    let found: Vec<Entry> = qb.build_query_as().fetch_all(&mut *tx).await?;
    let ok = found.len() == ids.len()
        && found.iter().all(|e| {
            (e.status == "approved" && e.billable && e.invoice_id.is_none()) || (e.status == "billed" && e.invoice_id == Some(invoice))
        });
    if !ok {
        return Ok(None);
    }
    let mut qb = sqlx::QueryBuilder::new("UPDATE entries SET status = 'billed', invoice_id = ");
    qb.push_bind(invoice).push(", updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE status = 'approved' AND id IN");
    in_list(&mut qb, ids);
    qb.build().execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some((found.len() as i64, found.iter().map(|e| e.minutes).sum())))
}

/// Gives an invoice's entries back (all, or only `ids`): billed →
/// approved, invoice cleared.
pub async fn unbill(pool: &SqlitePool, invoice: i64, ids: Option<&[i64]>) -> Result<(i64, i64), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM entries WHERE status = 'billed' AND invoice_id = ");
    qb.push_bind(invoice);
    if let Some(ids) = ids {
        qb.push(" AND id IN");
        in_list(&mut qb, ids);
    }
    let found: Vec<Entry> = qb.build_query_as().fetch_all(&mut *tx).await?;
    if !found.is_empty() {
        let ids: Vec<i64> = found.iter().map(|e| e.id).collect();
        let mut qb = sqlx::QueryBuilder::new(
            "UPDATE entries SET status = 'approved', invoice_id = NULL, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id IN",
        );
        in_list(&mut qb, &ids);
        qb.build().execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok((found.len() as i64, found.iter().map(|e| e.minutes).sum()))
}
