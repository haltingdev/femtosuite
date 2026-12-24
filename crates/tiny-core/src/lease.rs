//! Leases for background jobs (ADR 70): of several processes on one
//! database, such as the old and the new release during an update, only
//! the one holding the job's lease runs it.
//!
//! A lease is a row in the app's `job_leases` table (each app that has
//! such a job creates it in a migration):
//!
//! ```sql
//! CREATE TABLE job_leases (
//!     name       TEXT PRIMARY KEY,
//!     holder     TEXT NOT NULL,
//!     expires_at TEXT NOT NULL
//! );
//! ```
//!
//! It is renewed while the job runs and removed at its end. After a
//! crash it expires within [`TTL_SECS`]. It keeps work from being done
//! twice; it is no lock for correctness: a process that was suspended
//! for longer than that carries on next to the new holder, so a job must
//! stay safe to run twice.
//!
//! A process that shuts down gives back what it holds
//! ([`release_all`], called by [`crate::serve`]), so the next release
//! needn't wait for the leases of the old one to expire.

use sqlx::SqlitePool;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// How long a lease lasts without being renewed.
pub const TTL_SECS: u64 = 60;

/// A held lease. Call [`release`](Lease::release) at the end; dropped
/// without it (a panic, a cancelled task) it runs out by itself.
pub struct Lease {
    pool: SqlitePool,
    name: String,
    holder: String,
    renewal: tokio::task::JoinHandle<()>,
}

/// A lease this process holds, for [`release_all`].
struct Held {
    pool: SqlitePool,
    name: String,
    holder: String,
    renewal: tokio::task::AbortHandle,
}

static HELD: Mutex<Vec<Held>> = Mutex::new(Vec::new());
/// Set by [`release_all`]: the process is about to exit.
static CLOSED: AtomicBool = AtomicBool::new(false);

fn held() -> std::sync::MutexGuard<'static, Vec<Held>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

fn forget(holder: &str) {
    held().retain(|h| h.holder != holder);
}

/// Give back every lease this process holds and take no new one: the
/// last step of a shutdown. The jobs that held them end with the
/// process; they are safe to cut (see the module docs).
pub async fn release_all() {
    CLOSED.store(true, Ordering::SeqCst);
    let all = std::mem::take(&mut *held());
    for h in all {
        h.renewal.abort();
        match tokio::time::timeout(Duration::from_secs(2), row(&h.name, &h.holder).release(&h.pool)).await {
            Ok(Ok(_)) => tracing::info!(lease = %h.name, "gave the job's lease back at shutdown"),
            Ok(Err(e)) => tracing::warn!(lease = %h.name, "releasing the lease failed, it expires by itself: {e}"),
            Err(_) => tracing::warn!(lease = %h.name, "releasing the lease took too long, it expires by itself"),
        }
    }
}

/// Take the lease `name`, or `None` while another holder has it (or
/// this process is shutting down).
pub async fn acquire(pool: &SqlitePool, name: &str) -> Result<Option<Lease>, sqlx::Error> {
    if CLOSED.load(Ordering::SeqCst) {
        return Ok(None);
    }
    let holder = crate::web::random_token();
    if !take(pool, name, &holder).await? {
        return Ok(None);
    }
    let renewal = tokio::spawn({
        let (pool, name, holder) = (pool.clone(), name.to_string(), holder.clone());
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(TTL_SECS / 4)).await;
                match take(&pool, &name, &holder).await {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::warn!(lease = %name, "another process took over this job's lease");
                        return;
                    }
                    Err(e) => tracing::warn!(lease = %name, "renewing the lease failed: {e}"),
                }
            }
        }
    });
    held().push(Held { pool: pool.clone(), name: name.to_string(), holder: holder.clone(), renewal: renewal.abort_handle() });
    Ok(Some(Lease { pool: pool.clone(), name: name.to_string(), holder, renewal }))
}

/// The lease row `name` as `holder`, for fundament's SQL.
fn row(name: &str, holder: &str) -> fundament_db::scheduler::Lease {
    fundament_db::scheduler::Lease::new("job_leases", name, holder, Duration::from_secs(TTL_SECS))
}

/// Take or renew: one statement, so two processes can't both succeed.
/// The statement is fundament's (`fundament_db::scheduler::Lease`): it
/// takes the row when it is free, ours, or expired.
async fn take(pool: &SqlitePool, name: &str, holder: &str) -> Result<bool, sqlx::Error> {
    row(name, holder).acquire(pool).await
}

impl Lease {
    /// Give the lease back, so the next run needn't wait for it to
    /// expire.
    pub async fn release(self) {
        self.renewal.abort();
        forget(&self.holder);
        let done = row(&self.name, &self.holder).release(&self.pool).await;
        if let Err(e) = done {
            tracing::warn!(lease = %self.name, "releasing the lease failed, it expires by itself: {e}");
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.renewal.abort();
        forget(&self.holder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        // One connection: every connection to `:memory:` is its own database.
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::query("CREATE TABLE job_leases (name TEXT PRIMARY KEY, holder TEXT NOT NULL, expires_at TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    #[tokio::test]
    async fn one_holder_at_a_time() {
        let pool = pool().await;
        let first = acquire(&pool, "job").await.unwrap().expect("free");
        assert!(acquire(&pool, "job").await.unwrap().is_none());
        assert!(acquire(&pool, "other").await.unwrap().is_some(), "leases are per job");
        assert!(take(&pool, "job", &first.holder).await.unwrap(), "the holder renews");
        first.release().await;
        assert!(acquire(&pool, "job").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn an_expired_lease_is_taken_over() {
        let pool = pool().await;
        let crashed = acquire(&pool, "job").await.unwrap().unwrap();
        sqlx::query("UPDATE job_leases SET expires_at = '2020-01-01T00:00:00.000Z'").execute(&pool).await.unwrap();
        let next = acquire(&pool, "job").await.unwrap().expect("expired");
        // The first one neither gets it back nor takes it away.
        assert!(!take(&pool, "job", &crashed.holder).await.unwrap());
        crashed.release().await;
        assert!(acquire(&pool, "job").await.unwrap().is_none());
        next.release().await;
    }
}
