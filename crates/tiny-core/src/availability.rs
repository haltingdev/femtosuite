//! Cached availability checks for suite apps (ADRs 6 and 11).
//!
//! "Available" means: the app answers its `/api/v1/health` endpoint.
//! An app that is not deployed at all is simply unreachable, so the
//! same check covers both "temporarily down" and "not enabled" —
//! callers hide dependent UI either way.
//!
//! Results are cached per URL for a few seconds, so a down app costs
//! one fast failed check per cache window instead of a timeout per
//! call.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a check result is cached before re-checking.
const TTL: Duration = Duration::from_secs(5);

/// Timeout for a single check — a hung app must not stall the caller.
const TIMEOUT: Duration = Duration::from_secs(1);

fn cache() -> &'static Mutex<HashMap<String, (Instant, bool)>> {
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, bool)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(TIMEOUT).build().expect("reqwest client builds"))
}

/// Whether the app at `base_url` answers its health endpoint
/// (cached per URL for a few seconds).
pub async fn is_available(base_url: &str) -> bool {
    if let Some((at, up)) = cache().lock().unwrap().get(base_url).copied() {
        if at.elapsed() < TTL {
            return up;
        }
    }
    let up = check(base_url).await;
    cache().lock().unwrap().insert(base_url.to_string(), (Instant::now(), up));
    up
}

async fn check(base_url: &str) -> bool {
    let url = format!("{}/api/v1/health", base_url.trim_end_matches('/'));
    match client().get(&url).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}
