//! The gate in front of an app that the org may have switched off, whole
//! or in part (ADR 97).

use askama::Template;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use tiny_core::i18n::{resolve_locale, Tr};

/// Answers for the app `id` while it is switched off: 404 on every path,
/// 503 where programs keep a copy or a queue
/// ([`tiny_core::features::answers_later`]). Its health check goes on,
/// because containers are watched by it, and so do the static files, which
/// the page needs. While only an area of the app is off, its paths answer
/// the same way.
///
/// Mount it after everything the app answers, also what is merged behind
/// the sign-in check, so that nothing gets past it:
///
/// ```ignore
/// .layer(axum::middleware::from_fn_with_state("crm", tiny_ui::features_mw))
/// ```
pub async fn features_mw(State(id): State<&'static str>, req: Request, next: Next) -> Response {
    let path = req.uri().path();
    // `None`: the whole app is off.
    let mut area = None;
    if tiny_core::features::on(id) {
        area = tiny_core::features::area_of_path(id, path).filter(|a| !tiny_core::features::on(a.id));
        if area.is_none() {
            return next.run(req).await;
        }
    } else if path == "/api/v1/health" || path.starts_with("/static/") {
        return next.run(req).await;
    }
    if tiny_core::features::answers_later(path) {
        return (StatusCode::SERVICE_UNAVAILABLE, [(header::RETRY_AFTER, "3600")], "This app is switched off.").into_response();
    }
    if path.starts_with("/api/") || path.starts_with("/mcp") {
        let body = match area {
            None => r#"{"error":"this app is switched off","code":"app-switched-off"}"#,
            Some(_) => r#"{"error":"this area of the app is switched off","code":"area-switched-off"}"#,
        };
        return (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], body).into_response();
    }
    // A part of another page: nothing to show there.
    if req.headers().contains_key("hx-request") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let tr = crate::suite_tr(resolve_locale(req.headers()));
    (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "no-store")], page(tr, id, area)).into_response()
}

/// What people call an area, such as `crm.deals`.
pub fn area_name(tr: &Tr, id: &str) -> String {
    tr.t_enum("area", &id.replace('.', "-"))
}

#[derive(Template)]
#[template(path = "switched_off.html")]
struct SwitchedOffTemplate {
    tr: Tr,
    app: &'static str,
    heading: String,
    text: String,
    /// tiny-auth's list of apps, where an admin can switch it on again.
    apps_url: String,
}

fn page(tr: Tr, id: &'static str, area: Option<&tiny_core::features::Area>) -> Response {
    let apps = tiny_core::config::suite_apps();
    let find = |id: &str| apps.iter().find(|a| a.id == id);
    let name = find(id).map(|a| a.name).unwrap_or(id);
    let apps_url = find("auth").map(|a| format!("{}/admin/apps", a.public_url.trim_end_matches('/'))).unwrap_or_default();
    let (heading, text) = match area {
        None => (tr.t_var("switched-off-heading", "app", name), tr.t("switched-off-text")),
        Some(a) => (
            tr.t_var("switched-off-area-heading", "area", crate::area_name(&tr, a.id).as_str()),
            tr.t_var("switched-off-area-text", "app", name),
        ),
    };
    let page = SwitchedOffTemplate { heading, text, app: id, apps_url, tr };
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            tracing::error!("the page of an app that is switched off: {e}");
            String::new().into_response()
        }
    }
}
