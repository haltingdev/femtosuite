//! SQL for tiny-mail's database.

use sqlx::{FromRow, SqlitePool};
use tiny_mail_api::{Domain, RecordCheck, Setup, STATUS_BROKEN, STATUS_CONNECTED, STATUS_SETUP};
use tiny_mail_provisioner_client::api as contract;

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
    pub service: Option<String>,
}

/// Who has an address.
#[derive(Debug, Clone, FromRow)]
pub struct HolderRow {
    pub address: String,
    pub kind: String,
    pub user_id: Option<i64>,
    pub needs_password: bool,
    pub mailbox: String,
    pub given_at: String,
    pub given_by: String,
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

    /// What the service that creates addresses said last.
    pub fn service(&self) -> Option<contract::Domain> {
        serde_json::from_str(self.service.as_deref()?).ok()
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
            service: self.service().map(crate::addresses::service_view),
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

pub async fn by_name(pool: &SqlitePool, name: &str) -> Result<Option<DomainRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM domains WHERE name = ?1").bind(name).fetch_optional(pool).await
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

pub async fn set_service(pool: &SqlitePool, id: i64, answer: Option<&contract::Domain>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE domains SET service = ?2 WHERE id = ?1").bind(id).bind(answer.map(to_json)).execute(pool).await?;
    Ok(())
}

// ---- Addresses ----

pub async fn holders(pool: &SqlitePool) -> Result<Vec<HolderRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM holders ORDER BY address").fetch_all(pool).await
}

pub async fn holder(pool: &SqlitePool, address: &str) -> Result<Option<HolderRow>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM holders WHERE address = ?1").bind(address).fetch_optional(pool).await
}

/// Give an address to its new holder, whoever had it before.
pub async fn give(pool: &SqlitePool, h: &HolderRow) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT OR REPLACE INTO holders (address, kind, user_id, needs_password, mailbox, given_at, given_by) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )
    .bind(&h.address)
    .bind(&h.kind)
    .bind(h.user_id)
    .bind(h.needs_password)
    .bind(&h.mailbox)
    .bind(&h.given_at)
    .bind(&h.given_by)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn take_back(pool: &SqlitePool, address: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM holders WHERE address = ?1").bind(address).execute(pool).await?;
    Ok(())
}

pub async fn set_needs_password(pool: &SqlitePool, address: &str, needs: bool) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE holders SET needs_password = ?2 WHERE address = ?1").bind(address).bind(needs).execute(pool).await?;
    Ok(())
}

pub async fn set_mailbox(pool: &SqlitePool, address: &str, mailbox: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE holders SET mailbox = ?2 WHERE address = ?1").bind(address).bind(mailbox).execute(pool).await?;
    Ok(())
}

pub async fn was_told(pool: &SqlitePool, key: &str) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM told WHERE key = ?1").bind(key).fetch_one(pool).await? > 0)
}

pub async fn set_was_told(pool: &SqlitePool, key: &str, at: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR IGNORE INTO told (key, at) VALUES (?1, ?2)").bind(key).bind(at).execute(pool).await?;
    Ok(())
}
