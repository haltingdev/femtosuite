//! REST API (JSON) mounted under /api/v1.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};
use tiny_core::health::HealthResponse;
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_wiki_api::*;

use crate::access::Reader;
use crate::{db, service, AppState};

/// The caller as stored by the auth middleware.
pub type CallerExt = Option<axum::Extension<Caller>>;

pub fn caller(c: &CallerExt) -> Option<&Caller> {
    c.as_ref().map(|c| &c.0)
}

/// Every route here needs a signed-in user, another app, or dev mode;
/// a public caller (share link paths never reach here) is refused.
fn require_reader(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(Caller::Public) | None => Err(AppError::Unauthorized("authentication required".into())),
        _ => Ok(()),
    }
}

/// Page reads for this caller (ADR 37).
pub async fn reader(state: &AppState, c: &CallerExt) -> AppResult<Reader> {
    Ok(Reader::new(&state.pool, caller(c)).await?)
}

/// Guests read and write pages shared with them, but don't hand out
/// public links or change who sees a page.
pub fn require_member(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(c) if c.is_guest() => Err(AppError::Forbidden("not for guests".into())),
        _ => Ok(()),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/pages", get(list_pages).post(create_page))
        .route("/pages/{id}", get(get_page).put(update_page).delete(delete_page))
        .route("/pages/{id}/append", post(append_to_page))
        .route("/pages/{id}/access", axum::routing::put(set_access))
        .route("/pages/{id}/revisions", get(list_revisions))
        .route("/pages/{id}/revisions/{rev}", get(get_revision))
        .route("/pages/{id}/revisions/{rev}/restore", post(restore_revision))
        .route("/pages/{id}/share-links", get(list_share_links).post(create_share_link))
        .route("/pages/{id}/share-links/{link}", axum::routing::delete(revoke_share_link))
        .route("/backlinks", get(backlinks))
        .route("/search", get(search))
        .route("/commands", get(commands))
        .route("/trash", get(list_trash))
        .route("/trash/{id}/restore", post(restore_from_trash))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-wiki", draining)
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("page not found".into()),
        other => other.into(),
    }
}

async fn list_pages(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<PageSummary>>> {
    require_reader(&c)?;
    Ok(Json(reader(&state, &c).await?.list_pages().await?))
}

async fn get_page(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    Ok(Json(reader(&state, &c).await?.get_page(id).await?))
}

async fn create_page(State(state): State<AppState>, c: CallerExt, Json(input): Json<CreatePage>) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    if !reader(&state, &c).await?.sees_parent(input.parent_id) {
        return Err(AppError::NotFound("page not found".into()));
    }
    Ok(Json(service::create(&state, &input, &service::author(caller(&c))).await?))
}

async fn update_page(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdatePage>,
) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let input = UpdatePage { parent_id: r.resolve_parent(page.parent_id, input.parent_id)?, ..input };
    service::update(&state, id, &input, &service::author(caller(&c))).await.map(Json).map_err(service::save_err)
}

async fn append_to_page(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<AppendToPage>,
) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    Ok(Json(service::append(&state, &r, id, &input, &service::author(caller(&c))).await?))
}

/// Deleting moves the page to the trash; admins only (wiki plan).
async fn delete_page(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    let r = reader(&state, &c).await?;
    r.check(id)?;
    let by = service::author(caller(&c));
    service::trash(&state, id, &by).await.map_err(|e| service::trash_err(e, &r, &crate::i18n::tr_en()))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_revisions(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<RevisionSummary>>> {
    require_reader(&c)?;
    Ok(Json(reader(&state, &c).await?.list_revisions(id).await?))
}

async fn get_revision(State(state): State<AppState>, c: CallerExt, Path((id, rev)): Path<(i64, i64)>) -> AppResult<Json<Revision>> {
    require_reader(&c)?;
    Ok(Json(reader(&state, &c).await?.get_revision(id, rev).await?))
}

/// Restore an old revision: saved as a new revision on top.
async fn restore_revision(State(state): State<AppState>, c: CallerExt, Path((id, rev)): Path<(i64, i64)>) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    let r = reader(&state, &c).await?;
    let page = r.get_page(id).await?;
    let old = r.get_revision(id, rev).await?;
    let input = UpdatePage {
        title: old.title,
        body: old.body,
        parent_id: page.parent_id,
        is_template: page.is_template,
        note: crate::i18n::tr_en().t_var("revision-restored-note", "id", rev),
        base_revision_id: page.revision_id,
    };
    service::update(&state, id, &input, &service::author(caller(&c))).await.map(Json).map_err(service::save_err)
}

async fn backlinks(State(state): State<AppState>, c: CallerExt, Query(q): Query<BacklinksParams>) -> AppResult<Json<Vec<Backlink>>> {
    require_reader(&c)?;
    let target =
        SuiteRef::parse(&q.target).ok_or_else(|| AppError::bad_request_code("target-invalid", crate::i18n::tr_en().t("target-invalid")))?;
    // A wiki page is also linked by its title.
    let r = reader(&state, &c).await?;
    let title_key = if target.app == "wiki" {
        r.get_page(target.id).await.ok().map(|p| format!("wiki:title:{}", p.title.trim().to_lowercase()))
    } else {
        None
    };
    Ok(Json(r.backlinks(&target.to_string(), title_key.as_deref()).await?))
}

/// The wiki's part of the suite-wide search (plan search.md): only
/// pages the reader sees.
pub async fn search_pages(state: &AppState, r: &Reader, params: &SearchParams) -> Result<SearchResponse, sqlx::Error> {
    // `/p/{id}` redirects to the page's current slug.
    let hits = tiny_core::search::search(&state.pool, &params.q, params.limit(), "1", |kind, id| {
        (kind == "page" && r.sees(id)).then(|| page_path(id, ""))
    })
    .await?;
    Ok(SearchResponse { app: "wiki".into(), hits })
}

/// The wiki's slash commands for the search bar (ADR 48).
async fn commands(c: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if require_reader(&c).is_ok() {
        specs.push(C::new("page.new", "/new").with_title());
        specs.push(C::go("go.pages", "/pages", "nav-pages"));
    }
    Json(tiny_ui::command_list(
        "wiki",
        &[("en", crate::i18n::WIKI_FTL_EN), ("de", crate::i18n::WIKI_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn search(State(state): State<AppState>, c: CallerExt, Query(q): Query<SearchParams>) -> AppResult<Json<SearchResponse>> {
    require_reader(&c)?;
    let r = reader(&state, &c).await?;
    Ok(Json(search_pages(&state, &r, &q).await?))
}

async fn list_share_links(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<ShareLink>>> {
    require_reader(&c)?;
    require_member(&c)?;
    Ok(Json(reader(&state, &c).await?.list_share_links(id).await?))
}

async fn create_share_link(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<CreateShareLink>,
) -> AppResult<Json<ShareLink>> {
    require_reader(&c)?;
    require_member(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    reader(&state, &c).await?.check(id)?;
    let by = service::author(caller(&c));
    let link = db::create_share_link(&state.pool, id, &by, input.expires_on.as_deref()).await?;
    tracing::info!(target: "audit", log = "audit", event = "share_link.created", page_id = id, link_id = link.id, by = %by);
    Ok(Json(link))
}

async fn revoke_share_link(
    State(state): State<AppState>,
    c: CallerExt,
    Path((id, link)): Path<(i64, i64)>,
    _h: HeaderMap,
) -> AppResult<StatusCode> {
    require_reader(&c)?;
    require_member(&c)?;
    reader(&state, &c).await?.check(id)?;
    db::revoke_share_link(&state.pool, id, link).await.map_err(not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "share_link.revoked", page_id = id, link_id = link, by = %service::author(caller(&c)));
    Ok(StatusCode::NO_CONTENT)
}

async fn list_trash(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<PageSummary>>> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    let r = reader(&state, &c).await?;
    let rows: Vec<PageSummary> = sqlx::query_as(
        "SELECT id, parent_id, title, slug, is_template, updated_at, updated_by FROM pages WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows.into_iter().filter(|p| r.sees(p.id)).collect()))
}

async fn restore_from_trash(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Page>> {
    tiny_auth_client::require_capability(caller(&c), "wiki.pages.delete")?;
    reader(&state, &c).await?.check(id)?;
    db::restore_page(&state.pool, id).await.map_err(not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "page.restored", page_id = id, by = %service::author(caller(&c)));
    Ok(Json(reader(&state, &c).await?.get_page(id).await?))
}

async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<PageAccess>,
) -> AppResult<Json<Page>> {
    require_reader(&c)?;
    let Some(who) = caller(&c) else {
        return Err(AppError::Unauthorized("authentication required".into()));
    };
    match service::set_access(&state, who, id, &input.group_ids).await {
        Ok(page) => Ok(Json(page)),
        Err(service::AccessError::App(e)) => Err(e),
        Err(service::AccessError::Code(code, args)) => Err(AppError::bad_request_code(code, crate::i18n::tr_en().t_code(code, &args))),
    }
}
