//! Reverse interop: tiny-crm shows the buying history (orders +
//! invoices) from tiny-orders on contact detail pages.
//!
//! Mirror of `ProjectsLink`: loose id references stored on the other
//! app's side (`crm_contact_id` on orders), resolved at read time
//! through tiny-orders' REST API (via `tiny-orders-client`), with short
//! timeouts and graceful degradation — when tiny-orders is unreachable
//! or not deployed, the buying-history section is hidden (ADR 6/11).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_core::http::ApiError;
use tiny_orders_client::api::{InvoiceWithOrder, ListQuotesParams, OrderWithCustomer, QuoteView};
use tiny_orders_client::TinyOrdersClient;

/// How long an availability result is cached before re-checking.
const AVAILABILITY_TTL: Duration = Duration::from_secs(5);

/// Link to a tiny-orders server.
#[derive(Clone)]
pub struct OrdersLink {
    client: TinyOrdersClient,
    available: Arc<Mutex<Option<(Instant, bool)>>>,
}

impl OrdersLink {
    /// Create a link to the tiny-orders server at `base_url`.
    /// Uses a short timeout so a hung orders app degrades, not stalls.
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { client: TinyOrdersClient::with_timeout(base_url, Duration::from_secs(2)), available: Arc::new(Mutex::new(None)) }
    }

    /// Create a link configured from `TINY_ORDERS_URL`
    /// (default `http://127.0.0.1:3002`).
    pub fn from_env() -> Self {
        let mut link = Self::new(tiny_core::config::service_url("TINY_ORDERS_URL", "http://127.0.0.1:3002"));
        // Machine-to-machine inter-app calls authenticate with the
        // stack secret when auth is enabled (ADR 17).
        if let Some(secret) = tiny_core::config::stack_secret_from_env() {
            link.client = link.client.with_stack_secret(secret);
        }
        link
    }

    /// Whether tiny-orders is reachable right now (cached for a few
    /// seconds). Used by the web UI to hide the buying-history section
    /// when the app is down or not deployed.
    pub async fn is_available(&self) -> bool {
        if !tiny_core::features::on("orders") {
            return false;
        }
        if let Some((at, up)) = *self.available.lock().unwrap() {
            if at.elapsed() < AVAILABILITY_TTL {
                return up;
            }
        }
        let up = self.client.health().await.is_ok();
        *self.available.lock().unwrap() = Some((Instant::now(), up));
        up
    }

    /// Orders in tiny-orders linked to the given CRM contact.
    pub async fn orders_for_contact(&self, contact_id: i64) -> Result<Vec<OrderWithCustomer>, ApiError> {
        self.client.orders_for_contact(contact_id).await
    }

    /// Invoices in tiny-orders linked to the given CRM contact.
    pub async fn invoices_for_contact(&self, contact_id: i64) -> Result<Vec<InvoiceWithOrder>, ApiError> {
        self.client.invoices_for_contact(contact_id).await
    }

    /// Quotes in tiny-orders that belong to the given CRM deal.
    pub async fn quotes_for_deal(&self, deal_id: i64) -> Result<Vec<QuoteView>, ApiError> {
        self.client.list_quotes(&ListQuotesParams { crm_deal_id: Some(deal_id), ..Default::default() }).await
    }
}
