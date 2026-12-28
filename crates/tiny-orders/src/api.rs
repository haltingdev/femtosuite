//! REST API (JSON) mounted under /api/v1.
//! Order and invoice responses are enriched with CRM customer names
//! via `CrmLink` (ADR 5).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};

use crate::crm::{enrich_invoices, enrich_orders};
use crate::i18n::validation_err;
use crate::AppState;
use crate::{db, external};
use tiny_core::error::{AppError, AppResult};
use tiny_core::health::HealthResponse;
use tiny_orders_api::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/stats", get(get_stats))
        .route("/orders", get(list_orders))
        .route("/orders/{id}", get(get_order))
        .route("/sync", axum::routing::post(sync_orders))
        // Order sources (ADR 18): fetch + push configuration
        .route("/sources", get(list_sources).post(create_source))
        .route("/sources/{id}", get(get_source).put(update_source).delete(delete_source))
        .route("/sources/{id}/sync", axum::routing::post(sync_source))
        .route("/sources/{id}/rotate-token", axum::routing::post(rotate_source_token))
        .route("/invoices", get(list_invoices).post(create_invoice))
        .route("/invoices/{id}", get(get_invoice).put(save_invoice).delete(delete_invoice))
        .route("/invoices/{id}/issue", axum::routing::post(issue_invoice))
        .route("/invoices/{id}/xrechnung.xml", get(invoice_xrechnung))
        .route("/invoices/{id}/invoice.pdf", get(invoice_pdf))
        .route("/invoices/overdue", get(list_overdue))
        .route("/dates", get(dates))
        .route("/invoices/{id}/send", axum::routing::post(send_invoice))
        .route("/invoices/{id}/remind", axum::routing::post(remind_invoice))
        .route("/invoices/{id}/status", axum::routing::put(set_invoice_status))
        .route("/invoices/{id}/credit-notes", axum::routing::post(create_credit_note))
        .route("/invoices/{id}/payments", get(list_payments).post(record_payment))
        .route("/invoices/{id}/payments/{payment_id}", axum::routing::delete(delete_payment))
        // Receipts of tiny-books billed on (ADR 102)
        .route("/receipt-lines", axum::routing::post(bill_receipt))
        .route("/receipt-lines/{receipt_id}", get(billed_receipt))
        // Bank matching (plan bank-matching.md)
        .route(
            "/bank/imports",
            axum::routing::post(import_bank_statement).layer(axum::extract::DefaultBodyLimit::max(crate::bank::MAX_FILE_BYTES)),
        )
        .route("/bank/transactions", get(list_bank_transactions))
        .route("/bank/transactions/{id}/matches", axum::routing::post(match_bank_transaction).delete(unmatch_bank_transaction))
        // Reverse links for tiny-crm's "buying history" (ADR 5)
        .route("/contacts/{id}/orders", get(orders_for_contact))
        .route("/contacts/{id}/invoices", get(invoices_for_contact))
        // Quotes (plan quotes.md, ADR 64)
        .route("/quotes", get(list_quotes).post(create_quote))
        .route("/quotes/{id}", get(get_quote).put(save_quote).delete(delete_quote))
        .route("/quotes/{id}/finalise", axum::routing::post(finalise_quote))
        .route("/quotes/{id}/new-version", axum::routing::post(new_quote_version))
        .route("/quotes/{id}/quote.pdf", get(quote_pdf))
        .route("/quotes/{id}/send", axum::routing::post(send_quote))
        .route("/quotes/{id}/answer", axum::routing::post(answer_quote).delete(undo_quote_answer))
        .route("/quotes/{id}/project", axum::routing::post(create_quote_project))
        .route("/quotes/{id}/invoice", axum::routing::post(invoice_quote))
        .route("/quote-defaults", get(get_quote_defaults).put(save_quote_defaults))
        .route("/seller", get(get_seller).put(save_seller))
        // Service types, bill rates, rounding (plan customer-billing step 5)
        .route("/service-types", get(list_service_types).post(create_service_type))
        .route("/service-types/{id}", get(get_service_type).put(update_service_type))
        .route("/rates", get(list_rates).post(create_rate))
        .route("/rates/resolve", get(resolve_rate_api))
        .route("/rates/{id}", axum::routing::put(update_rate).delete(delete_rate))
        .route("/rounding", get(get_rounding).put(save_rounding))
        .route("/rounding/{company_id}", axum::routing::delete(delete_rounding))
        // Billing runs (plan customer-billing step 6)
        .route("/recurring", get(list_recurring).post(create_recurring))
        .route("/recurring/run", axum::routing::post(run_recurring))
        .route("/recurring/{id}", get(get_recurring).put(update_recurring).delete(delete_recurring))
        .route("/recurring/{id}/template", axum::routing::post(take_recurring_template))
        .route("/billing/preview", get(billing_preview))
        .route("/billing/runs", axum::routing::post(billing_run))
        .route("/search", get(search))
        .route("/commands", get(commands))
}

/// tiny-orders' part of the suite-wide search (plan search.md): orders
/// (with their lines), invoices and quotes, which have their own pages
/// (ADR 39, 64).
pub async fn search_records(
    pool: &sqlx::SqlitePool,
    params: &tiny_core::search::SearchParams,
) -> Result<tiny_core::search::SearchResponse, sqlx::Error> {
    // Kinds of areas that are off are left out before the limit counts.
    let filter = match (tiny_core::features::record_on("orders", "order"), tiny_core::features::record_on("orders", "quote")) {
        (true, true) => "1",
        (true, false) => "s.kind <> 'quote'",
        (false, true) => "s.kind <> 'order'",
        (false, false) => "s.kind NOT IN ('order', 'quote')",
    };
    let hits = tiny_core::search::search(pool, params, filter, |kind, id| {
        Some(match kind {
            "order" => format!("/orders/{id}"),
            "invoice" => format!("/invoices/{id}"),
            "quote" => format!("/quotes/{id}"),
            _ => return None,
        })
    })
    .await?;
    Ok(tiny_core::search::SearchResponse { app: "orders".into(), hits })
}

/// Orders' slash commands for the search bar (ADR 48).
async fn commands(
    caller: crate::CallerExt,
    Query(params): Query<tiny_core::commands::CommandsParams>,
) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let can = |cap: &str| caller.as_ref().is_some_and(|c| c.can(cap));
    let mut specs = Vec::new();
    if can("orders.invoices.issue") {
        specs.push(C::new("invoice.new", "/invoices/new"));
    }
    if can("orders.quotes.manage") {
        specs.push(C::new("quote.new", "/quotes/new").with_title());
    }
    specs.push(C::go("go.orders", "/orders", "nav-orders"));
    specs.push(C::go("go.quotes", "/quotes", "nav-quotes"));
    specs.push(C::go("go.invoices", "/invoices", "nav-invoices"));
    if can("orders.payments.record") {
        specs.push(C::go("go.bank", "/bank", "bank-title"));
    }
    if can("orders.sources.manage") {
        specs.push(C::go("go.sources", "/sources", "nav-sources"));
    }
    specs.push(C::go("go.settings", "/settings", "nav-settings"));
    specs.retain(|s| tiny_core::features::area_of_path("orders", s.path()).is_none_or(|a| tiny_core::features::on(a.id)));
    Json(tiny_ui::command_list(
        "orders",
        &[("en", crate::i18n::ORDERS_FTL_EN), ("de", crate::i18n::ORDERS_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn search(
    State(state): State<AppState>,
    Query(params): Query<tiny_core::search::SearchParams>,
) -> AppResult<Json<tiny_core::search::SearchResponse>> {
    Ok(Json(search_records(&state.pool, &params).await?))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-orders", draining)
}

async fn get_stats(State(state): State<AppState>) -> AppResult<Json<Stats>> {
    Ok(Json(db::stats(&state.pool).await?))
}

// ---- Orders (synced, read-only locally) ----

async fn list_orders(State(state): State<AppState>, Query(params): Query<ListOrdersParams>) -> AppResult<Json<Vec<OrderWithCustomer>>> {
    params.validate().map_err(validation_err)?;
    let orders = db::list_orders(&state.pool, &params).await?;
    Ok(Json(enrich_orders(&state.pool, &state.crm, orders).await))
}

async fn get_order(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<OrderWithLines>> {
    let order = db::get_order(&state.pool, id).await?;
    let lines = db::list_lines(&state.pool, id).await?;
    let enriched = enrich_orders(&state.pool, &state.crm, vec![order]).await.into_iter().next().expect("one order");
    Ok(Json(OrderWithLines { order: enriched, lines }))
}

/// Sync all enabled fetch sources (ADR 18).
async fn sync_orders(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Json<SyncReport>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    Ok(Json(external::sync_all(&state.pool, &state.crm, state.internal_hosts).await?))
}

// ---- Order sources (ADR 18) ----

/// Reading sources needs what the page needs: they name the systems
/// orders come from and their addresses.
async fn list_sources(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Json<Vec<OrderSource>>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let sources = db::list_sources(&state.pool).await?.iter().map(|s| s.to_api()).collect::<Vec<_>>();
    Ok(Json(sources))
}

async fn create_source(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<OrderSourceInput>,
) -> AppResult<(StatusCode, Json<OrderSource>)> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    input.validate().map_err(validation_err)?;
    external::check_address(&input, state.internal_hosts).await.map_err(validation_err)?;
    let (source, token) = db::create_source(
        &state.pool,
        &input.name,
        &input.base_url,
        input.fetch_token.as_deref().unwrap_or(""),
        &input.mode,
        input.enabled,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(source.to_api_with_ingest_token(&token))))
}

async fn get_source(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<OrderSource>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    Ok(Json(db::get_source(&state.pool, id).await?.to_api()))
}

async fn update_source(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<OrderSourceInput>,
) -> AppResult<Json<OrderSource>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    input.validate().map_err(validation_err)?;
    external::check_address(&input, state.internal_hosts).await.map_err(validation_err)?;
    external::check_token_stays(&db::get_source(&state.pool, id).await?, &input).map_err(validation_err)?;
    db::update_source(&state.pool, id, &input.name, &input.base_url, input.fetch_token.as_deref(), &input.mode, input.enabled).await?;
    Ok(Json(db::get_source(&state.pool, id).await?.to_api()))
}

async fn delete_source(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    db::delete_source(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_source(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<SyncReport>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let source = db::get_source(&state.pool, id).await?;
    Ok(Json(external::sync_source(&state.pool, &state.crm, state.internal_hosts, &source).await?))
}

/// A new ingest token, returned this once like at creation.
async fn rotate_source_token(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<OrderSource>> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let (source, token) = external::rotate_ingest_token(&state.pool, id, &caller).await?;
    Ok(Json(source.to_api_with_ingest_token(&token)))
}

/// Push ingest endpoint (ADR 18): an external system writes orders
/// to this source. Mounted AFTER the session-auth middleware in
/// lib.rs — the caller is an external system, not a stack user — so
/// this handler enforces the source's ingest token itself.
///
/// A source that doesn't exist and a wrong token get the same answer,
/// so the endpoint doesn't tell an outsider which ids are in use.
pub async fn ingest_orders(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: axum::http::HeaderMap,
    Json(payload): Json<IngestPayload>,
) -> AppResult<Json<SyncReport>> {
    let token = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim())
        .unwrap_or("");
    let refused = || AppError::Unauthorized("invalid ingest token".to_string());
    let source = match db::get_source(&state.pool, id).await {
        Ok(source) => source,
        Err(sqlx::Error::RowNotFound) => {
            // The same work as for a source that exists, so the time
            // to answer doesn't tell them apart either.
            let _ = db::ingest_hash_matches(&db::stored_ingest_token(""), token);
            return Err(refused());
        }
        Err(e) => return Err(e.into()),
    };
    if !source.ingest_token_matches(token) {
        return Err(refused());
    }
    let report = external::ingest_for_source(&state.pool, &state.crm, &source, payload.into_orders()).await?;
    Ok(Json(report))
}

// ---- Invoices (managed locally) ----

async fn list_invoices(State(state): State<AppState>) -> AppResult<Json<Vec<InvoiceWithOrder>>> {
    let invoices = db::list_invoices(&state.pool).await?;
    Ok(Json(enrich_invoices(&state.pool, &state.crm, invoices).await))
}

async fn get_invoice(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<InvoiceDetail>> {
    let invoice = db::get_invoice(&state.pool, id).await?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

async fn send_invoice(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    input: Option<Json<SendInvoice>>,
) -> AppResult<Json<InvoiceSend>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let input = input.map(|Json(i)| i).unwrap_or_default();
    Ok(Json(crate::invoices::send(&state, id, &input, &by).await.map_err(AppError::from)?))
}

// ---- Receipts billed on (ADR 102) ----

async fn bill_receipt(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<BillReceipt>,
) -> AppResult<(StatusCode, Json<BilledReceipt>)> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let billed = crate::receipt_lines::bill(&state, &input, &by).await.map_err(AppError::from)?;
    Ok((StatusCode::CREATED, Json(billed)))
}

/// The invoice, or `null`. Open to every member, as invoices are.
async fn billed_receipt(State(state): State<AppState>, Path(receipt_id): Path<i64>) -> AppResult<Json<Option<BilledReceipt>>> {
    Ok(Json(crate::receipt_lines::billed(&state.pool, receipt_id).await?))
}

// ---- Recurring invoices (plan reminders-recurring.md, R3–R5) ----

async fn list_recurring(State(state): State<AppState>) -> AppResult<Json<Vec<RecurringInvoice>>> {
    Ok(Json(crate::recurring::list(&state.pool).await?))
}

async fn get_recurring(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<RecurringInvoice>> {
    Ok(Json(crate::recurring::get(&state.pool, id).await?))
}

async fn create_recurring(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<CreateRecurring>,
) -> AppResult<Json<RecurringInvoice>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    Ok(Json(crate::recurring::create(&state, &input, &by).await.map_err(AppError::from)?))
}

async fn update_recurring(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateRecurring>,
) -> AppResult<Json<RecurringInvoice>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    Ok(Json(crate::recurring::update(&state, id, &input, &by).await.map_err(AppError::from)?))
}

async fn delete_recurring(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
) -> AppResult<axum::http::StatusCode> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::recurring::delete(&state, id, &by).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

async fn take_recurring_template(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<TakeTemplate>,
) -> AppResult<Json<RecurringInvoice>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    Ok(Json(crate::recurring::take_template(&state, id, input.invoice_id, &by).await.map_err(AppError::from)?))
}

/// Draft what is due now; the same run as the hourly job.
async fn run_recurring(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Json<RecurringRun>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    Ok(Json(crate::recurring::run_due(&state, crate::clock::today()).await?))
}

// ---- Quotes (plan quotes.md, ADR 64) ----

async fn list_quotes(State(state): State<AppState>, Query(params): Query<ListQuotesParams>) -> AppResult<Json<Vec<QuoteView>>> {
    params.validate().map_err(validation_err)?;
    Ok(Json(crate::quotes::list(&state, params.status.as_deref(), params.crm_deal_id).await?))
}

async fn get_quote(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<QuoteDetail>> {
    let quote = crate::quotes::get(&state.pool, id).await?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

async fn create_quote(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<CreateQuote>,
) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let quote = crate::quotes::create(&state, &input, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

/// Replace a draft's header and lines.
async fn save_quote(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<QuoteDraft>,
) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let quote = crate::quotes::save(&state, id, &input).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

async fn delete_quote(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::quotes::delete(&state, id, &by).await.map_err(AppError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn finalise_quote(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let quote = crate::quotes::finalise(&state, id, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

/// `POST /api/v1/quotes/{id}/new-version`: returns the new draft.
async fn new_quote_version(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let quote = crate::quotes::new_version(&state, id, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

/// `POST /api/v1/quotes/{id}/send`: finalises a draft first.
async fn send_quote(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<SendQuote>,
) -> AppResult<Json<QuoteSend>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let mut sent = crate::quotes::send(&state, id, &input, &by).await.map_err(AppError::from)?;
    if input.update_deal {
        let quote = crate::quotes::get(&state.pool, id).await?;
        sent.deal_updated = crate::quote_links::follow_deal(&state, tiny_core::web::session_token(&headers), &quote, &by).await;
    }
    Ok(Json(sent))
}

async fn answer_quote(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(input): Json<AnswerQuote>,
) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let quote = crate::quotes::answer(&state, id, &input, &by).await.map_err(AppError::from)?;
    let deal_updated = match input.update_deal {
        true => crate::quote_links::follow_deal(&state, tiny_core::web::session_token(&headers), &quote, &by).await,
        false => None,
    };
    Ok(Json(QuoteDetail { deal_updated, ..crate::quotes::detail(&state, quote).await? }))
}

/// `DELETE /api/v1/quotes/{id}/answer`: the quote is open again.
async fn undo_quote_answer(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let quote = crate::quotes::undo_answer(&state, id, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

/// `POST /api/v1/quotes/{id}/project`: the project of an accepted
/// quote, created in tiny-projects as the caller.
async fn create_quote_project(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Json<QuoteDetail>> {
    crate::require_capability(&caller, "orders.quotes.manage")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let number = crate::quotes::get(&state.pool, id).await?.display_number();
    let description = crate::i18n::tr(&headers).t_var("quote-heading", "number", number);
    let token = tiny_core::web::session_token(&headers);
    let quote = crate::quote_links::create_project(&state, token, id, &description, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::quotes::detail(&state, quote).await?))
}

/// `POST /api/v1/quotes/{id}/invoice`: the invoice draft. Billing, so
/// it needs the right to write invoices (Q11).
async fn invoice_quote(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let invoice = crate::quotes::invoice(&state, id, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

async fn quote_pdf(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::response::Response> {
    crate::quotes::pdf_response(&state, id).await
}

/// Overdue invoices with their reminder state (plan R1).
async fn list_overdue(State(state): State<AppState>) -> AppResult<Json<Vec<OverdueInvoice>>> {
    Ok(Json(crate::invoices::overdue(&state).await?))
}

async fn dates(
    State(state): State<AppState>,
    Query(params): Query<tiny_core::dates::DatesParams>,
) -> AppResult<Json<tiny_core::dates::DatesResponse>> {
    Ok(Json(crate::invoices::dates(&state, &params).await?))
}

async fn remind_invoice(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    input: Option<Json<SendReminder>>,
) -> AppResult<Json<InvoiceSend>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let input = input.map(|Json(i)| i).unwrap_or_default();
    Ok(Json(crate::invoices::remind(&state, id, &input, &by).await.map_err(AppError::from)?))
}

async fn invoice_pdf(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::response::Response> {
    crate::invoices::pdf_response(&state, id).await
}

async fn invoice_xrechnung(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<axum::response::Response> {
    crate::invoices::xrechnung_response(&state, id).await
}

async fn create_invoice(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<CreateInvoice>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let invoice = crate::invoices::create(&state, &input).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

/// Replace a draft's header and lines (ADR 39).
async fn save_invoice(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<InvoiceDraft>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let invoice = crate::invoices::save(&state, id, &input).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

async fn issue_invoice(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let invoice = crate::invoices::issue(&state, id).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

async fn set_invoice_status(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<StatusChange>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, crate::status_capability(&input.status))?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    let invoice = crate::invoices::set_status(&state, id, &input.status, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}

/// `POST /api/v1/invoices/{id}/credit-notes` (plan B18): returns the
/// credit note, issued when `full`, else a draft.
async fn create_credit_note(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    input: Option<Json<CreateCreditNote>>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let full = input.map(|Json(i)| i.full).unwrap_or(false);
    let credit = crate::invoices::credit(&state, id, full).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, credit).await?))
}

async fn list_payments(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Vec<Payment>>> {
    db::get_invoice(&state.pool, id).await?;
    Ok(Json(db::payments(&state.pool, id).await?))
}

/// `POST /api/v1/invoices/{id}/payments` (plan B12, B21): a negative
/// amount is a refund. Returns the invoice with its new balance.
async fn record_payment(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<RecordPayment>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::invoices::record_payment(&state, id, &input, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, db::get_invoice(&state.pool, id).await?).await?))
}

async fn delete_payment(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path((id, payment_id)): Path<(i64, i64)>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::invoices::delete_payment(&state, id, payment_id, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, db::get_invoice(&state.pool, id).await?).await?))
}

/// `POST /api/v1/bank/imports`: the body is the file (CAMT, or a CSV
/// whose columns are known from the bank page).
async fn import_bank_statement(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: axum::http::HeaderMap,
    Query(params): Query<BankImportParams>,
    body: axum::body::Bytes,
) -> AppResult<Json<BankImport>> {
    use crate::bank::{self, Take};
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    if body.is_empty() {
        return Err(validation_err(ValidationError::new("bank-file-missing")));
    }
    let take = if params.take_similar { Take::All } else { Take::None };
    let imported = match bank::csv_in(&[&body]).map_err(validation_err)? {
        Some(csv) => bank::import_csv(&state.pool, csv, &take, &by).await,
        None => bank::import(&state.pool, vec![body.to_vec()], &take, &by).await,
    };
    let books = bank::books::of(&state, &caller, &headers);
    Ok(Json(bank::books::pass_on(&state, books, imported.map_err(AppError::from)?, &take).await))
}

async fn list_bank_transactions(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Query(params): Query<ListBankTransactions>,
) -> AppResult<Json<Vec<BankTransaction>>> {
    use crate::bank::{self, View};
    crate::require_capability(&caller, "orders.payments.record")?;
    let view = match params.view.as_str() {
        "" => View::Open,
        v => View::parse(v).ok_or_else(|| validation_err(ValidationError::new("bank-view-unknown").arg("value", v)))?,
    };
    let limit = params.limit.unwrap_or(200).clamp(1, 1000) as usize;
    Ok(Json(bank::list(&state.pool, view, limit).await?))
}

async fn match_bank_transaction(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<MatchTransaction>,
) -> AppResult<Json<Vec<BankMatch>>> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::bank::assign(&state.pool, id, &input, &by).await.map_err(AppError::from)?;
    Ok(Json(crate::bank::matches(&state.pool, &[id]).await?.remove(&id).unwrap_or_default()))
}

async fn unmatch_bank_transaction(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::require_capability(&caller, "orders.payments.record")?;
    let by = caller.as_ref().map(|c| c.0.label()).unwrap_or_default();
    crate::bank::undo(&state.pool, id, &by).await.map_err(AppError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_invoice(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let invoice = db::get_invoice(&state.pool, id).await?;
    // ADR 15: only drafts may be hard-deleted; issued invoices must
    // be cancelled instead (GoBD bookkeeping). A run's hours go back
    // to tiny-time first (B9).
    crate::billing::delete_draft(&state, &invoice).await.map_err(AppError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Seller settings (ADR 40): everyone reads, admins change ----

async fn get_quote_defaults(State(state): State<AppState>) -> AppResult<Json<QuoteDefaults>> {
    Ok(Json(db::quote_defaults(&state.pool).await?))
}

async fn save_quote_defaults(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<QuoteDefaults>,
) -> AppResult<Json<QuoteDefaults>> {
    crate::require_capability(&caller, "orders.settings.manage")?;
    let input = input.normalized();
    input.validate().map_err(validation_err)?;
    let saved = db::save_quote_defaults(&state.pool, &input).await?;
    tracing::info!(target: "audit", log = "audit", event = "quote_defaults.updated");
    Ok(Json(saved))
}

async fn get_seller(State(state): State<AppState>) -> AppResult<Json<Seller>> {
    Ok(Json(db::get_seller(&state.pool).await?))
}

async fn save_seller(State(state): State<AppState>, caller: crate::CallerExt, Json(input): Json<Seller>) -> AppResult<Json<Seller>> {
    crate::require_capability(&caller, "orders.settings.manage")?;
    let seller = input.normalized();
    seller.validate().map_err(validation_err)?;
    let saved = db::save_seller(&state.pool, &seller).await?;
    tracing::info!(target: "audit", log = "audit", event = "seller.updated");
    Ok(Json(saved))
}

// ---- Reverse links (used by tiny-crm's contact buying history) ----

async fn orders_for_contact(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Vec<OrderWithCustomer>>> {
    // The CRM shows the invoices alone then (ADR 97).
    if !tiny_core::features::on("orders.sources") {
        return Ok(Json(Vec::new()));
    }
    let params = ListOrdersParams { status: None, crm_contact_id: Some(id) };
    let orders = db::list_orders(&state.pool, &params).await?;
    Ok(Json(enrich_orders(&state.pool, &state.crm, orders).await))
}

async fn invoices_for_contact(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Vec<InvoiceWithOrder>>> {
    let invoices = db::invoices_for_contact(&state.pool, id).await?;
    Ok(Json(enrich_invoices(&state.pool, &state.crm, invoices).await))
}

// ---- Service types, bill rates, rounding (plan B7, B8, B10, B22–B25) ----

fn label(caller: &crate::CallerExt) -> String {
    caller.as_ref().map(|c| c.0.label()).unwrap_or_default()
}

/// Service types are open to members: tiny-time's picker lists them.
async fn list_service_types(State(state): State<AppState>) -> AppResult<Json<Vec<ServiceType>>> {
    Ok(Json(crate::rates::service_types(&state.pool).await?))
}

async fn get_service_type(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<ServiceType>> {
    Ok(Json(crate::rates::service_type(&state.pool, id).await?))
}

async fn create_service_type(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<SaveServiceType>,
) -> AppResult<Json<ServiceType>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::save_service_type(&state.pool, None, &input, &label(&caller)).await.map_err(AppError::from)?))
}

async fn update_service_type(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SaveServiceType>,
) -> AppResult<Json<ServiceType>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::save_service_type(&state.pool, Some(id), &input, &label(&caller)).await.map_err(AppError::from)?))
}

async fn list_rates(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Json<Vec<BillRate>>> {
    crate::require_rates_read(&caller)?;
    Ok(Json(crate::rates::rates(&state.pool).await?))
}

async fn create_rate(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<SaveBillRate>,
) -> AppResult<Json<BillRate>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::save_rate(&state.pool, None, &input, &label(&caller)).await.map_err(AppError::from)?))
}

async fn update_rate(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SaveBillRate>,
) -> AppResult<Json<BillRate>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::save_rate(&state.pool, Some(id), &input, &label(&caller)).await.map_err(AppError::from)?))
}

async fn delete_rate(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    crate::rates::delete_rate(&state.pool, id, &label(&caller)).await.map_err(AppError::from)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The rate that applies (B7); 404 when none does.
async fn resolve_rate_api(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Query(mut q): Query<RateQuery>,
) -> AppResult<Json<BillRate>> {
    crate::require_rates_read(&caller)?;
    q.currency = q.currency.to_uppercase();
    if !is_valid_date(&q.on) {
        return Err(AppError::bad_request("on must be a date (YYYY-MM-DD)"));
    }
    crate::rates::resolve(&state.pool, &q).await?.map(Json).ok_or_else(|| AppError::NotFound("no rate applies".into()))
}

async fn get_rounding(State(state): State<AppState>, caller: crate::CallerExt) -> AppResult<Json<RoundingSettings>> {
    crate::require_rates_read(&caller)?;
    Ok(Json(crate::rates::rounding(&state.pool).await?))
}

async fn save_rounding(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Json(input): Json<SaveRounding>,
) -> AppResult<Json<RoundingSettings>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::save_rounding(&state.pool, &input, &label(&caller)).await.map_err(AppError::from)?))
}

async fn delete_rounding(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(company_id): Path<i64>,
) -> AppResult<Json<RoundingSettings>> {
    crate::require_capability(&caller, "orders.rates.manage")?;
    Ok(Json(crate::rates::delete_company_rounding(&state.pool, company_id, &label(&caller)).await.map_err(AppError::from)?))
}

// ---- Billing runs (plan B9, B26–B29) ----

async fn billing_preview(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(p): Query<BillingParams>,
) -> AppResult<Json<BillingPreview>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let reader = crate::billing::Reader::of(caller.as_ref().map(|c| &c.0), &headers);
    Ok(Json(crate::billing::preview(&state, &p, &reader).await.map_err(AppError::from)?))
}

/// Bill a customer's hours: one draft invoice, its entries billed on it.
async fn billing_run(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Json(p): Json<BillingParams>,
) -> AppResult<Json<InvoiceDetail>> {
    crate::require_capability(&caller, "orders.invoices.issue")?;
    let reader = crate::billing::Reader::of(caller.as_ref().map(|c| &c.0), &headers);
    let invoice = crate::billing::run(&state, &p, &label(&caller), &reader).await.map_err(AppError::from)?;
    Ok(Json(crate::invoices::detail(&state, invoice).await?))
}
