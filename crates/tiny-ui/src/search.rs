//! # Suite-wide search (plan `docs/plans/search.md`)
//!
//! The search bar in every app's navbar asks **every available app**
//! (`GET /api/v1/search`) in parallel and shows the answers grouped by
//! app:
//!
//! - `/web/search?q=` (mounted by [`crate::suite_routes`]) renders the
//!   live dropdown, a few hits per app;
//! - each app mounts `/search?q=` with its own base template around
//!   [`results_html`], the full results page.
//!
//! The query goes out with the **user's own session token**, never the
//! stack secret, so every app answers with the user's permissions (the
//! CRM's per-mailbox ticket visibility, ADR 32). An app that is down or
//! slower than [`TIMEOUT`] is left out and named in a note.
//!
//! Also here: the "In the wiki" panel ([`wiki_mentions`]) that lists the
//! wiki pages linking to a record, loaded lazily on record pages.

use std::time::Duration;

use askama::Template;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use tiny_core::config::SuiteApp;
use tiny_core::i18n::{resolve_locale, Tr};
use tiny_core::search::{SearchHit, SearchResponse, SnippetPart};

/// How long one app may take to answer.
pub const TIMEOUT: Duration = Duration::from_millis(1500);
/// Hits per app in the dropdown.
const DROPDOWN_PER_APP: i64 = 4;
/// Hits per app on the results page.
const PAGE_PER_APP: i64 = 25;
/// Shortest query that is sent out.
const MIN_CHARS: usize = 2;
/// Apps without a search of their own: tiny-time, whose entries are
/// private, and tiny-mail until it shows mail.
const NOT_SEARCHED: &[&str] = &["auth", "time", "mail"];

pub(crate) fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(TIMEOUT).build().expect("reqwest client builds"))
}

/// GET a suite app's JSON API with the user's token.
pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(url: String, token: Option<&str>) -> Option<T> {
    let mut req = http().get(url);
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json().await.ok()
}

/// The app is down, too slow, or answered with an error.
#[derive(Debug)]
pub struct NoAnswer;

/// Asks a suite app's JSON API (`path` with its query) with the user's
/// token, within [`TIMEOUT`]. An app that turns the caller away (403: a
/// guest in an app not open to guests, plan permissions.md) has simply
/// nothing for them, `None`; only a failure counts as no answer.
pub async fn ask<T: serde::de::DeserializeOwned>(base: &str, path: &str, token: Option<&str>) -> Result<Option<T>, NoAnswer> {
    if !tiny_core::availability::is_available(base).await {
        return Err(NoAnswer);
    }
    let mut req = http().get(format!("{base}{path}"));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.map_err(|_| NoAnswer)?;
    if resp.status() == reqwest::StatusCode::FORBIDDEN {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(NoAnswer);
    }
    resp.json().await.map(Some).map_err(|_| NoAnswer)
}

/// One app's results, ready for the templates.
pub struct AppHits {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub hits: Vec<HitView>,
}

pub struct HitView {
    pub url: String,
    pub title_parts: Vec<SnippetPart>,
    /// Translated kind, e.g. "Contact".
    pub kind: String,
    pub snippet: Vec<SnippetPart>,
    /// The record as `app:kind:id` (wiki link syntax, ADR 34).
    pub target: String,
}

/// Ask every available app. Returns the apps with hits (registry order)
/// and the names of apps that could not be asked.
pub async fn fan_out(headers: &HeaderMap, q: &str, per_app: i64, tr: &Tr) -> (Vec<AppHits>, Vec<String>) {
    let token = tiny_core::web::session_token(headers);
    let apps: Vec<SuiteApp> = tiny_core::config::visible_apps().into_iter().filter(|a| !NOT_SEARCHED.contains(&a.id)).collect();
    let mut set = tokio::task::JoinSet::new();
    for (i, app) in apps.iter().enumerate() {
        let path = format!("/api/v1/search?q={}&limit={per_app}", tiny_core::web::urlencode(q));
        let base = app.url.clone();
        let token = token.clone();
        set.spawn(async move {
            let answer = ask::<SearchResponse>(&base, &path, token.as_deref()).await;
            (i, answer.ok().map(|r| r.map(|r| r.hits).unwrap_or_default()))
        });
    }
    let mut answers: Vec<Option<Vec<SearchHit>>> = (0..apps.len()).map(|_| None).collect();
    while let Some(Ok((i, r))) = set.join_next().await {
        answers[i] = r;
    }
    let mut groups = Vec::new();
    let mut missing = Vec::new();
    for (app, answer) in apps.into_iter().zip(answers) {
        match answer {
            None => missing.push(app.name.to_string()),
            Some(hits) if hits.is_empty() => {}
            Some(hits) => groups.push(AppHits {
                id: app.id.to_string(),
                name: app.name.to_string(),
                icon: app.icon.to_string(),
                hits: hits
                    .into_iter()
                    .map(|h| HitView {
                        target: format!("{}:{}:{}", app.id, h.kind, h.id),
                        url: format!("{}{}", app.public_url, h.path),
                        kind: tr.t(&format!("search-kind-{}", h.kind)),
                        title_parts: h.title_parts,
                        snippet: h.snippet,
                    })
                    .collect(),
            }),
        }
    }
    (groups, missing)
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    /// Recently used commands (`app:id,…`), sent by nav.js from the
    /// browser's storage (ADR 48).
    #[serde(default)]
    pub recent: String,
}

#[derive(Template)]
#[template(path = "search_dropdown.html")]
struct DropdownTemplate {
    tr: Tr,
    q: String,
    groups: Vec<AppHits>,
    missing: Vec<String>,
}

/// The live dropdown under the search bar (HTMX partial). Mount at
/// `/web/search` (done by [`crate::suite_routes`]).
pub async fn search_dropdown(headers: HeaderMap, Query(query): Query<SearchQuery>) -> Response {
    // A line starting with `/` is a command (ADR 48).
    if let Some(line) = query.q.trim_start().strip_prefix('/') {
        return crate::commands::commands_dropdown(&headers, line, &query.recent).await;
    }
    let q = query.q.trim().to_string();
    if q.chars().count() < MIN_CHARS || tiny_core::search::fts_query(&q).is_none() {
        return Html(String::new()).into_response();
    }
    let tr = crate::suite_tr(resolve_locale(&headers));
    let (groups, missing) = fan_out(&headers, &q, DROPDOWN_PER_APP, &tr).await;
    render(DropdownTemplate { tr, q, groups, missing })
}

#[derive(Template)]
#[template(path = "search_results.html")]
struct ResultsTemplate {
    tr: Tr,
    q: String,
    too_short: bool,
    groups: Vec<AppHits>,
    missing: Vec<String>,
    total: usize,
}

/// The full results, as HTML for an app's `/search` page.
pub async fn results_html(headers: &HeaderMap, q: &str) -> String {
    let q = q.trim().to_string();
    let tr = crate::suite_tr(resolve_locale(headers));
    let too_short = q.chars().count() < MIN_CHARS || tiny_core::search::fts_query(&q).is_none();
    let (groups, missing) = if too_short { (Vec::new(), Vec::new()) } else { fan_out(headers, &q, PAGE_PER_APP, &tr).await };
    let total = groups.iter().map(|g| g.hits.len()).sum();
    ResultsTemplate { tr, q, too_short, groups, missing, total }.render().unwrap_or_else(|e| format!("search template error: {e}"))
}

#[derive(Template)]
#[template(path = "search_bar.html")]
struct SearchBarTemplate<'a> {
    tr: &'a Tr,
}

/// The search bar's markup, for every app's navbar (one copy for the
/// suite). In a base template: `{{ tiny_ui::search_bar(tr)|safe }}`.
pub fn search_bar(tr: &Tr) -> String {
    SearchBarTemplate { tr }.render().unwrap_or_default()
}

#[derive(Deserialize)]
pub struct MentionsQuery {
    pub target: String,
}

#[derive(Template)]
#[template(path = "wiki_mentions.html")]
struct MentionsTemplate {
    tr: Tr,
    pages: Vec<(String, String)>,
}

/// "In the wiki": the wiki pages that link to a record. Record pages
/// load it lazily:
///
/// ```html
/// <div hx-get="/web/wiki-mentions?target=crm:contact:12" hx-trigger="load" hx-swap="outerHTML"></div>
/// ```
///
/// Answers with nothing when the wiki is not deployed, down, or has no
/// page about the record. Mounted by [`crate::suite_routes`].
pub async fn wiki_mentions(headers: HeaderMap, Query(query): Query<MentionsQuery>) -> Response {
    let Some(target) = tiny_wiki_api::SuiteRef::parse(&query.target) else {
        return Html(String::new()).into_response();
    };
    let Some(wiki) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "wiki") else {
        return Html(String::new()).into_response();
    };
    if !tiny_core::availability::is_available(&wiki.url).await {
        return Html(String::new()).into_response();
    }
    let token = tiny_core::web::session_token(&headers);
    let url = format!("{}/api/v1/backlinks?target={}", wiki.url, tiny_core::web::urlencode(&target.to_string()));
    let pages: Vec<tiny_wiki_api::Backlink> = get_json(url, token.as_deref()).await.unwrap_or_default();
    if pages.is_empty() {
        return Html(String::new()).into_response();
    }
    let tr = crate::suite_tr(resolve_locale(&headers));
    let pages = pages.into_iter().map(|p| (format!("{}{}", wiki.public_url, p.path()), p.title)).collect();
    render(MentionsTemplate { tr, pages })
}

pub(crate) fn render<T: Template>(t: T) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
    }
}
