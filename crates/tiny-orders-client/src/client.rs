//! The typed client itself.

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_orders_api::*;

/// HTTP client for a tiny-orders server.
///
/// Cheap to clone; shares one connection pool.
#[derive(Clone)]
pub struct TinyOrdersClient {
    http: HttpClient,
    base_url: String,
    stack_secret: Option<String>,
}

impl TinyOrdersClient {
    /// Create a client for the tiny-orders server at `base_url`
    /// (e.g. `http://127.0.0.1:3002`).
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), stack_secret: None }
    }

    /// Create a client with a request timeout. Useful when calling another
    /// suite app whose failure must not block the caller: a hung or slow
    /// server then degrades instead of stalling.
    pub fn with_timeout(base_url: impl Into<String>, timeout: std::time::Duration) -> Self {
        Self {
            http: HttpClient::builder().timeout(timeout).build().expect("build reqwest client"),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            stack_secret: None,
        }
    }

    /// Create a client configured from the environment:
    /// `TINY_ORDERS_URL` (default `http://127.0.0.1:3002`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_ORDERS_URL", "http://127.0.0.1:3002"))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// Require the stack secret on all requests (machine-to-machine
    /// inter-app calls within the stack, ADR 17). Applied by the app
    /// wrappers' `from_env` when `TINY_STACK_SECRET` is set.
    pub fn with_stack_secret(mut self, secret: impl Into<String>) -> Self {
        self.stack_secret = Some(secret.into());
        self
    }

    /// Call as a signed-in user (their session token), so their rights in
    /// tiny-orders apply (ADR 37). Replaces the stack secret.
    pub fn with_user_token(mut self, token: impl Into<String>) -> Self {
        self.stack_secret = Some(token.into());
        self
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.stack_secret {
            Some(secret) => req.bearer_auth(secret),
            None => req,
        }
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// For endpoints returning 204 No Content (deletes).
    async fn send_unit(&self, req: RequestBuilder) -> Result<(), ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(())
    }

    // ---- Meta ----

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    pub async fn stats(&self) -> Result<Stats, ApiError> {
        self.send(self.http.get(self.url("/api/v1/stats"))).await
    }

    // ---- Orders ----

    pub async fn list_orders(&self, params: &ListOrdersParams) -> Result<Vec<OrderWithCustomer>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/orders")).query(params)).await
    }

    pub async fn get_order(&self, id: i64) -> Result<OrderWithLines, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/orders/{id}")))).await
    }

    /// Trigger a sync from the external orders API.
    /// Sync all enabled fetch sources (ADR 18).
    pub async fn sync(&self) -> Result<SyncReport, ApiError> {
        self.send(self.http.post(self.url("/api/v1/sync"))).await
    }

    // ---- Order sources (ADR 18) ----

    pub async fn list_sources(&self) -> Result<Vec<OrderSource>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/sources"))).await
    }

    pub async fn create_source(&self, input: &OrderSourceInput) -> Result<OrderSource, ApiError> {
        self.send(self.http.post(self.url("/api/v1/sources")).json(input)).await
    }

    pub async fn get_source(&self, id: i64) -> Result<OrderSource, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/sources/{id}")))).await
    }

    pub async fn update_source(&self, id: i64, input: &OrderSourceInput) -> Result<OrderSource, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/sources/{id}"))).json(input)).await
    }

    pub async fn delete_source(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/sources/{id}")))).await
    }

    /// Replace a source's ingest token: the old one stops working, the
    /// answer carries the new one this once.
    pub async fn rotate_source_token(&self, id: i64) -> Result<OrderSource, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/sources/{id}/rotate-token")))).await
    }

    /// Fetch-sync one source.
    pub async fn sync_source(&self, id: i64) -> Result<SyncReport, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/sources/{id}/sync")))).await
    }

    /// Reverse link: orders linked to a tiny-crm contact (used by
    /// tiny-crm's buying history).
    /// All service types, archived ones included (ADR 55). Open to
    /// every member; tiny-time shows the active ones as a picker.
    pub async fn list_service_types(&self) -> Result<Vec<ServiceType>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/service-types"))).await
    }

    pub async fn orders_for_contact(&self, crm_contact_id: i64) -> Result<Vec<OrderWithCustomer>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{crm_contact_id}/orders")))).await
    }

    /// Reverse link: invoices linked to a tiny-crm contact.
    pub async fn invoices_for_contact(&self, crm_contact_id: i64) -> Result<Vec<InvoiceWithOrder>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{crm_contact_id}/invoices")))).await
    }

    // ---- Invoices ----

    pub async fn list_invoices(&self) -> Result<Vec<InvoiceWithOrder>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/invoices"))).await
    }

    /// The seller settings (ADR 40).
    pub async fn seller(&self) -> Result<Seller, ApiError> {
        self.send(self.http.get(self.url("/api/v1/seller"))).await
    }

    /// Change the seller settings (admins).
    pub async fn save_seller(&self, input: &Seller) -> Result<Seller, ApiError> {
        self.send(self.http.put(self.url("/api/v1/seller")).json(input)).await
    }

    /// One invoice with its lines and tax groups (ADR 39).
    pub async fn get_invoice(&self, id: i64) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/invoices/{id}")))).await
    }

    /// A draft from an order or for a CRM recipient; `status: "sent"`
    /// issues it too.
    pub async fn create_invoice(&self, input: &CreateInvoice) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.post(self.url("/api/v1/invoices")).json(input)).await
    }

    /// Replace a draft's header and lines.
    pub async fn save_invoice(&self, id: i64, input: &InvoiceDraft) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/invoices/{id}"))).json(input)).await
    }

    /// Issue a draft: number, issue date, snapshot, `sent`.
    pub async fn issue_invoice(&self, id: i64) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/invoices/{id}/issue")))).await
    }

    /// `paid` or `cancelled` after issue.
    pub async fn set_invoice_status(&self, id: i64, status: &str) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/invoices/{id}/status"))).json(&StatusChange { status: status.to_string() }))
            .await
    }

    pub async fn delete_invoice(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/invoices/{id}")))).await
    }

    // ---- Receipts billed on (ADR 102) ----

    /// The invoice a receipt of tiny-books is billed on, if it is.
    pub async fn billed_receipt(&self, receipt_id: i64) -> Result<Option<BilledReceipt>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/receipt-lines/{receipt_id}")))).await
    }

    /// Put a receipt on an open draft or a new one.
    pub async fn bill_receipt(&self, input: &BillReceipt) -> Result<BilledReceipt, ApiError> {
        self.send(self.http.post(self.url("/api/v1/receipt-lines")).json(input)).await
    }

    // ---- Quotes (ADR 64) ----

    pub async fn list_quotes(&self, params: &ListQuotesParams) -> Result<Vec<QuoteView>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/quotes")).query(params)).await
    }

    pub async fn get_quote(&self, id: i64) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/quotes/{id}")))).await
    }

    pub async fn create_quote(&self, input: &CreateQuote) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.post(self.url("/api/v1/quotes")).json(input)).await
    }

    /// Replace a draft's header and lines.
    pub async fn save_quote(&self, id: i64, input: &QuoteDraft) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/quotes/{id}"))).json(input)).await
    }

    /// Delete a draft.
    pub async fn delete_quote(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/quotes/{id}")))).await
    }

    /// Number, date, snapshot, `open`; the version before is `replaced`.
    pub async fn finalise_quote(&self, id: i64) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/finalise")))).await
    }

    /// Send it by email; a draft is finalised first.
    pub async fn send_quote(&self, id: i64, input: &SendQuote) -> Result<QuoteSend, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/send"))).json(input)).await
    }

    /// Record the customer's answer.
    pub async fn answer_quote(&self, id: i64, input: &AnswerQuote) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/answer"))).json(input)).await
    }

    /// Take the answer back.
    pub async fn undo_quote_answer(&self, id: i64) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.delete(self.url(&format!("/api/v1/quotes/{id}/answer")))).await
    }

    /// Create the project of an accepted quote in tiny-projects.
    pub async fn create_quote_project(&self, id: i64) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/project")))).await
    }

    /// The invoice draft for an accepted quote.
    pub async fn invoice_quote(&self, id: i64) -> Result<InvoiceDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/invoice")))).await
    }

    /// The next version of a finalised quote, as a draft.
    pub async fn new_quote_version(&self, id: i64) -> Result<QuoteDetail, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/quotes/{id}/new-version")))).await
    }

    // ---- Bank matching ----

    /// Import a statement file: CAMT, or a CSV whose columns were
    /// chosen on the bank page before. Nothing is recorded yet.
    pub async fn import_bank_statement(&self, file: Vec<u8>, params: &BankImportParams) -> Result<BankImport, ApiError> {
        self.send(self.http.post(self.url("/api/v1/bank/imports")).query(params).body(file)).await
    }

    pub async fn list_bank_transactions(&self, params: &ListBankTransactions) -> Result<Vec<BankTransaction>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/bank/transactions")).query(params)).await
    }

    /// Record or link what a transaction paid; returns all its matches.
    pub async fn match_bank_transaction(&self, id: i64, input: &MatchTransaction) -> Result<Vec<BankMatch>, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/bank/transactions/{id}/matches"))).json(input)).await
    }

    /// Undo it: payments recorded with the match are deleted.
    pub async fn unmatch_bank_transaction(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/bank/transactions/{id}/matches")))).await
    }
}
