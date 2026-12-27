//! MCP server (Model Context Protocol) exposing tiny-orders as tools
//! for AI assistants. Mounted at `/mcp` with the streamable HTTP transport.
//!
//! Per ADR 10 the MCP surface is read/create plus the sync trigger.
//! Invoices: list, read with lines, and create drafts (ADR 39); quotes
//! the same (ADR 64); billing runs: preview only (plan
//! customer-billing.md step 6). Issuing, sending, recording a customer's
//! answer and running stay with people.

use axum::http::request::Parts;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use sqlx::SqlitePool;

use crate::crm::{enrich_invoices, enrich_orders, CrmLink};
use crate::i18n::tr_en;
use crate::{db, external};
use tiny_orders_api::*;

#[derive(Clone)]
pub struct OrdersMcp {
    pool: SqlitePool,
    crm: CrmLink,
    auth: tiny_auth_client::AuthClient,
    internal_hosts: tiny_core::net::InternalHosts,
}

#[tool_router]
impl OrdersMcp {
    pub fn new(pool: SqlitePool, crm: CrmLink, auth: tiny_auth_client::AuthClient, internal_hosts: tiny_core::net::InternalHosts) -> Self {
        Self { pool, crm, auth, internal_hosts }
    }

    fn state(&self) -> crate::AppState {
        crate::AppState {
            pool: self.pool.clone(),
            crm: self.crm.clone(),
            auth: self.auth.clone(),
            internal_hosts: self.internal_hosts,
            books_url: crate::books_url_from_env(),
        }
    }

    #[tool(
        description = "List orders synced from the external orders API, optionally filtered by status (pending, completed, refunded, cancelled) or crm_contact_id. Includes resolved CRM customer names and invoice summary"
    )]
    async fn list_orders(&self, Parameters(params): Parameters<ListOrdersParams>) -> Result<Json<Vec<OrderWithCustomer>>, ErrorData> {
        params.validate().map_err(invalid_code)?;
        let orders = db::list_orders(&self.pool, &params).await.map_err(map_err)?;
        Ok(Json(enrich_orders(&self.pool, &self.crm, orders).await))
    }

    #[tool(description = "Read one order with its line items, resolved customer name and invoice summary")]
    async fn get_order(&self, Parameters(params): Parameters<OrderIdParam>) -> Result<Json<OrderWithLines>, ErrorData> {
        let order = db::get_order(&self.pool, params.order_id).await.map_err(map_err)?;
        let lines = db::list_lines(&self.pool, params.order_id).await.map_err(map_err)?;
        let enriched = enrich_orders(&self.pool, &self.crm, vec![order]).await.into_iter().next().expect("one order");
        Ok(Json(OrderWithLines { order: enriched, lines }))
    }

    #[tool(
        description = "Sync orders from all enabled fetch sources (GET {base_url}/orders per source; upsert by external_id, match customers to tiny-crm contacts by email). Sources are configured in the web UI at /sources. Returns created/updated counts and per-source/per-order errors"
    )]
    async fn sync_orders(&self, Extension(parts): Extension<Parts>) -> Result<Json<SyncReport>, ErrorData> {
        let allowed = parts.extensions.get::<tiny_auth_client::Caller>().is_some_and(|c| c.can("orders.sources.manage"));
        if !allowed {
            return Err(ErrorData::invalid_request("syncing orders needs the orders.sources.manage capability", None));
        }
        external::sync_all(&self.pool, &self.crm, self.internal_hosts)
            .await
            .map(Json)
            .map_err(|e| ErrorData::internal_error(tiny_core::mcp::internal_error(&format!("{e:?}")), None))
    }

    #[tool(
        description = "List configured order sources (external systems orders are fetched from or pushed to), with mode (fetch/push/both), base URL and whether a fetch token is set. Needs the orders.sources.manage capability"
    )]
    async fn list_sources(&self, Extension(parts): Extension<Parts>) -> Result<Json<Vec<OrderSource>>, ErrorData> {
        let allowed = parts.extensions.get::<tiny_auth_client::Caller>().is_some_and(|c| c.can("orders.sources.manage"));
        if !allowed {
            return Err(ErrorData::invalid_request("listing sources needs the orders.sources.manage capability", None));
        }
        let sources = db::list_sources(&self.pool).await.map_err(map_err)?.iter().map(|s| s.to_api()).collect::<Vec<_>>();
        Ok(Json(sources))
    }

    #[tool(description = "List invoices with order and customer context")]
    async fn list_invoices(&self) -> Result<Json<Vec<InvoiceWithOrder>>, ErrorData> {
        let invoices = db::list_invoices(&self.pool).await.map_err(map_err)?;
        Ok(Json(enrich_invoices(&self.pool, &self.crm, invoices).await))
    }

    #[tool(description = "Read one invoice with its lines, tax groups and totals (cents), recipient and order")]
    async fn get_invoice(&self, Parameters(p): Parameters<InvoiceIdParam>) -> Result<Json<InvoiceDetail>, ErrorData> {
        let invoice = db::get_invoice(&self.pool, p.invoice_id).await.map_err(map_err)?;
        Ok(Json(crate::invoices::detail(&self.state(), invoice).await.map_err(app_err)?))
    }

    #[tool(
        description = "Create a draft invoice: from an order (order_id; its lines become the invoice lines, or one flat net line of amount_cents; one invoice per order) or for a tiny-crm recipient (crm_company_id and/or crm_contact_id). currency defaults to the order's or EUR, due_date to today+30 days (YYYY-MM-DD). Drafts only: a person reviews and issues them"
    )]
    async fn create_invoice_draft(
        &self,
        Parameters(mut input): Parameters<CreateInvoice>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<InvoiceDetail>, ErrorData> {
        let allowed = parts.extensions.get::<tiny_auth_client::Caller>().is_some_and(|c| c.can("orders.invoices.issue"));
        if !allowed {
            return Err(ErrorData::invalid_request("creating invoices needs the orders.invoices.issue capability", None));
        }
        input.status = "draft".to_string();
        let state = self.state();
        let invoice = crate::invoices::create(&state, &input).await.map_err(|f| app_err(f.into()))?;
        Ok(Json(crate::invoices::detail(&state, invoice).await.map_err(app_err)?))
    }

    #[tool(
        description = "List quotes, newest first, optionally filtered by status (draft, open, expired, accepted, declined, replaced; open leaves out expired ones) or crm_deal_id. Amounts in cents; includes the recipient's names"
    )]
    async fn list_quotes(&self, Parameters(p): Parameters<ListQuotesParams>) -> Result<Json<Vec<QuoteView>>, ErrorData> {
        p.validate().map_err(invalid_code)?;
        Ok(Json(crate::quotes::list(&self.state(), p.status.as_deref(), p.crm_deal_id).await.map_err(app_err)?))
    }

    #[tool(
        description = "Read one quote with its lines, tax groups and totals (cents), versions, sends, the customer's answer and its invoices"
    )]
    async fn get_quote(&self, Parameters(p): Parameters<QuoteIdParam>) -> Result<Json<QuoteDetail>, ErrorData> {
        let quote = crate::quotes::get(&self.pool, p.quote_id).await.map_err(map_err)?;
        Ok(Json(crate::quotes::detail(&self.state(), quote).await.map_err(app_err)?))
    }

    #[tool(
        description = "Create a draft quote for a tiny-crm recipient (crm_company_id and/or crm_contact_id), optionally for a deal (crm_deal_id), with title, lines and valid_until (YYYY-MM-DD). Texts left out come from the settings. Drafts only: a person reviews, finalises and sends it"
    )]
    async fn create_quote_draft(
        &self,
        Parameters(input): Parameters<CreateQuoteDraft>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<QuoteDetail>, ErrorData> {
        let caller = parts.extensions.get::<tiny_auth_client::Caller>().filter(|c| c.can("orders.quotes.manage"));
        let Some(caller) = caller else {
            return Err(ErrorData::invalid_request("creating quotes needs the orders.quotes.manage capability", None));
        };
        let state = self.state();
        let quote = crate::quotes::create_draft(&state, &input, &caller.label()).await.map_err(|f| app_err(f.into()))?;
        Ok(Json(crate::quotes::detail(&state, quote).await.map_err(app_err)?))
    }

    #[tool(
        description = "Preview a billing run: what a tiny-crm company's approved, unbilled hours from tiny-time would bill for a period (from/to YYYY-MM-DD, optionally one project), priced by the bill rates and rounded. group: service (default), task, employee, project or entry. Lists hours without a rate. Read only; a person creates the draft"
    )]
    async fn billing_preview(
        &self,
        Parameters(p): Parameters<BillingParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<BillingPreview>, ErrorData> {
        let caller = parts.extensions.get::<tiny_auth_client::Caller>().filter(|c| c.can("orders.invoices.issue"));
        let Some(caller) = caller else {
            return Err(ErrorData::invalid_request("billing previews need the orders.invoices.issue capability", None));
        };
        // As the person whose token the MCP client sent: hours of
        // projects restricted for them stay out.
        let reader = crate::billing::Reader::of(Some(caller), &parts.headers);
        crate::billing::preview(&self.state(), &p, &reader).await.map(Json).map_err(|f| app_err(f.into()))
    }

    #[tool(description = "Get an overview of tiny-orders: order count, completed revenue, open invoices and outstanding amount")]
    async fn stats(&self) -> Result<Json<Stats>, ErrorData> {
        Ok(Json(db::stats(&self.pool).await.map_err(map_err)?))
    }
}

/// The tools of the areas that can be switched off (ADR 97).
const AREA_TOOLS: &[(&str, &[&str])] = &[
    ("orders.sources", &["list_orders", "get_order", "sync_orders", "list_sources"]),
    ("orders.quotes", &["list_quotes", "get_quote", "create_quote_draft"]),
];

impl OrdersMcp {
    /// The tools of what the org uses: the others aren't listed, and
    /// calling them says that there is no such tool.
    fn used_tools() -> ToolRouter<Self> {
        let mut tools = Self::tool_router();
        for (_, names) in AREA_TOOLS.iter().filter(|(area, _)| !tiny_core::features::on(area)) {
            names.iter().for_each(|name| tools.remove_route(name));
        }
        tools
    }
}

fn instructions() -> String {
    let (orders, quotes) = (tiny_core::features::on("orders.sources"), tiny_core::features::on("orders.quotes"));
    let mut text = String::from("Tiny Orders: ");
    if orders {
        text.push_str("orders ingested from configured external sources (fetch or push, ADR 18) plus ");
    }
    text.push_str("local invoicing, connected to tiny-crm. ");
    if orders {
        text.push_str("Use sync_orders to pull from all fetch sources and list_sources to see configured sources. ");
    }
    text.push_str("Use the list_* and get_* tools to read, and create_invoice_draft to prepare an invoice (for ");
    if orders {
        text.push_str("an order or ");
    }
    text.push_str("a CRM company or contact) that a person then reviews and issues.");
    if quotes {
        text.push_str(" create_quote_draft prepares a quote the same way; a person finalises and sends it.");
    }
    if orders {
        text.push_str(" Customers are tiny-crm contacts matched by email (crm_contact_id).");
    }
    text
}

#[tool_handler(router = Self::used_tools())]
impl ServerHandler for OrdersMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tiny-orders", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions())
    }
}

fn app_err(e: tiny_core::error::AppError) -> ErrorData {
    use tiny_core::error::AppError;
    match e {
        AppError::NotFound(m) | AppError::BadRequest(m) | AppError::Conflict(m) | AppError::Forbidden(m) | AppError::Unauthorized(m) => {
            ErrorData::invalid_params(m, None)
        }
        AppError::BadRequestCode { message, .. } => ErrorData::invalid_params(message, None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

/// Coded contract validation error → invalid-params with the English
/// message (MCP is a machine-facing surface, i18n plan step 5).
fn invalid_code(e: tiny_orders_api::ValidationError) -> ErrorData {
    ErrorData::invalid_params(tr_en().t_code(e.code, &e.args), None)
}

fn map_err(e: sqlx::Error) -> ErrorData {
    match e {
        sqlx::Error::RowNotFound => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}
