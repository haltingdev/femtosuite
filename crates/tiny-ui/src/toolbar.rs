//! Dev toolbar — a fixed bottom bar rendered on every page when dev
//! mode is enabled (`TINY_DEV=1`, ADR 19).
//!
//! Served from tiny-ui like the app picker, so every suite app shows
//! the same indicator and future dev tools plug in as items or
//! app-supplied HTML:
//!
//! - **Indicator**: a "DEV MODE" badge + the app name, so it's
//!   obvious at a glance that a process runs with dev settings.
//! - **Items**: per-app links (e.g. health endpoint), passed at
//!   construction.
//! - **Extra HTML**: dynamic app-supplied content, updated at
//!   runtime via [`DevToolbar::set_extra_html`]. tiny-auth uses this
//!   to show the latest dev-mode magic link + code on every page.
//!
//! The toolbar is injected into HTML responses by the
//! [`dev_toolbar_mw`] middleware (before `</body>`); non-HTML
//! responses and HTMX partials (no `</body>`) pass through untouched.
//! Disabled toolbars cost one env check per request.

use std::sync::{Arc, RwLock};

use askama::Template;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;

/// A link shown in the dev toolbar.
#[derive(Debug, Clone)]
pub struct DevToolbarItem {
    pub label: String,
    pub href: String,
}

impl DevToolbarItem {
    pub fn new(label: &str, href: &str) -> Self {
        Self { label: label.to_string(), href: href.to_string() }
    }
}

/// The dev toolbar state. Cheap to clone; clones share the dynamic
/// extra-HTML slot so apps can update it from anywhere.
#[derive(Clone)]
pub struct DevToolbar {
    enabled: bool,
    app_name: String,
    items: Arc<Vec<DevToolbarItem>>,
    extra_html: Arc<RwLock<String>>,
}

#[derive(Template)]
#[template(path = "dev_toolbar.html")]
struct DevToolbarTemplate {
    app_name: String,
    items: Vec<DevToolbarItem>,
    has_extra: bool,
    extra_html: String,
}

impl DevToolbar {
    /// Build a toolbar with an explicit enabled flag (tests, custom
    /// wiring). Use [`DevToolbar::from_env`] in apps.
    pub fn new(app_name: &str, items: Vec<DevToolbarItem>, enabled: bool) -> Self {
        Self { enabled, app_name: app_name.to_string(), items: Arc::new(items), extra_html: Arc::new(RwLock::new(String::new())) }
    }

    /// Build from the environment: enabled when `TINY_DEV=1`.
    pub fn from_env(app_name: &str, items: Vec<DevToolbarItem>) -> Self {
        let enabled = tiny_core::config::dev_mode();
        Self::new(app_name, items, enabled)
    }

    /// A disabled toolbar (tests, explicit off).
    pub fn disabled() -> Self {
        Self::new("", Vec::new(), false)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Replace the dynamic HTML shown in the toolbar (e.g. tiny-auth's
    /// latest magic link). Only rendered when the toolbar is enabled.
    pub fn set_extra_html(&self, html: impl Into<String>) {
        if let Ok(mut slot) = self.extra_html.write() {
            *slot = html.into();
        }
    }

    /// Render the toolbar HTML (style + bar). Empty when disabled.
    pub fn render(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        let extra_html = self.extra_html.read().map(|s| s.clone()).unwrap_or_default();
        let template = DevToolbarTemplate {
            app_name: self.app_name.clone(),
            items: (*self.items).clone(),
            has_extra: !extra_html.is_empty(),
            extra_html,
        };
        template.render().unwrap_or_default()
    }
}

/// Axum middleware injecting the dev toolbar into HTML responses.
/// Mount with `from_fn_with_state(toolbar.clone(), dev_toolbar_mw)`.
///
/// Only `text/html` responses containing `</body>` are modified;
/// everything else (JSON, HTMX partials, static assets) passes
/// through untouched.
pub async fn dev_toolbar_mw(State(toolbar): State<DevToolbar>, req: Request, next: Next) -> Response {
    if !toolbar.is_enabled() {
        return next.run(req).await;
    }
    let response = next.run(req).await;
    let (parts, body) = response.into_parts();
    let is_html =
        parts.headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|v| v.starts_with("text/html")).unwrap_or(false);
    if !is_html {
        return Response::from_parts(parts, body);
    }
    let bytes = match axum::body::to_bytes(body, 16 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => {
            return Response::from_parts(parts, Body::empty());
        }
    };
    let html = String::from_utf8_lossy(&bytes);
    let Some(pos) = html.rfind("</body>") else {
        // No </body> (HTMX partial, fragment): pass through unchanged.
        return Response::from_parts(parts, Body::from(bytes));
    };
    let mut out = String::with_capacity(html.len() + 2048);
    out.push_str(&html[..pos]);
    out.push_str(&toolbar.render());
    out.push_str(&html[pos..]);
    let mut parts = parts;
    // The body length changed; let hyper recompute it.
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use axum::Router;

    async fn spawn(app: Router) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        addr
    }

    fn test_app(toolbar: DevToolbar) -> Router {
        Router::new()
            .route(
                "/page",
                get(|| async { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], "<html><body><h1>hi</h1></body></html>") }),
            )
            .route("/partial", get(|| async { ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], "<td>cell</td>") }))
            .route("/api", get(|| async { axum::Json(serde_json::json!({"ok": true})) }))
            .layer(axum::middleware::from_fn_with_state(toolbar, dev_toolbar_mw))
    }

    #[tokio::test]
    async fn injects_toolbar_into_html_pages_only() {
        let toolbar = DevToolbar::new("tiny-test", vec![DevToolbarItem::new("health", "/api/v1/health")], true);
        toolbar.set_extra_html("<a href=\"http://x/redeem?token=abc\">sign-in link</a> <code>123456</code>");
        let addr = spawn(test_app(toolbar)).await;
        let http = reqwest::Client::new();

        // Full HTML page: toolbar injected before </body>.
        let body = http.get(format!("http://{addr}/page")).send().await.unwrap().text().await.unwrap();
        assert!(body.contains("DEV MODE"));
        assert!(body.contains("tiny-test"));
        assert!(body.contains("href=\"/api/v1/health\""));
        assert!(body.contains("sign-in link"));
        assert!(body.contains("123456"));
        assert!(body.find("DEV MODE").unwrap() < body.rfind("</body>").unwrap(), "toolbar before </body>");

        // HTMX partial without </body>: untouched.
        let body = http.get(format!("http://{addr}/partial")).send().await.unwrap().text().await.unwrap();
        assert_eq!(body, "<td>cell</td>");

        // JSON: untouched.
        let body = http.get(format!("http://{addr}/api")).send().await.unwrap().text().await.unwrap();
        assert!(!body.contains("DEV MODE"));
    }

    #[tokio::test]
    async fn disabled_toolbar_changes_nothing() {
        let addr = spawn(test_app(DevToolbar::disabled())).await;
        let body = reqwest::get(format!("http://{addr}/page")).await.unwrap().text().await.unwrap();
        assert!(!body.contains("DEV MODE"));
        assert!(body.contains("<h1>hi</h1>"));
    }

    #[tokio::test]
    async fn extra_html_updates_are_visible_on_next_render() {
        let toolbar = DevToolbar::new("tiny-test", vec![], true);
        assert!(!toolbar.render().contains("class=\"dev-extra\""));
        toolbar.set_extra_html("<code>999999</code>");
        assert!(toolbar.render().contains("999999"));
        toolbar.set_extra_html("");
        assert!(!toolbar.render().contains("class=\"dev-extra\""));
    }
}
