//! Server-rendered web UI (Askama + HTMX), mounted at `/`.
//!
//! Orders are ingested from configured external sources — fetched
//! from external APIs or pushed by external systems (ADR 18) — and
//! are read-only locally; the UI offers sync buttons instead of
//! order editing. Sources are managed on the /sources page.
//! Invoices are managed locally: each has its own page, where a draft
//! is edited with its lines and issued (ADR 39); deletes confirm.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_core::web::urlencode;

use crate::crm::{enrich_invoices, enrich_orders};
use crate::AppState;
use crate::{db, external};
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_orders_api::*;

use crate::i18n::tr;

mod actions;
mod bank;
mod bank_csv;
mod bank_split;
mod billing;
mod common;
mod invoices;
mod lines;
mod pages;
mod quotes;
mod rates;
mod recurring;
mod reminders;
mod seller;
mod sources;
mod templates;
mod views;

use actions::*;
use bank::*;
use bank_csv::*;
use bank_split::*;
use billing::*;
use common::*;
use invoices::*;
use lines::*;
use pages::*;
use quotes::*;
use rates::*;
use recurring::*;
use reminders::*;
use seller::*;
use sources::*;
use templates::*;
use views::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(dashboard))
        .route("/search", get(search_page))
        .route("/orders", get(orders_page))
        .route("/orders/{id}", get(order_detail))
        .route("/web/sync", post(sync_web))
        // Order sources (ADR 18): fetch + push configuration
        .route("/sources", get(sources_page))
        .route("/sources/new", get(new_source).post(create_source_web))
        .route("/sources/{id}/edit", get(edit_source).post(save_source_edit))
        .route("/sources/{id}/delete", post(delete_source_web))
        .route("/sources/{id}/sync", post(sync_source_web))
        .route("/sources/{id}/rotate-token", post(rotate_source_token_web))
        .route("/web/orders/{id}/invoice", post(create_invoice_web))
        // Quotes (plan quotes.md, ADR 64)
        .route("/quotes", get(quotes_page))
        .route("/quotes/new", get(new_quote_page).post(create_quote_web))
        .route("/quotes/{id}", get(quote_page).post(save_quote_web))
        .route("/quotes/{id}/quote.pdf", get(quote_pdf_web))
        .route("/web/quotes/{id}/new-version", post(new_version_web))
        .route("/web/quotes/{id}/delete", post(delete_quote_web))
        .route("/web/quotes/{id}/send", post(send_quote_web))
        .route("/web/quotes/{id}/answer", post(answer_quote_web))
        .route("/web/quotes/{id}/answer/undo", post(undo_quote_answer_web))
        .route("/web/quotes/{id}/project", post(project_quote_web))
        .route("/web/quotes/{id}/invoice", post(invoice_quote_web))
        .route("/invoices", get(invoices_page))
        .route("/invoices/new", get(new_invoice_page).post(create_invoice_page))
        .route("/billing", get(billing_page).post(billing_run_web))
        .route("/invoices/{id}", get(invoice_page).post(save_invoice_web))
        .route("/invoices/{id}/xrechnung.xml", get(invoice_xrechnung_web))
        .route("/invoices/{id}/invoice.pdf", get(invoice_pdf_web))
        .route("/invoices/{id}/edit", get(edit_invoice_redirect))
        .route("/web/invoices/{id}/status", post(set_status_web))
        .route("/web/invoices/{id}/send", post(send_invoice_web))
        .route("/reminders", get(reminders_page))
        .route("/web/invoices/{id}/remind", post(remind_web))
        // Bank matching (plan bank-matching.md)
        .route("/bank", get(bank_page))
        .route("/bank/import", post(bank_import_web).layer(axum::extract::DefaultBodyLimit::max(BANK_BODY_LIMIT)))
        .route("/bank/csv/preview", post(bank_csv_preview_web).layer(axum::extract::DefaultBodyLimit::max(CSV_BODY_LIMIT)))
        .route("/bank/csv/import", post(bank_csv_import_web).layer(axum::extract::DefaultBodyLimit::max(CSV_BODY_LIMIT)))
        .route("/bank/{id}/split", get(bank_split_page).post(bank_split_web))
        .route("/bank/{id}/undo", post(bank_undo_web))
        .route("/bank/confirm", post(bank_confirm_web))
        .route("/bank/{id}/assign", post(bank_assign_web))
        .route("/bank/{id}/set-aside", post(bank_set_aside_web))
        .route("/bank/{id}/take-back", post(bank_take_back_web))
        .route("/recurring", get(recurring_page))
        .route("/recurring/new", get(new_recurring_page).post(create_recurring_web))
        .route("/recurring/{id}", get(edit_recurring_page).post(save_recurring_web))
        .route("/web/recurring/run", post(recurring_run_web))
        .route("/web/recurring/{id}/delete", post(delete_recurring_web))
        .route("/web/recurring/{id}/take/{invoice_id}", post(take_template_web))
        .route("/web/invoices/{id}/delete", post(delete_invoice_web))
        .route("/web/invoices/{id}/payments", post(record_payment_web))
        .route("/web/invoices/{id}/payments/{payment_id}/delete", post(delete_payment_web))
        .route("/web/invoices/{id}/credit-notes", post(credit_note_web))
        .route("/settings", get(seller_page).post(save_seller_web))
        .route("/settings/rates", get(rates_page))
        .route("/settings/rates/services", post(create_service_web))
        .route("/settings/rates/services/{id}", post(update_service_web))
        .route("/settings/rates/new", post(create_rate_web))
        .route("/settings/rates/{id}/delete", post(delete_rate_web))
        .route("/settings/rates/rounding", post(save_rounding_web))
        .route("/settings/rates/rounding/{company_id}/delete", post(delete_rounding_web))
        // The seller page's old address (before plan settings.md, step 4).
        .route("/seller", get(|| async { Redirect::permanent("/settings") }))
        .route("/web/modal/close", get(modal_close))
}

// ---- Shared helpers (same patterns as tiny-crm / tiny-projects) ----

/// Render an Askama template into an HTML response (500 on error).
struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.get("hx-request").and_then(|v| v.to_str().ok()).map(|v| v == "true").unwrap_or(false)
}

/// HTMX requests get an `HX-Redirect` header; plain requests get a 303.
fn redirect_response(headers: &HeaderMap, url: &str) -> Response {
    if is_htmx(headers) {
        ([(axum::http::header::HeaderName::from_static("hx-redirect"), url)], "").into_response()
    } else {
        Redirect::to(url).into_response()
    }
}

fn safe_next(next: &Option<String>) -> String {
    next.as_deref().filter(|n| tiny_core::security::is_safe_relative_path(n)).unwrap_or("/").to_string()
}

async fn modal_close() -> &'static str {
    ""
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(headers: HeaderMap, Query(q): Query<tiny_ui::search::SearchQuery>) -> HtmlTemplate<SearchTemplate> {
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    HtmlTemplate(SearchTemplate { tr: tr(&headers), q: q.q, results })
}

#[cfg(test)]
mod safe_next_tests {
    use super::safe_next;

    #[test]
    fn only_local_paths_are_redirect_targets() {
        for bad in ["/\\evil.example", "//evil.example", "/a\nb", "https://evil.example"] {
            assert_eq!(safe_next(&Some(bad.to_string())), "/", "{bad:?}");
        }
        assert_eq!(safe_next(&Some("/list?status=open&page=2".to_string())), "/list?status=open&page=2");
        assert_eq!(safe_next(&None), "/");
    }
}
