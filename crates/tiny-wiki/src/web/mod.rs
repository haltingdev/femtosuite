//! Server-rendered web UI (Askama + HTMX, ADR 2). Every form also works
//! without JavaScript.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_wiki_api::*;

use crate::access::Reader;
use crate::api::{caller, reader, CallerExt};
use crate::db::{self, SaveError};
use crate::i18n::tr;
use crate::{service, starters, AppState};

mod pages;
mod views;

use pages::*;
pub(crate) use views::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/search", get(search_page))
        .route("/pages", get(all_pages))
        .route("/new", get(new_page).post(create_page))
        .route("/p/{key}", get(view_page))
        .route("/p/{key}/edit", get(edit_page).post(save_page))
        .route("/p/{key}/autosave", post(autosave_page))
        .route("/p/{key}/move", post(move_page))
        .route("/p/{key}/template", post(set_template))
        .route("/p/{key}/access", post(set_access))
        .route("/p/{key}/history", get(history))
        .route("/p/{key}/revisions/{rev}", get(view_revision))
        .route("/p/{key}/revisions/{rev}/restore", post(restore_revision))
        .route("/p/{key}/share", get(share_page).post(create_share))
        .route("/p/{key}/share/{link}/revoke", post(revoke_share))
        // A refused trash answers with the page under this address, so a
        // reload of it (a GET) goes back to the page.
        .route("/p/{key}/delete", post(delete_page).get(|Path(key): Path<String>| async move { Redirect::to(&format!("/p/{key}")) }))
        .route("/trash", get(trash))
        .route("/trash/{id}/restore", post(restore_from_trash))
        .route("/web/preview", post(preview))
        .route("/web/sidebar", get(sidebar))
        .route("/web/link-search", get(link_search))
        .route("/web/link-labels", post(link_labels))
        .route("/s/{token}", get(public_page))
        .route("/static/wiki.js", get(wiki_js))
        .route("/static/editor.js", get(editor_js))
        .route("/static/editor.css", get(editor_css))
}

// ---- Helpers ----

pub(crate) struct HtmlTemplate<T>(pub T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

/// `/p/{id}` or `/p/{id}-{slug}`: the id decides.
fn page_id(key: &str) -> AppResult<i64> {
    key.split('-').next().and_then(|id| id.parse().ok()).ok_or_else(|| AppError::NotFound("page not found".into()))
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("page not found".into()),
        other => other.into(),
    }
}

fn can_delete(c: &CallerExt) -> bool {
    caller(c).is_some_and(|c| c.can("wiki.pages.delete"))
}

/// Pages need a reader; a public caller only reaches `/s/…`.
fn require_reader(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(Caller::Public) | None => Err(AppError::Unauthorized("authentication required".into())),
        _ => Ok(()),
    }
}

/// Today in the server's calendar (share link expiry).
pub(crate) fn today() -> String {
    tiny_core::fmt::tz().to_datetime(jiff::Timestamp::now()).date().to_string()
}

/// The small editor helper (toolbar, tab key, unsaved-changes guard).
pub const WIKI_JS: &str = include_str!("../../assets/wiki.js");

async fn wiki_js() -> Response {
    ([(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")], WIKI_JS).into_response()
}

/// The rich Markdown editor (Milkdown Crepe), built from `editor/` and
/// vendored: `cd crates/tiny-wiki/editor && npm ci && npm run build`.
pub const EDITOR_JS: &str = include_str!("../../assets/editor.js");
pub const EDITOR_CSS: &str = include_str!("../../assets/editor.css");
/// Changes with the bundle, for `?v=` on its URLs (cached for a year).
pub static EDITOR_VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (EDITOR_JS, EDITOR_CSS).hash(&mut h);
    format!("{:x}", h.finish())
});

const IMMUTABLE: &str = "public, max-age=31536000, immutable";

async fn editor_js() -> Response {
    use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
    ([(CONTENT_TYPE, "text/javascript; charset=utf-8"), (CACHE_CONTROL, IMMUTABLE)], EDITOR_JS).into_response()
}

async fn editor_css() -> Response {
    use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
    ([(CONTENT_TYPE, "text/css; charset=utf-8"), (CACHE_CONTROL, IMMUTABLE)], EDITOR_CSS).into_response()
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
pub(crate) struct SearchTemplate {
    tr: Tr,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<tiny_ui::search::SearchQuery>,
) -> AppResult<HtmlTemplate<SearchTemplate>> {
    require_reader(&c)?;
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), q: q.q, results }))
}
