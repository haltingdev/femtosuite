//! App settings as key/value pairs (plan settings.md, step 1).
//!
//! For an app's scalar switches (on/off, a number, a short text).
//! Settings with structure of their own (seller details, ticket
//! categories, mailboxes) keep their own tables.
//!
//! The app's migration creates the table:
//!
//! ```sql
//! CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
//! ```
//!
//! Defaults live in code: a key that was never saved is not in the
//! table, and [`Settings`]' getters fall back to the default the caller
//! passes. Saving writes only the keys whose value changed and logs one
//! `settings.changed` audit event per changed key, with the app, the
//! key, the old and the new value and who changed it.

use std::collections::BTreeMap;

use sqlx::SqlitePool;

/// The saved settings of one app, read once per request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    values: BTreeMap<String, String>,
}

impl Settings {
    /// Every saved key of the app.
    pub async fn load(pool: &SqlitePool) -> Result<Self, sqlx::Error> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings").fetch_all(pool).await?;
        Ok(Self { values: rows.into_iter().collect() })
    }

    /// The saved text, or `None` if the key was never saved.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn text(&self, key: &str, default: &str) -> String {
        self.get(key).unwrap_or(default).to_string()
    }

    /// `true`/`false`; anything else reads as the default.
    pub fn flag(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some("true") => true,
            Some("false") => false,
            _ => default,
        }
    }

    /// A whole number; unparsable values read as the default.
    pub fn number(&self, key: &str, default: i64) -> i64 {
        self.get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
    }
}

/// One saved change, as the audit event records it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub key: String,
    /// `None`: the key had never been saved.
    pub old: Option<String>,
    pub new: String,
}

/// Saves `values` for `app` in one transaction. Keys whose value is
/// unchanged are left alone. Returns what changed; each change is also
/// logged as a `settings.changed` audit event.
pub async fn save(pool: &SqlitePool, app: &str, values: &[(&str, String)], by: &str) -> Result<Vec<Change>, sqlx::Error> {
    let mut tx = crate::db::begin_write(pool).await?;
    let mut changes = Vec::new();
    for (key, new) in values {
        let old: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?").bind(key).fetch_optional(&mut *tx).await?;
        if old.as_deref() == Some(new.as_str()) {
            continue;
        }
        sqlx::query("INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value")
            .bind(key)
            .bind(new)
            .execute(&mut *tx)
            .await?;
        changes.push(Change { key: key.to_string(), old, new: new.clone() });
    }
    tx.commit().await?;
    for c in &changes {
        tracing::info!(target: "audit", log = "audit", event = "settings.changed", app, key = %c.key, old = ?c.old, new = %c.new, by);
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)").execute(&pool).await.unwrap();
        pool
    }

    #[tokio::test]
    async fn unsaved_keys_read_as_their_default() {
        let s = Settings::load(&pool().await).await.unwrap();
        assert!(s.flag("approval_required", true));
        assert_eq!(s.number("rounding_minutes", 15), 15);
        assert_eq!(s.text("greeting", "hi"), "hi");
        assert_eq!(s.get("greeting"), None);
    }

    #[tokio::test]
    async fn save_writes_and_reports_only_changes() {
        let pool = pool().await;
        let first =
            save(&pool, "time", &[("approval_required", "false".into()), ("rounding_minutes", "15".into())], "admin").await.unwrap();
        assert_eq!(first.len(), 2);
        assert_eq!(first[0], Change { key: "approval_required".into(), old: None, new: "false".into() });

        let second =
            save(&pool, "time", &[("approval_required", "false".into()), ("rounding_minutes", "30".into())], "admin").await.unwrap();
        assert_eq!(second, vec![Change { key: "rounding_minutes".into(), old: Some("15".into()), new: "30".into() }]);

        let s = Settings::load(&pool).await.unwrap();
        assert!(!s.flag("approval_required", true));
        assert_eq!(s.number("rounding_minutes", 0), 30);
    }

    #[tokio::test]
    async fn malformed_values_fall_back_to_the_default() {
        let pool = pool().await;
        save(&pool, "time", &[("rounding_minutes", "soon".into()), ("approval_required", "yes".into())], "admin").await.unwrap();
        let s = Settings::load(&pool).await.unwrap();
        assert_eq!(s.number("rounding_minutes", 15), 15);
        assert!(s.flag("approval_required", true));
    }
}
