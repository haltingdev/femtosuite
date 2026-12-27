//! Who sees which file (ADR 37, ADR 62).
//!
//! - A file in a folder is visible exactly when its folder is: the
//!   shared tree rule from `tiny_core::access`, over `folders` and
//!   `folder_groups` (top-level files: members only).
//! - A file uploaded to a record (`attachment_only`) is visible to the
//!   members who may read one of its records. Only the record's app
//!   knows that, so [`Records`] asks it, as the signed-in user. If the
//!   app can't be asked, the answer is no.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, StatusCode};
use futures::StreamExt;
use sqlx::{SqliteConnection, SqlitePool};
use tiny_auth_client::Caller;
pub use tiny_core::access::Tree;
use tiny_core::access::Viewer;
use tiny_files_api::Target;

/// The folder tree and its grants.
pub async fn load(pool: &SqlitePool) -> Result<Tree, sqlx::Error> {
    load_on(&mut *pool.acquire().await?).await
}

/// [`load`] inside a transaction.
pub async fn load_on(conn: &mut SqliteConnection) -> Result<Tree, sqlx::Error> {
    let rows: Vec<(i64, Option<i64>)> = sqlx::query_as("SELECT id, parent_id FROM folders").fetch_all(&mut *conn).await?;
    let grants: Vec<(i64, i64)> = sqlx::query_as("SELECT folder_id, group_id FROM folder_groups").fetch_all(conn).await?;
    Ok(Tree::new(rows, grants))
}

/// Who is reading: their folder access, and for a signed-in user what
/// it takes to ask another app on their behalf.
#[derive(Clone)]
pub struct Reader {
    pub viewer: Viewer,
    /// User id and session token.
    user: Option<(i64, String)>,
}

impl Reader {
    /// `None` as the caller sees nothing (fail closed).
    pub fn new(caller: Option<&Caller>, headers: &HeaderMap) -> Self {
        let user = match caller {
            Some(Caller::User(u)) => request_token(headers).map(|t| (u.id, t)),
            _ => None,
        };
        Self { viewer: caller.map(Caller::viewer).unwrap_or(Viewer::Guest { groups: Vec::new() }), user }
    }
}

/// The token the auth middleware resolved the caller from. The order
/// (bearer, then cookie) must be the middleware's: a request carrying
/// two different tokens must not be one user here and another there.
fn request_token(headers: &HeaderMap) -> Option<String> {
    tiny_core::web::bearer_token(headers).or_else(|| tiny_core::web::cookie_value(headers, tiny_core::web::SESSION_COOKIE))
}

/// The record's app is down or gave no usable answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unavailable;

/// How long "may read it" is remembered per user and record. A "no" is
/// never remembered, so new access works at once.
const REMEMBER: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(2);
/// Records asked about at the same time (the trash).
const PARALLEL: usize = 8;

/// Asks the other apps whether a user may read a record.
#[derive(Clone)]
pub struct Records {
    http: reqwest::Client,
    /// App id to base URL; an app not in here has its `TINY_<ID>_URL`.
    urls: HashMap<String, String>,
    seen: Arc<Mutex<HashMap<(i64, Target), Instant>>>,
}

impl Default for Records {
    fn default() -> Self {
        // No redirects: a redirect to a login page is not a "yes".
        let http =
            reqwest::Client::builder().timeout(TIMEOUT).redirect(reqwest::redirect::Policy::none()).build().expect("reqwest client builds");
        Self { http, urls: HashMap::new(), seen: Arc::default() }
    }
}

impl Records {
    /// Use this base URL for an app (tests).
    pub fn with_app(mut self, app: &str, url: &str) -> Self {
        self.urls.insert(app.to_string(), url.trim_end_matches('/').to_string());
        self
    }

    fn base_url(&self, app: &str) -> Option<String> {
        self.urls.get(app).cloned().or_else(|| tiny_core::config::suite_apps().into_iter().find(|a| a.id == app).map(|a| a.url))
    }

    /// Whether `reader` may read the record. Admins, other apps and dev
    /// mode may read everything (ADR 37), also records that are gone;
    /// guests have no attachments (ADR 45).
    pub async fn sees(&self, reader: &Reader, target: &Target) -> Result<bool, Unavailable> {
        match reader.viewer {
            Viewer::All => return Ok(true),
            Viewer::Guest { .. } => return Ok(false),
            Viewer::Member { .. } => {}
        }
        let Some((user, token)) = &reader.user else {
            return Ok(false);
        };
        let key = (*user, target.clone());
        if self.seen.lock().unwrap().get(&key).is_some_and(|at| at.elapsed() < REMEMBER) {
            return Ok(true);
        }
        // Nobody can read a record of an app or an area the org doesn't use
        // (ADR 97).
        if !tiny_core::features::record_on(&target.app, &target.kind) {
            return Ok(false);
        }
        let (Some(base), Some(path)) = (self.base_url(&target.app), record_api_path(target)) else {
            return Ok(false);
        };
        // Cached for a few seconds, so an app that is down costs one
        // failed check and not a timeout per record.
        if !tiny_core::availability::is_available(&base).await {
            return Err(Unavailable);
        }
        let status = match self.http.get(format!("{base}{path}")).bearer_auth(token).send().await {
            Ok(r) => r.status(),
            Err(e) => {
                tracing::warn!("asking {} about {target}: {e}", target.app);
                return Err(Unavailable);
            }
        };
        match status {
            s if s.is_success() => {
                let mut seen = self.seen.lock().unwrap();
                if seen.len() >= 10_000 {
                    seen.retain(|_, at| at.elapsed() < REMEMBER);
                }
                seen.insert(key, Instant::now());
                Ok(true)
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND => Ok(false),
            s => {
                tracing::warn!("asking {} about {target}: HTTP {s}", target.app);
                Err(Unavailable)
            }
        }
    }

    /// Whether `reader` may read at least one of the records.
    /// Unavailable only when no app said yes and one couldn't be asked.
    pub async fn sees_any(&self, reader: &Reader, targets: &[Target]) -> Result<bool, Unavailable> {
        // Without a record left, only those who see everything.
        if reader.viewer == Viewer::All {
            return Ok(true);
        }
        let mut answer = Ok(false);
        for t in targets {
            match self.sees(reader, t).await {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(e) => answer = Err(e),
            }
        }
        answer
    }

    /// The records of `targets` that `reader` may read; those whose app
    /// can't be asked are left out.
    pub async fn visible(&self, reader: &Reader, targets: HashSet<Target>) -> HashSet<Target> {
        futures::stream::iter(targets)
            .map(|t| async move { (self.sees(reader, &t).await == Ok(true)).then_some(t) })
            .buffer_unordered(PARALLEL)
            .filter_map(std::future::ready)
            .collect()
            .await
    }
}

/// Where the record's app serves it: a read there applies that app's
/// own access rule (hidden records are 404).
fn record_api_path(t: &Target) -> Option<String> {
    let list = match (t.app.as_str(), t.kind.as_str()) {
        ("crm", "contact") => "contacts",
        ("crm", "company") => "companies",
        ("crm", "deal") => "deals",
        ("crm", "ticket") => "tickets",
        ("projects", "project") => "projects",
        ("projects", "task") => "tasks",
        ("orders", "order") => "orders",
        ("orders", "invoice") => "invoices",
        ("orders", "quote") => "quotes",
        ("wiki", "page") => "pages",
        ("books", "receipt") => "receipts",
        _ => return None,
    };
    Some(format!("/api/v1/{list}/{}", t.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A kind without a path would hide its files from every member.
    #[test]
    fn every_attachable_kind_can_be_asked_about() {
        for (app, kinds) in tiny_files_api::ATTACH_KINDS {
            for kind in *kinds {
                assert!(record_api_path(&Target::new(app, kind, 1)).is_some(), "{app}:{kind}");
            }
        }
    }

    #[test]
    fn the_token_is_the_one_the_middleware_uses() {
        let mut h = HeaderMap::new();
        h.insert("cookie", "tiny_session=from-cookie".parse().unwrap());
        assert_eq!(request_token(&h).as_deref(), Some("from-cookie"));
        h.insert("authorization", "Bearer from-bearer".parse().unwrap());
        assert_eq!(request_token(&h).as_deref(), Some("from-bearer"));
    }
}
