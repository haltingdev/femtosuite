//! Security headers on every response (ADR 74).
//!
//! [`serve`](crate::serve::serve) adds them, so an app has them
//! whatever proxy stands in front of it. A header a handler set itself
//! stays: file contents and the organisation's logo come with a
//! stricter policy of their own.

use axum::extract::Request;
use axum::http::header::{HeaderName, CONTENT_SECURITY_POLICY, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS};
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;

/// What a page may load and run.
///
/// - Script only from the app itself: no inline script, no `eval`, no
///   other host. Templates ask for behaviour with data attributes.
/// - Styles from the app, and inline: the editor and htmx set some.
/// - Pictures from anywhere: the organisation's logo and attachment
///   thumbnails come from the neighbouring apps, and a wiki page may
///   show a picture from elsewhere.
/// - No plugins, no `<base>` to another site, no framing.
pub const CONTENT_SECURITY_POLICY_VALUE: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
     img-src * data: blob:; font-src 'self' data:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

/// What other hosts learn about the page a request came from: the
/// origin only, never the path.
///
/// Not `same-origin` or `no-referrer`: with those a browser sends
/// `Origin: null` on a form posted to another origin, and the
/// attachments panel posts its uploads straight to the files app, which
/// accepts them by their `Origin` (ADR 59).
pub const REFERRER_POLICY_VALUE: &str = "strict-origin-when-cross-origin";

/// Middleware: add the headers a response doesn't have yet.
pub async fn security_headers(req: Request, next: Next) -> Response {
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    for (name, value) in [
        (CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY_VALUE),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (REFERRER_POLICY, REFERRER_POLICY_VALUE),
    ] {
        set_if_absent(headers, name, value);
    }
    resp
}

fn set_if_absent(headers: &mut axum::http::HeaderMap, name: HeaderName, value: &'static str) {
    if !headers.contains_key(&name) {
        headers.insert(name, HeaderValue::from_static(value));
    }
}
