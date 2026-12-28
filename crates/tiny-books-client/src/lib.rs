//! Typed HTTP client for tiny-books' REST API (ADR 1, ADR 5, ADR 85).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_books_client::{api::ListParams, TinyBooksClient};
//! // Reads TINY_BOOKS_URL (default: http://127.0.0.1:3009)
//! let books = TinyBooksClient::from_env().with_token("a person's session token");
//! let inbox = books.list(&ListParams { state: Some("inbox".into()), ..Default::default() }).await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_books_api::*;
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_core::search::{SearchParams, SearchResponse};

/// The API contract types, re-exported.
pub use tiny_books_api as api;

/// HTTP client for a tiny-books server. Cheap to clone.
#[derive(Clone)]
pub struct TinyBooksClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyBooksClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// `TINY_BOOKS_URL` (default `http://127.0.0.1:3009`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_BOOKS_URL", "http://127.0.0.1:3009"))
    }

    /// Give up on a request after this long (default: never).
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.http = HttpClient::builder().timeout(timeout).build().expect("reqwest client builds");
        self
    }

    /// Send this bearer token with every request: a person's session
    /// token. The stack secret opens no receipts (ADR 85).
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.base_url)
    }

    async fn send_raw(&self, req: RequestBuilder) -> Result<reqwest::Response, ApiError> {
        let req = match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(resp)
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        self.send_raw(req).await?.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/health"))).await
    }

    pub async fn list(&self, params: &ListParams) -> Result<ReceiptList, ApiError> {
        self.send(self.http.get(self.url("/receipts")).query(params)).await
    }

    pub async fn get(&self, id: i64) -> Result<Receipt, ApiError> {
        self.send(self.http.get(self.url(&format!("/receipts/{id}")))).await
    }

    /// Hand in files (name, content); each becomes a receipt.
    pub async fn upload(&self, files: Vec<(String, Vec<u8>)>) -> Result<Uploaded, ApiError> {
        let mut form = reqwest::multipart::Form::new();
        for (name, content) in files {
            form = form.part("file", reqwest::multipart::Part::bytes(content).file_name(name));
        }
        self.send(self.http.post(self.url("/receipts")).multipart(form)).await
    }

    /// The original.
    pub async fn download(&self, id: i64) -> Result<Vec<u8>, ApiError> {
        let resp = self.send_raw(self.http.get(self.url(&format!("/receipts/{id}/file")))).await?;
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| ApiError::Transport(e.to_string()))
    }

    pub async fn update(&self, id: i64, input: &ReceiptInput) -> Result<Receipt, ApiError> {
        self.send(self.http.put(self.url(&format!("/receipts/{id}"))).json(input)).await
    }

    /// Only from the inbox, and only while it was never checked.
    pub async fn delete(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/receipts/{id}")))).await.map(|_| ())
    }

    async fn set_state(&self, id: i64, action: &str, revision: i64) -> Result<Receipt, ApiError> {
        self.send(self.http.post(self.url(&format!("/receipts/{id}/{action}"))).json(&Seen { revision })).await
    }

    /// Mark as checked, which locks the original for good.
    pub async fn check(&self, id: i64, revision: i64) -> Result<Receipt, ApiError> {
        self.set_state(id, "check", revision).await
    }

    pub async fn set_aside(&self, id: i64, revision: i64) -> Result<Receipt, ApiError> {
        self.set_state(id, "set-aside", revision).await
    }

    pub async fn reopen(&self, id: i64, revision: i64) -> Result<Receipt, ApiError> {
        self.set_state(id, "reopen", revision).await
    }

    pub async fn add_payment(&self, id: i64, input: &NewPayment) -> Result<Receipt, ApiError> {
        self.send(self.http.post(self.url(&format!("/receipts/{id}/payments"))).json(input)).await
    }

    pub async fn remove_payment(&self, id: i64, payment: i64) -> Result<Receipt, ApiError> {
        self.send(self.http.delete(self.url(&format!("/receipts/{id}/payments/{payment}")))).await
    }

    /// The receipt's history, oldest first.
    pub async fn events(&self, id: i64) -> Result<Vec<Event>, ApiError> {
        self.send(self.http.get(self.url(&format!("/receipts/{id}/events")))).await
    }

    /// What the receipt's e-invoice says; 404 when it has none.
    pub async fn einvoice(&self, id: i64) -> Result<EInvoice, ApiError> {
        self.send(self.http.get(self.url(&format!("/receipts/{id}/einvoice")))).await
    }

    /// The months handed over to the tax adviser, newest first.
    pub async fn handovers(&self) -> Result<Vec<Handover>, ApiError> {
        self.send(self.http.get(self.url("/handovers"))).await
    }

    /// Hand a month (`YYYY-MM`) over.
    pub async fn create_handover(&self, month: &str) -> Result<Handover, ApiError> {
        self.send(self.http.post(self.url("/handovers")).json(&NewHandover { month: month.into() })).await
    }

    /// The ZIP of a handover: the originals and lists of them.
    pub async fn handover_zip(&self, id: i64) -> Result<Vec<u8>, ApiError> {
        let resp = self.send_raw(self.http.get(self.url(&format!("/handovers/{id}/zip")))).await?;
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| ApiError::Transport(e.to_string()))
    }

    /// Pass on the outgoing transactions of a statement (ADR 98).
    pub async fn import_bank_statement(&self, input: &BankStatement) -> Result<BankImported, ApiError> {
        self.send(self.http.post(self.url("/bank/statements")).json(input)).await
    }

    pub async fn bank_transactions(&self, params: &ListBankTransactions) -> Result<Vec<BankTransaction>, ApiError> {
        self.send(self.http.get(self.url("/bank/transactions")).query(params)).await
    }

    /// Record or link what a transaction paid.
    pub async fn match_bank_transaction(&self, id: i64, input: &MatchTransaction) -> Result<Vec<BankMatch>, ApiError> {
        self.send(self.http.post(self.url(&format!("/bank/transactions/{id}/matches"))).json(input)).await
    }

    pub async fn unmatch_bank_transaction(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/bank/transactions/{id}/matches")))).await.map(|_| ())
    }

    /// It needs no receipt: clears its name and text.
    pub async fn set_aside_bank_transaction(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.post(self.url(&format!("/bank/transactions/{id}/set-aside")))).await.map(|_| ())
    }

    pub async fn take_back_bank_transaction(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.post(self.url(&format!("/bank/transactions/{id}/take-back")))).await.map(|_| ())
    }

    /// Have a photo or a PDF read; the answer is a suggestion (ADR 103).
    pub async fn read_receipt(&self, id: i64, input: &ReadReceipt) -> Result<ReadSuggestion, ApiError> {
        self.send(self.http.post(self.url(&format!("/receipts/{id}/read"))).json(input)).await
    }

    /// The invoice a receipt is billed on, if it is (ADR 102).
    pub async fn billed_on(&self, receipt_id: i64) -> Result<Option<BilledOn>, ApiError> {
        self.send(self.http.get(self.url(&format!("/billing/{receipt_id}")))).await
    }

    /// Bill a checked receipt on to a customer.
    pub async fn bill_on(&self, receipt_id: i64, input: &BillOn) -> Result<BilledOn, ApiError> {
        self.send(self.http.post(self.url(&format!("/billing/{receipt_id}"))).json(input)).await
    }

    pub async fn categories(&self) -> Result<Vec<Category>, ApiError> {
        self.send(self.http.get(self.url("/categories"))).await
    }

    pub async fn create_category(&self, input: &CategoryInput) -> Result<Category, ApiError> {
        self.send(self.http.post(self.url("/categories")).json(input)).await
    }

    pub async fn update_category(&self, id: i64, input: &CategoryInput) -> Result<Category, ApiError> {
        self.send(self.http.put(self.url(&format!("/categories/{id}"))).json(input)).await
    }

    pub async fn search(&self, params: &SearchParams) -> Result<SearchResponse, ApiError> {
        self.send(self.http.get(self.url("/search")).query(params)).await
    }
}
