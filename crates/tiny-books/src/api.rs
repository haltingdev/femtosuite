//! REST API (JSON) mounted under /api/v1 (ADR 85). A receipt someone may
//! not see is a 404, which is also what tiny-files goes by for its file.

use axum::extract::multipart::Field;
use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::health::HealthResponse;
use tiny_core::search::{SearchParams, SearchResponse};

use crate::access::{Person, Reader};
use crate::i18n::{tr_en, validation_err};
use crate::{bank, billing, db, handover, reading, service, AppState};

/// The most one upload may carry in all. Files are read one by one, so
/// this much is never in memory at once.
pub const UPLOAD_BODY_BYTES: usize = 200_000_000;

/// A statement as JSON: 20,000 transactions with long texts.
const BANK_BODY_BYTES: usize = 40_000_000;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/commands", get(commands))
        .route("/search", get(search))
        .route("/receipts", get(list).post(upload).layer(DefaultBodyLimit::max(UPLOAD_BODY_BYTES)))
        .route("/receipts/{id}", get(show).put(update).delete(remove))
        .route("/receipts/{id}/file", get(file))
        .route("/receipts/{id}/einvoice", get(einvoice))
        .route("/receipts/{id}/events", get(events))
        .route("/receipts/{id}/check", post(check))
        .route("/receipts/{id}/set-aside", post(set_aside))
        .route("/receipts/{id}/reopen", post(reopen))
        .route("/receipts/{id}/read", post(read_receipt))
        .route("/receipts/{id}/payments", post(add_payment))
        .route("/receipts/{id}/payments/{payment}", axum::routing::delete(remove_payment))
        .route("/categories", get(categories).post(create_category))
        .route("/categories/{id}", axum::routing::put(update_category))
        .route("/billing/{receipt_id}", get(billed_on).post(bill_on))
        .route("/bank/statements", post(import_bank).layer(DefaultBodyLimit::max(BANK_BODY_BYTES)))
        .route("/bank/transactions", get(bank_transactions))
        .route("/bank/transactions/{id}/matches", post(match_bank).delete(unmatch_bank))
        .route("/bank/transactions/{id}/set-aside", post(set_aside_bank))
        .route("/bank/transactions/{id}/take-back", post(take_back_bank))
        .route("/integrations/{id}", get(integration_state))
        .route("/handovers", get(handovers).post(create_handover))
        .route("/handovers/{id}/zip", get(zip))
}

async fn health(draining: tiny_core::serve::Draining) -> impl IntoResponse {
    HealthResponse::answer("tiny-books", draining)
}

/// tiny-books' slash commands for the search bar (ADR 48).
async fn commands(
    Reader(who): Reader,
    Query(params): Query<tiny_core::commands::CommandsParams>,
) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = vec![C::go("go.receipts", "/", "nav-receipts")];
    if who.manages {
        specs.push(C::go("go.bank", "/bank", "bank-heading"));
        specs.push(C::go("go.categories", "/settings", "settings-categories"));
    }
    if who.require_handovers().is_ok() {
        specs.push(C::go("go.handover", "/handovers", "nav-handovers"));
    }
    specs.retain(|s| tiny_core::features::area_of_path("books", s.path()).is_none_or(|a| tiny_core::features::on(a.id)));
    Json(tiny_ui::command_list(
        "books",
        &[("en", crate::i18n::BOOKS_FTL_EN), ("de", crate::i18n::BOOKS_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn search(State(state): State<AppState>, Reader(who): Reader, Query(p): Query<SearchParams>) -> AppResult<Json<SearchResponse>> {
    let visible = format!("EXISTS (SELECT 1 FROM receipts r WHERE r.id = s.record_id AND r.file_id IS NOT NULL AND {})", who.sql("r"));
    let path = |kind: &str, id: i64| (kind == "receipt").then(|| format!("/receipts/{id}"));
    let hits = tiny_core::search::search(&state.pool, &p, &visible, path).await?;
    Ok(Json(SearchResponse { app: "books".into(), hits }))
}

/// The filters, checked: a wrong one must not read as "nothing there".
pub fn check_params(p: &ListParams) -> AppResult<()> {
    if p.state.as_deref().is_some_and(|s| !STATES.contains(&s)) {
        return Err(AppError::BadRequest(format!("state must be one of {}", STATES.join(", "))));
    }
    if p.month.as_deref().is_some_and(|m| check_month(m).is_err()) {
        return Err(AppError::BadRequest("month must look like 2027-03".into()));
    }
    Ok(())
}

async fn list(State(state): State<AppState>, Reader(who): Reader, Query(p): Query<ListParams>) -> AppResult<Json<ReceiptList>> {
    check_params(&p)?;
    Ok(Json(db::list(&state.pool, &who, &p).await?))
}

/// One file of the form, refused as soon as it is larger than a receipt
/// may be. `None`: a file input that was left empty.
async fn read_file(mut field: Field<'_>) -> Result<Option<(String, Vec<u8>)>, AppError> {
    let broken = || AppError::bad_request_code("upload-broken", tr_en().t("upload-broken"));
    let name = field.file_name().unwrap_or_default().to_string();
    let mut content = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(|_| broken())? {
        // One byte too many is enough for the service to say no.
        let room = (MAX_FILE_BYTES + 1).saturating_sub(content.len());
        content.extend_from_slice(&chunk[..chunk.len().min(room)]);
    }
    Ok((!name.is_empty() || !content.is_empty()).then_some((name, content)))
}

/// Every `file` part of the form becomes a receipt. One that is refused
/// doesn't keep the others out. What happened is returned together with
/// the errors, which the page shows in the reader's language.
pub async fn receive(state: &AppState, who: &Person, mut form: Multipart) -> AppResult<(Vec<Receipt>, Vec<(String, AppError)>)> {
    let broken = || AppError::bad_request_code("upload-broken", tr_en().t("upload-broken"));
    let (mut receipts, mut refused) = (Vec::new(), Vec::new());
    while let Some(field) = form.next_field().await.map_err(|_| broken())? {
        if field.name() != Some("file") {
            continue;
        }
        let Some((name, content)) = read_file(field).await? else {
            continue;
        };
        if receipts.len() + refused.len() >= MAX_FILES {
            let args = vec![("max".to_string(), MAX_FILES.to_string())];
            let message = tr_en().t_code("too-many-files", &args);
            refused.push((name, AppError::bad_request_coded("too-many-files", args, message)));
            break;
        }
        match service::hand_in(state, who, &name, content).await {
            Ok(r) => receipts.push(r),
            Err(e) => refused.push((name, e)),
        }
    }
    if receipts.is_empty() && refused.is_empty() {
        return Err(AppError::bad_request_code("upload-no-file", tr_en().t("upload-no-file")));
    }
    Ok((receipts, refused))
}

/// 200 when at least one file is in; else the first refusal's own status.
async fn upload(State(state): State<AppState>, who: Person, form: Multipart) -> AppResult<Json<Uploaded>> {
    let (receipts, mut refused) = receive(&state, &who, form).await?;
    if receipts.is_empty() {
        return Err(refused.swap_remove(0).1);
    }
    let refused = refused
        .into_iter()
        .map(|(file_name, e)| Refused { file_name, code: e.code().unwrap_or("upload-failed").to_string(), error: e.to_string() })
        .collect();
    Ok(Json(Uploaded { receipts, refused }))
}

async fn show(State(state): State<AppState>, Reader(who): Reader, Path(id): Path<i64>) -> AppResult<Json<Receipt>> {
    Ok(Json(service::get(&state, &who, id).await?))
}

async fn update(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<ReceiptInput>,
) -> AppResult<Json<Receipt>> {
    Ok(Json(service::update(&state, &who, id, input).await?))
}

async fn remove(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<StatusCode> {
    service::delete(&state, &who, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The original. Pictures and PDFs may be shown, also inside our own
/// receipt page; anything else is a download. The browser goes by the
/// type we found, and nothing in the file can run or load anything.
pub async fn file_response(state: &AppState, who: &Person, id: i64) -> AppResult<Response> {
    let r = service::get(state, who, id).await?;
    let content = service::download(state, who, &r).await?;
    let (shown, policy) = match r.content_type.as_str() {
        // No `sandbox` for PDFs: browsers then refuse to show them. Their
        // viewer runs apart from the page anyway.
        "application/pdf" => (true, "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'"),
        "image/jpeg" | "image/png" => (true, "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'; sandbox"),
        _ => (false, "default-src 'none'; frame-ancestors 'none'; sandbox"),
    };
    let disposition = format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if shown { "inline" } else { "attachment" },
        r.file_name.replace(['"', '\\'], "_").chars().filter(char::is_ascii).collect::<String>(),
        tiny_core::web::urlencode(&r.file_name)
    );
    let mut resp = content.into_response();
    let h = resp.headers_mut();
    let value = |s: &str, or: &'static str| HeaderValue::from_str(s).unwrap_or(HeaderValue::from_static(or));
    h.insert(header::CONTENT_TYPE, value(&r.content_type, "application/octet-stream"));
    h.insert(header::CONTENT_DISPOSITION, value(&disposition, "attachment"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(policy));
    if shown {
        // The same as frame-ancestors, for the proxy, which otherwise adds "DENY".
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(resp)
}

async fn file(State(state): State<AppState>, Reader(who): Reader, Path(id): Path<i64>) -> AppResult<Response> {
    file_response(&state, &who, id).await
}

/// What the e-invoice says; 404 when the receipt has none.
async fn einvoice(State(state): State<AppState>, Reader(who): Reader, Path(id): Path<i64>) -> AppResult<Json<EInvoice>> {
    service::get(&state, &who, id).await?;
    let found = db::einvoice(&state.pool, id).await?;
    found.map(Json).ok_or_else(|| AppError::NotFound("this receipt has no e-invoice".into()))
}

async fn events(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<Json<Vec<Event>>> {
    service::get(&state, &who, id).await?;
    Ok(Json(db::events(&state.pool, id).await?))
}

async fn check(State(state): State<AppState>, who: Person, Path(id): Path<i64>, Json(seen): Json<Seen>) -> AppResult<Json<Receipt>> {
    Ok(Json(service::check(&state, &who, id, seen.revision).await?))
}

async fn set_aside(State(state): State<AppState>, who: Person, Path(id): Path<i64>, Json(seen): Json<Seen>) -> AppResult<Json<Receipt>> {
    Ok(Json(service::set_aside(&state, &who, id, seen.revision).await?))
}

async fn reopen(State(state): State<AppState>, who: Person, Path(id): Path<i64>, Json(seen): Json<Seen>) -> AppResult<Json<Receipt>> {
    Ok(Json(service::reopen(&state, &who, id, seen.revision).await?))
}

/// Send the file to the provider and return what it read (ADR 103).
async fn read_receipt(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<ReadReceipt>,
) -> AppResult<Json<ReadSuggestion>> {
    Ok(Json(reading::read(&state, &who, id, &input).await?))
}

/// How reading receipts stands, for tiny-auth's overview. Says nothing about
/// receipts or people.
async fn integration_state(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<tiny_core::integrations::SetupState>> {
    if id != tiny_core::integrations::RECEIPT_READING {
        return Err(AppError::NotFound(format!("integration {id}")));
    }
    Ok(Json(reading::state_of(&state).await?))
}

async fn add_payment(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<NewPayment>,
) -> AppResult<Json<Receipt>> {
    Ok(Json(service::add_payment(&state, &who, id, &input).await?))
}

async fn remove_payment(State(state): State<AppState>, who: Person, Path((id, payment)): Path<(i64, i64)>) -> AppResult<Json<Receipt>> {
    Ok(Json(service::remove_payment(&state, &who, id, payment).await?))
}

async fn categories(State(state): State<AppState>, _who: Reader) -> AppResult<Json<Vec<Category>>> {
    Ok(Json(db::categories(&state.pool).await?))
}

async fn create_category(
    State(state): State<AppState>,
    who: Person,
    Json(input): Json<CategoryInput>,
) -> AppResult<(StatusCode, Json<Category>)> {
    Ok((StatusCode::CREATED, Json(service::create_category(&state, &who, &input).await?)))
}

async fn update_category(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<CategoryInput>,
) -> AppResult<Json<Category>> {
    Ok(Json(service::update_category(&state, &who, id, &input).await?))
}

// ---- Bank (ADR 98) ----

async fn import_bank(State(state): State<AppState>, who: Person, Json(input): Json<BankStatement>) -> AppResult<Json<BankImported>> {
    Ok(Json(bank::import(&state, &who, &input).await?))
}

/// Where a receipt this person sees is billed, or `null`.
async fn billed_on(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<Json<Option<BilledOn>>> {
    service::get(&state, &who, id).await?;
    Ok(Json(billing::billed(&state, &who, id).await?))
}

async fn bill_on(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<BillOn>,
) -> AppResult<(StatusCode, Json<BilledOn>)> {
    Ok((StatusCode::CREATED, Json(billing::bill(&state, &who, id, &input).await?)))
}

async fn bank_transactions(
    State(state): State<AppState>,
    who: Person,
    Query(p): Query<ListBankTransactions>,
) -> AppResult<Json<Vec<BankTransaction>>> {
    let limit = p.limit.unwrap_or(200).clamp(1, 1000) as usize;
    Ok(Json(bank::list(&state, &who, bank::view(&p.view)?, limit).await?))
}

async fn match_bank(
    State(state): State<AppState>,
    who: Person,
    Path(id): Path<i64>,
    Json(input): Json<MatchTransaction>,
) -> AppResult<Json<Vec<BankMatch>>> {
    bank::assign(&state, &who, id, &input).await?;
    Ok(Json(bank::matches(&state.pool, &[id]).await?.remove(&id).unwrap_or_default()))
}

async fn unmatch_bank(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<StatusCode> {
    bank::undo(&state, &who, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_aside_bank(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<StatusCode> {
    bank::transaction(&state, &who, id).await?;
    if bank::set_aside(&state, &who, &[id]).await? == 0 {
        return Err(validation_err(ValidationError::new("bank-already-matched")));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn take_back_bank(State(state): State<AppState>, who: Person, Path(id): Path<i64>) -> AppResult<StatusCode> {
    bank::take_back(&state, &who, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Handover (ADR 88) ----

async fn handovers(State(state): State<AppState>, Reader(who): Reader) -> AppResult<Json<Vec<Handover>>> {
    Ok(Json(handover::list(&state, &who).await?))
}

async fn create_handover(
    State(state): State<AppState>,
    who: Person,
    Json(input): Json<NewHandover>,
) -> AppResult<(StatusCode, Json<Handover>)> {
    Ok((StatusCode::CREATED, Json(handover::create(&state, &who, &input.month).await?)))
}

async fn zip(State(state): State<AppState>, Reader(who): Reader, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    zip_response(&state, &who, &headers, id).await
}

/// The ZIP, in the language of who asks. It is complete before the first
/// byte goes out, so a download never ends in the middle of an error.
pub async fn zip_response(state: &AppState, who: &Person, headers: &HeaderMap, id: i64) -> AppResult<Response> {
    let zip = handover::zip(state, who, id, &crate::i18n::tr(headers), &Fmt::from_headers(headers)).await?;
    let body = axum::body::Body::from_stream(tokio_util::io::ReaderStream::new(tokio::fs::File::from_std(zip.file)));
    let mut resp = body.into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(zip.size));
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", zip.name)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(resp)
}
