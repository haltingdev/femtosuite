//! Database setup shared by all suite apps (SQLite via sqlx).
//!
//! Each app owns its migrations and passes its migrator in, so this
//! crate stays app-agnostic:
//!
//! ```ignore
//! let pool = tiny_core::db::init_pool("sqlite:app.db", sqlx::migrate!()).await?;
//! ```
//! (`sqlx::migrate!` resolves relative to the *calling* crate, which is
//! why the migrator is passed in rather than created here.)

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::SqlitePool;
use std::str::FromStr;

/// How long a statement waits for another connection's write lock.
pub const BUSY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Open (creating if needed) a SQLite pool and run the app's migrations.
///
/// Migrations the database has but this binary doesn't know are
/// ignored: during a release the old and the new version run side by
/// side on the same files, and a rollback starts the old version against
/// the newer database. That is safe because migrations only add
/// (tables, columns with defaults, indexes); removing something takes a
/// second release, after nothing reads it (plan instance-readiness.md).
/// A migration this binary knows but with different contents still
/// fails, as before.
///
/// The database runs in WAL mode with a busy timeout: readers don't
/// block the writer (or each other), and a second writer (another
/// request, a background job, the other version during a release)
/// waits for the lock instead of failing with "database is locked".
/// WAL is a property of the database file and stays once set; an
/// in-memory database keeps its own journal mode.
///
/// The migrator runs through `fundament_db::sqlx_migrations::run`, which
/// is where "ignore what only a newer version knows" is set.
pub async fn init_pool(db_url: &str, migrator: Migrator) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::from_str(db_url)?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(BUSY_TIMEOUT);
    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;
    fundament_db::sqlx_migrations::run(&pool, migrator).await?;
    Ok(pool)
}

/// Start a transaction that writes. It takes the write lock at once
/// (`BEGIN IMMEDIATE`), waiting up to the busy timeout for another
/// writer. A plain `pool.begin()` takes it at the first write; in WAL
/// mode a transaction that has read by then and finds another
/// connection has written since fails with `SQLITE_BUSY_SNAPSHOT`,
/// without waiting. Every "read, check, then write" transaction in the
/// suite starts here.
pub async fn begin_write(pool: &SqlitePool) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>, sqlx::Error> {
    pool.begin_with("BEGIN IMMEDIATE").await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("tiny-core-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (f, sql) in files {
            std::fs::write(d.join(f), sql).unwrap();
        }
        d
    }

    #[tokio::test]
    async fn an_older_binary_starts_against_a_newer_database() {
        let one = ("0001_init.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY);");
        let two = ("0002_more.sql", "ALTER TABLE things ADD COLUMN name TEXT NOT NULL DEFAULT '';");
        let old = dir("old", &[one]);
        let new = dir("new", &[one, two]);
        let db = std::env::temp_dir().join(format!("tiny-core-migrate-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let url = format!("sqlite:{}", db.display());

        // The new release migrates; the old one still starts (rollback).
        init_pool(&url, Migrator::new(new.as_path()).await.unwrap()).await.unwrap().close().await;
        let pool = init_pool(&url, Migrator::new(old.as_path()).await.unwrap()).await.expect("old binary starts");
        sqlx::query("INSERT INTO things (id) VALUES (1)").execute(&pool).await.unwrap();
        pool.close().await;

        // A changed migration the binary knows is still refused.
        let changed = dir("changed", &[("0001_init.sql", "CREATE TABLE other (id INTEGER PRIMARY KEY);")]);
        assert!(init_pool(&url, Migrator::new(changed.as_path()).await.unwrap()).await.is_err());

        for d in [old, new, changed] {
            let _ = std::fs::remove_dir_all(d);
        }
        let _ = std::fs::remove_file(&db);
    }

    /// Every connection of the pool is in WAL mode with the busy
    /// timeout, and a writer waits for another writer.
    #[tokio::test]
    async fn the_pool_uses_wal_and_waits_for_locks() {
        let one = ("0001_init.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY);");
        let migrations = dir("wal", &[one]);
        let db = std::env::temp_dir().join(format!("tiny-core-wal-{}.db", std::process::id()));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
        }
        let url = format!("sqlite:{}", db.display());
        let pool = init_pool(&url, Migrator::new(migrations.as_path()).await.unwrap()).await.unwrap();

        let mut a = pool.acquire().await.unwrap();
        let mut b = pool.acquire().await.unwrap();
        for conn in [&mut a, &mut b] {
            let mode: String = sqlx::query_scalar("PRAGMA journal_mode").fetch_one(&mut **conn).await.unwrap();
            let timeout: i64 = sqlx::query_scalar("PRAGMA busy_timeout").fetch_one(&mut **conn).await.unwrap();
            let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys").fetch_one(&mut **conn).await.unwrap();
            assert_eq!((mode.as_str(), timeout, foreign_keys), ("wal", BUSY_TIMEOUT.as_millis() as i64, 1));
        }

        // One connection holds the write lock; the other can still read,
        // and its write goes through once the lock is free.
        sqlx::query("BEGIN IMMEDIATE").execute(&mut *a).await.unwrap();
        sqlx::query("INSERT INTO things (id) VALUES (1)").execute(&mut *a).await.unwrap();
        let seen: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM things").fetch_one(&mut *b).await.unwrap();
        assert_eq!(seen, 0, "a reader isn't blocked by the writer");
        let waiting = tokio::spawn(async move { sqlx::query("INSERT INTO things (id) VALUES (2)").execute(&mut *b).await.map(|_| ()) });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        sqlx::query("COMMIT").execute(&mut *a).await.unwrap();
        waiting.await.unwrap().expect("the second writer waited for the lock");
        drop(a);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM things").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 2);

        // Transactions that read and then write, many at once: each
        // takes the write lock at its start, so none fails on a stale
        // snapshot (SQLITE_BUSY_SNAPSHOT with a plain BEGIN).
        let bump = |pool: SqlitePool| async move {
            let mut tx = begin_write(&pool).await?;
            let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM things").fetch_one(&mut *tx).await?;
            tokio::task::yield_now().await;
            sqlx::query("INSERT INTO things (id) VALUES (?)").bind(n + 1).execute(&mut *tx).await?;
            tx.commit().await
        };
        let writers: Vec<_> = (0..8).map(|_| tokio::spawn(bump(pool.clone()))).collect();
        for w in writers {
            w.await.unwrap().expect("read-then-write transactions queue up");
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM things").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 10);

        // In-memory databases (tests) still open.
        let memory = init_pool("sqlite::memory:", Migrator::new(migrations.as_path()).await.unwrap()).await.unwrap();
        sqlx::query("INSERT INTO things (id) VALUES (1)").execute(&memory).await.unwrap();

        pool.close().await;
        let _ = std::fs::remove_dir_all(migrations);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", db.display()));
        }
    }
}
