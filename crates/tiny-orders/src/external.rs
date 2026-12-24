//! Order ingestion from external sources (ADR 18).
//!
//! The external system is the source of truth for orders. There are
//! two ways orders arrive, both running the same pipeline
//! ([`ingest_orders`]): match customers against tiny-crm by email,
//! then upsert by `external_id` (new orders inserted, existing ones
//! updated, line items replaced). Orders are read-only locally.
//!
//! - **Fetch (pull)**: tiny-orders calls `GET {base_url}/orders` on a
//!   configured source (optionally with a bearer token). Triggered
//!   per source or for all enabled fetch sources at once.
//! - **Push**: the external system POSTs orders (single or batch) to
//!   `/api/v1/sources/{id}/ingest` with the source's ingest token as
//!   bearer credential. Only the token's hash is stored.
//!
//! Sources are configured in the database and managed via the web UI
//! and REST API — there is no env-var configuration (ADR 18).
//!
//! Customer matching: each order's `customer_email` is matched
//! against tiny-crm contacts (case-insensitive) and stored as a loose
//! `crm_contact_id`. When the CRM is unreachable, orders still
//! ingest — they just stay unlinked (ADR 5/6).

use std::collections::HashMap;

use sqlx::SqlitePool;
use tiny_core::error::{AppError, AppResult};
use tiny_core::http::ApiError;
use tiny_core::net::InternalHosts;
use tiny_orders_api::{ExternalOrder, SyncReport, ValidationError};

use crate::crm::CrmLink;
use crate::db::{self, OrderSourceRow};
use crate::i18n::tr_en;

/// Fetch all orders from a source's external API
/// (`GET {base_url}/orders`, optional bearer token).
pub async fn fetch_source_orders(source: &OrderSourceRow, hosts: InternalHosts) -> Result<Vec<ExternalOrder>, ApiError> {
    // The base URL is user-configured, so this request can be aimed at
    // internal services (server-side request forgery). Unless the
    // operator allows it, the host is resolved here, every address is
    // checked, and the client connects to exactly those addresses: a
    // public name that resolves to an internal address is refused, and
    // the name is not resolved a second time. Redirects are not
    // followed, pagination stays on the source's origin (so on this
    // host), and the response body is never echoed back to the caller
    // (only logged), so a source can't be used to read internal
    // endpoints through the sync report.
    let mut http = reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none());
    if !hosts.allowed() {
        let (host, port) = tiny_core::net::url_host_port(&source.base_url)
            .ok_or_else(|| ApiError::Transport(format!("'{}' is not an http(s) address", source.base_url)))?;
        let addrs = tiny_core::net::resolve_checked(&host, port, hosts).await.map_err(|e| ApiError::Transport(e.to_string()))?;
        // An IP literal is not looked up, so there is nothing to pin:
        // it was checked just now. A proxy from the environment would
        // do its own lookup of the name; the fetch goes direct.
        http = http.dns_resolver(std::sync::Arc::new(tiny_core::net::PinnedResolver::new(&host, addrs))).no_proxy();
    }
    let http = http.build().expect("build reqwest client");
    let first = format!("{}/orders", source.base_url);
    let origin = tiny_core::security::http_origin(&first);
    let mut url = first;
    let mut orders = Vec::new();
    for page in 1..=MAX_FETCH_PAGES {
        let (mut batch, next) = fetch_page(&http, source, &url).await?;
        orders.append(&mut batch);
        let Some(next) = next else { return Ok(orders) };
        // Only follow pages on the configured origin: a `Link` header
        // must not steer the fetch (and its bearer token) elsewhere.
        if origin.is_none() || tiny_core::security::http_origin(&next) != origin {
            tracing::warn!("source '{}' pointed pagination off its origin; stopped", source.name);
            return Err(ApiError::Decode("pagination left the source's origin".to_string()));
        }
        if page == MAX_FETCH_PAGES {
            tracing::warn!("source '{}' has more than {MAX_FETCH_PAGES} pages; stopped", source.name);
            return Err(ApiError::Decode(format!("more than {MAX_FETCH_PAGES} pages — narrow the source")));
        }
        url = next;
    }
    Ok(orders)
}

/// Upper bound for pages followed in one sync, so a misbehaving source
/// can't keep a sync running forever.
pub const MAX_FETCH_PAGES: usize = 100;

/// Fetch one page: its orders and the absolute URL of the next page,
/// from a `Link: <…>; rel="next"` header (RFC 8288), if any.
async fn fetch_page(http: &reqwest::Client, source: &OrderSourceRow, url: &str) -> Result<(Vec<ExternalOrder>, Option<String>), ApiError> {
    let mut req = http.get(url);
    if !source.fetch_token.is_empty() {
        req = req.bearer_auth(&source.fetch_token);
    }
    let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        tracing::warn!("source '{}' answered {status}: {}", source.name, body.chars().take(500).collect::<String>());
        return Err(ApiError::Status { status: status.as_u16(), body: String::new() });
    }
    let next = resp
        .headers()
        .get_all(reqwest::header::LINK)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(next_link)
        .and_then(|href| resp.url().join(&href).ok())
        .map(|u| u.to_string());
    let orders = resp.json::<Vec<ExternalOrder>>().await.map_err(|e| {
        tracing::warn!("source '{}' sent an unreadable response: {e}", source.name);
        ApiError::Decode("response is not a JSON array of orders".to_string())
    })?;
    Ok((orders, next))
}

/// The `rel="next"` target of a `Link` header value, if present.
pub fn next_link(header: &str) -> Option<String> {
    header.split(',').find_map(|part| {
        let mut pieces = part.split(';');
        let target = pieces.next()?.trim().strip_prefix('<')?.strip_suffix('>')?;
        let is_next = pieces.any(|param| {
            let Some((key, value)) = param.split_once('=') else { return false };
            key.trim().eq_ignore_ascii_case("rel")
                && value.trim().trim_matches('"').split_whitespace().any(|rel| rel.eq_ignore_ascii_case("next"))
        });
        is_next.then(|| target.to_string())
    })
}

/// The shared ingestion pipeline: match customers against tiny-crm by
/// email (one batched lookup, ADR 16/25), then upsert by `external_id`
/// on behalf of `source_id`. Invalid orders and orders owned by another
/// source are skipped and reported rather than aborting the run. If
/// the CRM is unreachable, existing contact links are kept (ADR 25).
pub async fn ingest_orders(pool: &SqlitePool, crm: &CrmLink, source_id: i64, external_orders: Vec<ExternalOrder>) -> AppResult<SyncReport> {
    let mut emails: Vec<String> = external_orders.iter().map(|o| o.customer_email.trim().to_lowercase()).collect();
    emails.sort();
    emails.dedup();
    // One batched lookup (ADR 25). If the CRM can't be asked, matches
    // are Unknown and existing links are kept rather than cleared.
    let matches: Option<HashMap<String, i64>> = match crm.find_contacts_by_emails(&emails).await {
        Ok(contacts) => {
            let mut map = HashMap::new();
            for c in contacts {
                // Lowest id wins when several contacts share an email.
                map.entry(c.email.trim().to_lowercase()).or_insert(c.id);
            }
            Some(map)
        }
        Err(e) => {
            tracing::warn!("tiny-crm unreachable during ingest, existing links kept: {e}");
            None
        }
    };

    let mut report = SyncReport { created: 0, updated: 0, errors: Vec::new() };
    for ext in &external_orders {
        if let Err(e) = ext.validate() {
            // SyncReport.errors is a machine-facing interface and stays
            // English (i18n plan step 5) — render explicitly via tr_en,
            // not Display (which is now the bare code).
            report.errors.push(format!("{}: {}", ext.external_id, tr_en().t_code(e.code, &e.args)));
            continue;
        }
        let email = ext.customer_email.trim().to_lowercase();
        let contact = match &matches {
            None => db::ContactMatch::Unknown,
            Some(map) => map.get(&email).map(|id| db::ContactMatch::Matched(*id)).unwrap_or(db::ContactMatch::NoMatch),
        };
        match db::upsert_order(pool, ext, contact, source_id).await {
            Ok(db::Upsert::Created(_)) => report.created += 1,
            Ok(db::Upsert::Updated(_)) => report.updated += 1,
            Ok(db::Upsert::Rejected(why)) => report.errors.push(why),
            Err(e) => report.errors.push(format!("{}: {e}", ext.external_id)),
        }
    }
    Ok(report)
}

/// A source's address must not be inside the server's own network
/// (unless the operator allows it): refused when saving, with a
/// message. The fetch checks again, on what the name resolves to then.
pub async fn check_address(input: &tiny_orders_api::OrderSourceInput, hosts: InternalHosts) -> Result<(), ValidationError> {
    let Some((host, _)) = tiny_core::net::url_host_port(input.base_url.trim()) else {
        return Ok(()); // empty (push only), or refused by `validate`
    };
    match tiny_core::net::check_at_save(&host, hosts).await {
        Ok(()) => Ok(()),
        Err(_) => Err(ValidationError::new("base-url-internal").arg("host", host)),
    }
}

/// A changed address must not carry the stored token along: it was
/// given for one server, and whoever may edit a source could otherwise
/// have it sent to any other. When the origin changes, the token has to
/// be entered again or cleared (ADR 68). An empty address is fine,
/// nothing is sent there; coming back from it counts as a change.
pub fn check_token_stays(source: &OrderSourceRow, input: &tiny_orders_api::OrderSourceInput) -> Result<(), ValidationError> {
    let address = input.base_url.trim();
    if input.fetch_token.is_some() || source.fetch_token.is_empty() || address.is_empty() {
        return Ok(());
    }
    let origin = tiny_core::security::http_origin(address);
    if origin.is_some() && origin == tiny_core::security::http_origin(&source.base_url) {
        return Ok(());
    }
    Err(ValidationError::new("fetch-token-other-server"))
}

/// Replace a source's ingest token (web and API; the caller checked the
/// capability).
pub async fn rotate_ingest_token(pool: &SqlitePool, id: i64, caller: &crate::CallerExt) -> AppResult<(OrderSourceRow, String)> {
    let rotated = db::rotate_ingest_token(pool, id).await?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    tracing::info!(target: "audit", log = "audit", event = "source.ingest_token_rotated", source_id = id, by = %by);
    Ok(rotated)
}

/// Fetch-sync one source: pull its orders, then run the shared
/// pipeline. Errors if the source is disabled or not fetch-capable.
pub async fn sync_source(pool: &SqlitePool, crm: &CrmLink, hosts: InternalHosts, source: &OrderSourceRow) -> AppResult<SyncReport> {
    if !source.enabled {
        return Err(AppError::bad_request(format!("source '{}' is disabled", source.name)));
    }
    if !source.can_fetch() {
        return Err(AppError::bad_request(format!("source '{}' is push-only (mode {})", source.name, source.mode)));
    }
    let orders = fetch_source_orders(source, hosts)
        .await
        .map_err(|e| AppError::bad_request(format!("source '{}' unreachable: {e}", source.name)))?;
    ingest_orders(pool, crm, source.id, orders).await
}

/// Sync all enabled fetch-capable sources, aggregating the reports.
/// A failing source is reported in `errors` (prefixed with its name)
/// and does not abort the others.
pub async fn sync_all(pool: &SqlitePool, crm: &CrmLink, hosts: InternalHosts) -> AppResult<SyncReport> {
    let sources = db::list_sources(pool).await?.into_iter().filter(|s| s.enabled && s.can_fetch()).collect::<Vec<_>>();
    if sources.is_empty() {
        return Err(AppError::bad_request("no fetch sources configured — add one on the Sources page"));
    }
    let mut total = SyncReport { created: 0, updated: 0, errors: Vec::new() };
    for source in &sources {
        match sync_source(pool, crm, hosts, source).await {
            Ok(report) => {
                total.created += report.created;
                total.updated += report.updated;
                total.errors.extend(report.errors.into_iter().map(|e| format!("{}: {e}", source.name)));
            }
            Err(e) => total.errors.push(format!("{}: {e}", source.name)),
        }
    }
    Ok(total)
}

/// Push-ingest orders for a source (the external system called the
/// ingest endpoint). Errors if the source is disabled or not
/// push-capable; the ingest token check happens in the API handler.
pub async fn ingest_for_source(
    pool: &SqlitePool,
    crm: &CrmLink,
    source: &OrderSourceRow,
    orders: Vec<ExternalOrder>,
) -> AppResult<SyncReport> {
    if !source.enabled {
        return Err(AppError::bad_request(format!("source '{}' is disabled", source.name)));
    }
    if !source.can_push() {
        return Err(AppError::bad_request(format!("source '{}' is fetch-only (mode {})", source.name, source.mode)));
    }
    ingest_orders(pool, crm, source.id, orders).await
}

#[cfg(test)]
mod tests {
    use super::next_link;

    #[test]
    fn parses_link_headers() {
        assert_eq!(
            next_link(r#"<https://shop.example/orders?page=2>; rel="next", <https://shop.example/orders?page=9>; rel="last""#),
            Some("https://shop.example/orders?page=2".to_string())
        );
        assert_eq!(next_link(r#"</orders?page=3>; rel=next"#), Some("/orders?page=3".to_string()));
        assert_eq!(next_link(r#"<a>; rel="prev next""#), Some("a".to_string()));
        assert_eq!(next_link(r#"<https://x/orders?page=1>; rel="prev""#), None);
        assert_eq!(next_link("garbage"), None);
    }
}
