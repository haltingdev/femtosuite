//! SQL for tiny-mail's database.

use sqlx::{FromRow, SqlitePool};
use tiny_mail_api::{Domain, RecordCheck, Setup, STATUS_BROKEN, STATUS_CONNECTED, STATUS_SETUP};

#[derive(Debug, Clone, FromRow)]
pub struct DomainRow {
    pub id: i64,
    pub name: String,
    pub setup: String,
    pub version: i64,
    pub created_at: String,
    pub setup_at: String,
    pub checked_at: Option<String>,
    pub delivery: String,
    pub checks: String,
    pub connected_at: Option<String>,
    pub seen_ok: String,
    pub broken: String,
    pub broken_since: Option<String>,
    pub told: String,
}

/// A JSON column. We wrote it, so a default only stands in for one an
/// older version can't read.
fn json<T: serde::de::DeserializeOwned + Default>(s: &str) -> T {
    serde_json::from_str(s).unwrap_or_default()
}

pub fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

impl DomainRow {
    pub fn setup(&self) -> Setup {
        json(&self.setup)
    }

    pub fn checks(&self) -> Vec<RecordCheck> {
        json(&self.checks)
    }

    pub fn seen_ok(&self) -> Vec<String> {
        json(&self.seen_ok)
    }

    pub fn broken(&self) -> Vec<String> {
        json(&self.broken)
    }

    pub fn told(&self) -> Vec<String> {
        json(&self.told)
    }

    pub fn status(&self) -> &'static str {
        match (&self.connected_at, &self.broken_since) {
            (None, _) => STATUS_SETUP,
            (_, Some(_)) => STATUS_BROKEN,
            _ => STATUS_CONNECTED,
        }
    }

    pub fn into_domain(self) -> Domain {
        Domain {
            id: self.id,
            display_name: tiny_mail_core::domain::display(&self.name),
            setup: self.setup(),
            status: self.status().into(),
            checks: self.checks(),
            name: self.name,
            delivery: self.delivery,
            checked_at: self.checked_at,
            connected_at: self.connected_at,
            broken_since: self.broken_since,
            created_at: self.created_at,
        }
    }
}

pub async fn list(pool: &SqlitePool) -> Result<Vec<DomainRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM domains ORDER BY name").fetch_all(pool).await
}

pub async fn get(pool: &SqlitePool, id: i64) -> Result<Option<DomainRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM domains WHERE id = ?1").bind(id).fetch_optional(pool).await
}

/// `None` when the domain is there already.
pub async fn insert(pool: &SqlitePool, name: &str, setup: &Setup, now: &str, by: &str) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO domains (name, provider, setup, created_at, created_by, setup_at) VALUES (?1, ?2, ?3, ?4, ?5, ?4)
         ON CONFLICT (name) DO NOTHING RETURNING id",
    )
    .bind(name)
    .bind(&setup.provider)
    .bind(to_json(setup))
    .bind(now)
    .bind(by)
    .fetch_optional(pool)
    .await
}

/// A new setup starts over: what was right before says nothing about it.
pub async fn update_setup(pool: &SqlitePool, id: i64, setup: &Setup, now: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE domains SET provider = ?2, setup = ?3, setup_at = ?4, version = version + 1, checked_at = NULL, delivery = 'unknown',
         checks = '[]', connected_at = NULL, seen_ok = '[]', broken = '[]', broken_since = NULL, told = '[]' WHERE id = ?1",
    )
    .bind(id)
    .bind(&setup.provider)
    .bind(to_json(setup))
    .bind(now)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub async fn delete(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM domains WHERE id = ?1").bind(id).execute(pool).await?.rows_affected() > 0)
}

/// Store a check. Nothing happens when the setup changed meanwhile.
pub async fn save_check(pool: &SqlitePool, row: &DomainRow) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE domains SET checked_at = ?3, delivery = ?4, checks = ?5, connected_at = ?6, seen_ok = ?7, broken = ?8, broken_since = ?9,
         told = ?10 WHERE id = ?1 AND version = ?2",
    )
    .bind(row.id)
    .bind(row.version)
    .bind(&row.checked_at)
    .bind(&row.delivery)
    .bind(&row.checks)
    .bind(&row.connected_at)
    .bind(&row.seen_ok)
    .bind(&row.broken)
    .bind(&row.broken_since)
    .bind(&row.told)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

pub async fn set_told(pool: &SqlitePool, row: &DomainRow, told: &[String]) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE domains SET told = ?3 WHERE id = ?1 AND version = ?2")
        .bind(row.id)
        .bind(row.version)
        .bind(to_json(&told))
        .execute(pool)
        .await?;
    Ok(())
}
