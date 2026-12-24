//! Web UI: Order sources (ADR 18).

use super::*;

// ---- Order sources (ADR 18) ----

pub(super) struct SourceRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) mode_label: String,
    pub(super) base_url: String,
    pub(super) has_fetch_token: bool,
    pub(super) enabled: bool,
    pub(super) can_fetch: bool,
    pub(super) can_push: bool,
    pub(super) ingest_url: String,
}

#[derive(Template)]
#[template(path = "sources.html")]
pub(super) struct SourcesTemplate {
    pub(super) tr: Tr,
    pub(super) sources: Vec<SourceRow>,
    pub(super) has_sources: bool,
    pub(super) flash: FlashView,
    pub(super) new_token: NewTokenView,
}

/// An ingest token that was just made. Only its hash is stored, so the
/// response to making it is the one place it can be shown.
pub(super) struct NewTokenView {
    pub(super) show: bool,
    /// What happened: the source was added, or got a new token.
    pub(super) message: String,
    pub(super) ingest_url: String,
    pub(super) token: String,
}

impl NewTokenView {
    fn none() -> Self {
        Self { show: false, message: String::new(), ingest_url: String::new(), token: String::new() }
    }
}

/// The token of a source added in the modal. It closes with a plain
/// link to the list, which doesn't have the new source yet.
#[derive(Template)]
#[template(path = "source_token_modal.html")]
pub(super) struct SourceTokenModalTemplate {
    pub(super) tr: Tr,
    pub(super) new_token: NewTokenView,
}

/// A page that shows a token must not be kept by the browser or a proxy.
fn not_stored(mut resp: Response) -> Response {
    resp.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("private, no-store"));
    resp
}

pub(super) struct SourceFormView {
    pub(super) action: String,
    pub(super) in_modal: bool,
    pub(super) is_edit: bool,
    pub(super) title: String,
    pub(super) name: String,
    pub(super) base_url: String,
    pub(super) has_fetch_token: bool,
    pub(super) mode_options: Vec<SelectOption>,
    pub(super) enabled: bool,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) has_error: bool,
    pub(super) error: String,
    pub(super) ingest_url: String,
}

/// The browser-reachable ingest URL for a source, built from the
/// request's Host header.
pub(super) fn ingest_url(headers: &HeaderMap, id: i64) -> String {
    let host = headers.get(axum::http::header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("127.0.0.1:3002");
    format!("http://{host}/api/v1/sources/{id}/ingest")
}

pub(super) fn blank_source_form(action: &str, next: &str, in_modal: bool, tr: &Tr) -> SourceFormView {
    SourceFormView {
        action: action.to_string(),
        in_modal,
        is_edit: false,
        title: tr.t("source-add"),
        name: String::new(),
        base_url: String::new(),
        has_fetch_token: false,
        mode_options: opts_enum(tiny_orders_api::SOURCE_MODES, tiny_orders_api::SOURCE_MODE_FETCH, tr, "mode"),
        enabled: true,
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        has_error: false,
        error: String::new(),
        ingest_url: String::new(),
    }
}

pub(super) fn edit_source_form(
    source: &db::OrderSourceRow,
    headers: &HeaderMap,
    next: &str,
    in_modal: bool,
    error: String,
    tr: &Tr,
) -> SourceFormView {
    SourceFormView {
        action: format!("/sources/{}/edit", source.id),
        in_modal,
        is_edit: true,
        title: tr.t_var("source-edit-heading", "name", source.name.clone()),
        name: source.name.clone(),
        base_url: source.base_url.clone(),
        has_fetch_token: !source.fetch_token.is_empty(),
        mode_options: opts_enum(tiny_orders_api::SOURCE_MODES, &source.mode, tr, "mode"),
        enabled: source.enabled,
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        has_error: !error.is_empty(),
        error,
        ingest_url: ingest_url(headers, source.id),
    }
}

#[derive(Deserialize)]
pub(super) struct SourceFormInput {
    pub(super) name: String,
    #[serde(default)]
    pub(super) base_url: String,
    #[serde(default)]
    pub(super) fetch_token: String,
    #[serde(default)]
    pub(super) clear_fetch_token: Option<String>,
    #[serde(default)]
    pub(super) mode: String,
    #[serde(default)]
    pub(super) enabled: Option<String>,
    #[serde(default)]
    pub(super) next: Option<String>,
}

impl SourceFormInput {
    pub(super) fn to_contract(&self, is_edit: bool) -> OrderSourceInput {
        // Write-only token semantics (ADR 18): blank keeps the stored
        // token on edit; the clear checkbox empties it.
        let fetch_token = if self.clear_fetch_token.is_some() {
            Some(String::new())
        } else if self.fetch_token.trim().is_empty() {
            if is_edit {
                None
            } else {
                Some(String::new())
            }
        } else {
            Some(self.fetch_token.trim().to_string())
        };
        OrderSourceInput {
            name: self.name.clone(),
            base_url: self.base_url.clone(),
            fetch_token,
            mode: if self.mode.is_empty() { tiny_orders_api::SOURCE_MODE_FETCH.to_string() } else { self.mode.clone() },
            enabled: self.enabled.is_some(),
        }
    }
}

pub(super) async fn sources_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(flash): Query<FlashParams>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let tr = tr(&headers);
    render_sources_page(&state, &headers, flash_view(&flash, &tr), NewTokenView::none()).await
}

async fn render_sources_page(state: &AppState, headers: &HeaderMap, flash: FlashView, new_token: NewTokenView) -> AppResult<Response> {
    let tr = tr(headers);
    let rows: Vec<SourceRow> = db::list_sources(&state.pool)
        .await?
        .iter()
        .map(|s| SourceRow {
            id: s.id,
            name: s.name.clone(),
            mode_label: tr.t_enum("mode", &s.mode),
            base_url: s.base_url.clone(),
            has_fetch_token: !s.fetch_token.is_empty(),
            enabled: s.enabled,
            can_fetch: s.can_fetch(),
            can_push: s.can_push(),
            ingest_url: ingest_url(headers, s.id),
        })
        .collect();
    let has_sources = !rows.is_empty();
    Ok(HtmlTemplate(SourcesTemplate { tr, sources: rows, has_sources, flash, new_token }).into_response())
}

/// `GET /sources/new`: the Add-source form, in a modal (HTMX) or as a
/// full page.
pub(super) async fn new_source(caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let in_modal = is_htmx(&headers);
    let tr = tr(&headers);
    let form = blank_source_form("/sources/new", "/sources", in_modal, &tr);
    Ok(if in_modal {
        HtmlTemplate(SourceEditModalTemplate { tr, form }).into_response()
    } else {
        HtmlTemplate(SourceEditPageTemplate { form, tr }).into_response()
    })
}

pub(super) async fn create_source_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(input): Form<SourceFormInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let in_modal = is_htmx(&headers);
    let tr = tr(&headers);
    let contract = input.to_contract(false);
    let checked = match contract.validate() {
        Ok(()) => external::check_address(&contract, state.internal_hosts).await,
        Err(e) => Err(e),
    };
    if let Err(e) = checked {
        let mut form = blank_source_form("/sources/new", "/sources", in_modal, &tr);
        form.name = input.name.clone();
        form.base_url = input.base_url.clone();
        form.mode_options = opts_enum(tiny_orders_api::SOURCE_MODES, &contract.mode, &tr, "mode");
        form.enabled = contract.enabled;
        form.has_error = true;
        form.error = tr.t_code(e.code, &e.args);
        return Ok(if in_modal {
            HtmlTemplate(SourceEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(SourceEditPageTemplate { form, tr }).into_response()
        });
    }
    let (source, token) = db::create_source(
        &state.pool,
        &contract.name,
        &contract.base_url,
        contract.fetch_token.as_deref().unwrap_or(""),
        &contract.mode,
        contract.enabled,
    )
    .await?;
    let added = tr.t_var("source-added-notice", "name", source.name.clone());
    // A source nothing is pushed to has no use for its token; if that
    // changes, a new one is made.
    if !source.can_push() {
        return Ok(redirect_response(&headers, &format!("/sources?notice={}", urlencode(&added))));
    }
    // No redirect: this response is the only one that can show the token.
    let new_token = NewTokenView { show: true, message: added, ingest_url: ingest_url(&headers, source.id), token };
    let flash = FlashView { show: false, is_error: false, message: String::new() };
    Ok(not_stored(if in_modal {
        HtmlTemplate(SourceTokenModalTemplate { tr, new_token }).into_response()
    } else {
        render_sources_page(&state, &headers, flash, new_token).await?
    }))
}

#[derive(Deserialize)]
pub(super) struct SourceEditQuery {
    pub(super) next: Option<String>,
}

pub(super) async fn edit_source(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<SourceEditQuery>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let source = db::get_source(&state.pool, id).await?;
    let next = safe_next(&query.next.or_else(|| Some("/sources".to_string())));
    let in_modal = is_htmx(&headers);
    let tr = tr(&headers);
    let form = edit_source_form(&source, &headers, &next, in_modal, String::new(), &tr);
    Ok(if in_modal {
        HtmlTemplate(SourceEditModalTemplate { tr, form }).into_response()
    } else {
        HtmlTemplate(SourceEditPageTemplate { form, tr }).into_response()
    })
}

#[derive(Template)]
#[template(path = "source_edit_modal.html")]
pub(super) struct SourceEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: SourceFormView,
}

#[derive(Template)]
#[template(path = "source_edit.html")]
pub(super) struct SourceEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: SourceFormView,
}

pub(super) async fn save_source_edit(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<SourceFormInput>,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let source = db::get_source(&state.pool, id).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let tr = tr(&headers);
    let contract = input.to_contract(true);
    let checked = match contract.validate() {
        Ok(()) => external::check_address(&contract, state.internal_hosts).await,
        Err(e) => Err(e),
    };
    if let Err(e) = checked.and_then(|()| external::check_token_stays(&source, &contract)) {
        let mut form = edit_source_form(&source, &headers, &next, in_modal, tr.t_code(e.code, &e.args), &tr);
        form.name = input.name.clone();
        form.base_url = input.base_url.clone();
        form.mode_options = opts_enum(tiny_orders_api::SOURCE_MODES, &contract.mode, &tr, "mode");
        form.enabled = contract.enabled;
        return Ok(if in_modal {
            HtmlTemplate(SourceEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(SourceEditPageTemplate { form, tr }).into_response()
        });
    }
    db::update_source(
        &state.pool,
        id,
        &contract.name,
        &contract.base_url,
        contract.fetch_token.as_deref(),
        &contract.mode,
        contract.enabled,
    )
    .await?;
    Ok(redirect_response(&headers, &next))
}

pub(super) async fn rotate_source_token_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let (source, token) = external::rotate_ingest_token(&state.pool, id, &caller).await?;
    let message = tr(&headers).t_var("source-token-rotated-notice", "name", source.name);
    // No redirect: this response is the only one that can show the token.
    let new_token = NewTokenView { show: true, message, ingest_url: ingest_url(&headers, id), token };
    let flash = FlashView { show: false, is_error: false, message: String::new() };
    Ok(not_stored(render_sources_page(&state, &headers, flash, new_token).await?))
}

pub(super) async fn delete_source_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let source = db::get_source(&state.pool, id).await?;
    db::delete_source(&state.pool, id).await?;
    let tr = tr(&headers);
    Ok(redirect_response(
        &headers,
        &format!("/sources?notice={}", urlencode(&tr.t_var("source-deleted-notice", "name", source.name.clone()))),
    ))
}

pub(super) async fn sync_source_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::require_capability(&caller, "orders.sources.manage")?;
    let source = db::get_source(&state.pool, id).await?;
    match external::sync_source(&state.pool, &state.crm, state.internal_hosts, &source).await {
        Ok(report) => Ok(redirect_response(
            &headers,
            &format!("/sources?created={}&updated={}&failed={}", report.created, report.updated, report.errors.len()),
        )),
        Err(e) => {
            let msg = match &e {
                AppError::BadRequest(m) => m.clone(),
                other => format!("{other:?}"),
            };
            Ok(redirect_response(&headers, &format!("/sources?error={}", urlencode(&msg))))
        }
    }
}
