//! The axum middleware every suite app mounts to enforce stack auth.

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tiny_auth_api::SESSION_COOKIE;
use tiny_core::web::urlencode;

use crate::{AuthClient, Caller};

/// Paths that stay open without a session: health (the app picker's
/// availability checks depend on it) and static assets.
fn is_open_path(path: &str) -> bool {
    path == "/api/v1/health" || path.starts_with("/static/")
}

/// Extract the session token from a request: the `tiny_session` cookie
/// or an `Authorization: Bearer` header.
fn request_token(req: &Request) -> Option<String> {
    tiny_core::web::bearer_token(req.headers()).or_else(|| tiny_core::web::cookie_value(req.headers(), SESSION_COOKIE))
}

/// Build the login redirect URL for a browser request, with a `next`
/// param pointing back at the originally requested URL. Behind a TLS
/// proxy or CDN the browser-facing scheme and host come from
/// `X-Forwarded-Proto` / `X-Forwarded-Host` (ADR 23). Spoofing them
/// gains nothing: tiny-auth only redirects to suite app origins.
fn login_redirect(auth: &AuthClient, req: &Request) -> String {
    let header_str = |name: &str| {
        req.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.split(',').next().unwrap_or("").trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let scheme = match header_str("x-forwarded-proto").as_deref() {
        Some("https") => "https",
        _ => "http",
    };
    let host = header_str("x-forwarded-host").or_else(|| header_str(header::HOST.as_str())).unwrap_or_else(|| "127.0.0.1".to_string());
    let next = format!("{scheme}://{host}{}", req.uri());
    format!("{}/login?next={}", auth.public_url, urlencode(&next))
}

/// Auth middleware for suite apps. Mount with:
///
/// ```no_run
/// # use axum::Router;
/// # let auth = tiny_auth_client::AuthClient::disabled();
/// let app: Router = Router::new()
///     // ... routes ...
///     .layer(axum::middleware::from_fn_with_state(
///         auth.clone(),
///         tiny_auth_client::auth_mw,
///     ));
/// # let _ = app;
/// ```
pub async fn auth_mw(State(auth): State<AuthClient>, req: Request, next: Next) -> Response {
    if !auth.is_enabled() {
        return run_as(Caller::AuthDisabled, req, next).await;
    }
    let path = req.uri().path().to_string();
    if is_open_path(&path) {
        return next.run(req).await;
    }
    // App-declared public pages: no session is looked at, and the
    // handler sees `Caller::Public`, so a signed-in user's name never
    // leaks into what a public page shows.
    if auth.open_prefixes.iter().any(|p| path.starts_with(p)) {
        return run_as(Caller::Public, req, next).await;
    }

    // A state-changing request that rides on the session cookie must
    // come from this app's own pages (ADR 59): `SameSite=Lax` keeps
    // other sites out, but not the stack's sibling hosts. Bearer
    // tokens (API and MCP clients, the stack secret) are exempt: no
    // page of another origin can attach one. Health, static assets and
    // public pages never get here; they don't act on the cookie.
    // Routes another suite app's pages post to by design
    // (`with_suite_writes`) also take those apps' origins.
    if tiny_core::security::is_unsafe_method(req.method())
        && tiny_core::web::bearer_token(req.headers()).is_none()
        && tiny_core::web::cookie_value(req.headers(), SESSION_COOKIE).is_some()
        && !tiny_core::security::is_same_origin_request(req.headers())
        && !(auth.suite_write_prefixes.iter().any(|p| path.starts_with(p)) && tiny_core::security::is_suite_origin_request(req.headers()))
    {
        tracing::warn!(target: "audit", log = "audit", event = "request.cross_origin_refused", method = %req.method(), path = %path);
        return tiny_core::security::cross_origin_refused(&path);
    }

    // Machine-to-machine: the stack secret authenticates inter-app calls.
    if auth.is_stack_request(req.headers()) {
        return run_as(Caller::Stack, req, next).await;
    }
    if let Some(token) = request_token(&req) {
        match auth.validate(&token).await {
            Some(user) if user.is_guest() && !auth.allow_guests => return refuse_guest(&path, &auth),
            Some(user) => return run_as(Caller::User(user), req, next).await,
            None => return unauthorized(&path, &auth, &req),
        }
    }
    unauthorized(&path, &auth, &req)
}

/// Run the request as `caller` (stored in the request extensions for
/// handlers), and write an audit line for every state-changing request.
///
/// For a signed-in user, their display preferences (i18n plan step 3)
/// travel as internal headers — `x-tiny-user-locale` /
/// `x-tiny-user-tz` — so every downstream resolution (`tr()`, `Fmt`,
/// the `Locale` extractor) honors them without handler changes.
/// Client-sent copies are stripped first: this middleware is the
/// trust boundary, only the validated session user may set them.
async fn run_as(caller: Caller, mut req: Request, next: Next) -> Response {
    {
        let headers = req.headers_mut();
        headers.remove(tiny_core::i18n::USER_LOCALE_HEADER);
        headers.remove(tiny_core::fmt::USER_TZ_HEADER);
        if let Caller::User(user) = &caller {
            let set = |headers: &mut axum::http::HeaderMap, name: &'static str, value: &str| {
                if let Ok(v) = value.parse() {
                    headers.insert(name, v);
                }
            };
            if let Some(locale) = &user.locale {
                set(headers, tiny_core::i18n::USER_LOCALE_HEADER, locale);
            }
            if let Some(tz) = &user.time_zone {
                set(headers, tiny_core::fmt::USER_TZ_HEADER, tz);
            }
        }
    }
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let label = caller.label();
    req.extensions_mut().insert(caller);
    let res = next.run(req).await;
    // The two others are how calendar programs read (WebDAV).
    if !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) && !matches!(method.as_str(), "PROPFIND" | "REPORT") {
        tracing::info!(
            target: "audit",
            log = "audit",
            event = "request.write",
            caller = %label,
            method = %method,
            path = %path,
            status = res.status().as_u16(),
        );
    }
    res
}

/// Reject an unauthenticated request: 401 JSON for API/MCP paths,
/// redirect to the login page for browser paths.
fn unauthorized(path: &str, auth: &AuthClient, req: &Request) -> Response {
    if path.starts_with("/api/") || path.starts_with("/mcp") {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            r#"{"error":"authentication required"}"#,
        )
            .into_response();
    }
    let url = login_redirect(auth, req);
    (StatusCode::SEE_OTHER, [(header::LOCATION, url)]).into_response()
}

/// A guest in an app that isn't open to guests, or not to this one:
/// 403 JSON for API/MCP paths; browsers go to their account page in tiny-auth, which says
/// why.
pub fn refuse_guest(path: &str, auth: &AuthClient) -> Response {
    if path.starts_with("/api/") || path.starts_with("/mcp") {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            r#"{"error":"guests have no access to this app"}"#,
        )
            .into_response();
    }
    let url = format!("{}/settings?no_access=1", auth.public_url);
    (StatusCode::SEE_OTHER, [(header::LOCATION, url)]).into_response()
}

#[allow(dead_code, reason = "keeps the Body import used for axum 0.8 Request alias stability")]
fn _assert_body(_: Body) {}
