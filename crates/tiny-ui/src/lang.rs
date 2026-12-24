//! Language switch — the suite's shared locale picker (i18n plan, step 2).
//!
//! Same component pattern as the app picker: a navbar button opens a
//! menu via HTMX (`/web/lang-picker`), a backdrop click closes it.
//! The menu entries are **small POST forms** to `/web/lang/{tag}`:
//! the browser's `Referer` brings the user back to the page they
//! switched from, so the switch also works without JavaScript (a
//! `<noscript>` fallback in the base template posts straight to the
//! route).
//!
//! What a switch does (ADR 30):
//! - it sets the `tiny_lang` cookie on the suite's shared cookie
//!   domain, so every app follows at once; the cookie ranks first in
//!   `tiny_core::i18n::resolve_locale`;
//! - for a signed-in user it also saves the language in tiny-auth
//!   (`PUT /api/v1/me/locale` with that browser's session), so mails
//!   and other devices follow too.
//!
//! It's a POST, not a link: saving to the account is a state change,
//! and the session cookie (SameSite=Lax) isn't sent on cross-site
//! POSTs, so another site can't change a user's saved language.

use askama::Template;
use axum::extract::{Path, Query};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;

use tiny_core::i18n::{Locale, Tr};

use crate::i18n::suite_tr;

struct LangEntry {
    tag: &'static str,
    name: &'static str,
    flag: &'static str,
    current: bool,
}

#[derive(Template)]
#[template(path = "lang_picker.html")]
struct LangPickerTemplate {
    tr: Tr,
    entries: Vec<LangEntry>,
    /// Link to tiny-auth's settings page (where the user preference
    /// outranks this cookie) — empty when tiny-auth is not deployed.
    settings_url: String,
    has_settings: bool,
}

/// `GET /web/lang-picker` — render the open menu. Mount via
/// `suite_routes()`; HTMX swaps it into `#lang-picker-menu`.
/// The `Locale` extractor resolves the request locale (user setting →
/// cookie → `Accept-Language` → server default).
pub async fn lang_picker(locale: Locale) -> Response {
    let entries =
        Locale::ALL.iter().map(|l| LangEntry { tag: l.tag(), name: l.name(), flag: l.flag_icon(), current: *l == locale }).collect();
    // Discoverability for the user preference (i18n step 3): link to
    // tiny-auth's settings page when that app is deployed.
    let mut settings_url = String::new();
    let mut has_settings = false;
    for app in tiny_core::config::suite_apps() {
        if app.id == "auth" {
            if tiny_core::availability::is_available(&app.public_url).await {
                settings_url = format!("{}/settings", app.public_url);
                has_settings = true;
            }
            break;
        }
    }
    match (LangPickerTemplate { tr: suite_tr(locale), entries, settings_url, has_settings }).render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("lang picker template error: {e}")).into_response(),
    }
}

/// `GET /web/lang-picker/close` — empty body; HTMX swaps it in,
/// clearing the menu.
pub async fn lang_picker_close() -> &'static str {
    ""
}

#[derive(Deserialize)]
pub struct SetLocaleQuery {
    next: Option<String>,
}

/// `POST /web/lang/{tag}` — store the choice and redirect back.
///
/// Sets the shared choice cookie and, when the request carries a
/// session, saves the language to the user's account in tiny-auth.
/// A failed save is logged, not shown: the cookie already switched
/// the UI. The return target is the sanitized `?next=` local path,
/// else the same-origin `Referer`, else `/`. Unknown language tags are
/// rejected with 400.
pub async fn set_locale(Path(tag): Path<String>, headers: HeaderMap, Query(query): Query<SetLocaleQuery>) -> Response {
    let Some(locale) = Locale::supported(&tag) else {
        return (StatusCode::BAD_REQUEST, "unsupported language").into_response();
    };
    let next = query.next.as_deref().and_then(sanitize_local_path).or_else(|| referer_path(&headers)).unwrap_or_else(|| "/".to_string());

    if let Some(token) = tiny_core::web::session_token(&headers) {
        save_to_account(&token, locale).await;
    }

    let mut res = Redirect::to(&next).into_response();
    let cookie = tiny_core::i18n::locale_cookie(Some(locale), is_https(&headers));
    if let Ok(value) = cookie.parse() {
        res.headers_mut().insert(header::SET_COOKIE, value);
    }
    res
}

/// Save `locale` as the signed-in user's language in tiny-auth, using
/// their own session (no stack secret: users may only change their
/// own setting). Skipped when tiny-auth isn't part of the suite.
async fn save_to_account(token: &str, locale: Locale) {
    let Some(auth) = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "auth") else {
        return;
    };
    let url = format!("{}/api/v1/me/locale", auth.url.trim_end_matches('/'));
    let result = account_client().put(&url).bearer_auth(token).json(&serde_json::json!({ "locale": locale.tag() })).send().await;
    match result {
        Ok(res) if res.status().is_success() => {}
        Ok(res) => tracing::warn!(status = %res.status(), "could not save the language to the account"),
        Err(e) => tracing::warn!("could not save the language to the account: {e}"),
    }
}

fn account_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(3)).build().expect("reqwest client builds"))
}

/// Only local paths — no open redirects via `?next=` or `Referer`.
/// Uses the suite's shared check, which also rejects `/\host` and
/// control characters (`/<tab>/host`): browsers read both as `//host`.
fn sanitize_local_path(path: &str) -> Option<String> {
    tiny_core::security::is_safe_relative_path(path).then(|| path.to_string())
}

/// The path of the same-origin `Referer`, so a plain link click on
/// `/web/lang/de` returns to the page the user came from. Cross-origin
/// referers (e.g. another suite app on a sibling subdomain) are
/// ignored — the switch stays on the app that served it.
fn referer_path(headers: &HeaderMap) -> Option<String> {
    let referer = headers.get(header::REFERER)?.to_str().ok()?;
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let rest = referer.strip_prefix("https://").or_else(|| referer.strip_prefix("http://"))?;
    let idx = rest.find('/')?;
    let (ref_host, path) = rest.split_at(idx);
    if !ref_host.eq_ignore_ascii_case(host) {
        return None;
    }
    sanitize_local_path(path)
}

/// Whether the request arrived over https (per `X-Forwarded-Proto`,
/// set by the production Caddy — ADR 23/27): the cookie gets `Secure`.
fn is_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()) == Some("https")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers_with(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (k, v) in pairs {
            headers.insert(axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        headers
    }

    #[test]
    fn local_path_sanitizing() {
        assert_eq!(sanitize_local_path("/deals"), Some("/deals".to_string()));
        assert_eq!(sanitize_local_path("/deals?x=1"), Some("/deals?x=1".to_string()));
        assert_eq!(sanitize_local_path("//evil.com"), None);
        assert_eq!(sanitize_local_path("https://evil.com"), None);
        assert_eq!(sanitize_local_path("deals"), None);
        // Browsers treat a backslash or a stripped tab/newline after the
        // first slash as `//host` — all must be rejected.
        assert_eq!(sanitize_local_path("/\\evil.com"), None);
        assert_eq!(sanitize_local_path("/\t/evil.com"), None);
        assert_eq!(sanitize_local_path("/\n/evil.com"), None);
        assert_eq!(sanitize_local_path("/deals\r\nSet-Cookie: x=1"), None);
    }

    #[test]
    fn referer_must_be_same_origin() {
        let h = headers_with(&[("host", "crm.example.com"), ("referer", "https://crm.example.com/deals?stage=lead")]);
        assert_eq!(referer_path(&h), Some("/deals?stage=lead".to_string()));
        // Sibling suite app — ignored.
        let h = headers_with(&[("host", "crm.example.com"), ("referer", "https://projects.example.com/tasks")]);
        assert_eq!(referer_path(&h), None);
        // No referer at all.
        let h = headers_with(&[("host", "crm.example.com")]);
        assert_eq!(referer_path(&h), None);
    }

    #[test]
    fn https_follows_forwarded_proto() {
        assert!(is_https(&headers_with(&[("x-forwarded-proto", "https")])));
        assert!(!is_https(&headers_with(&[])));
    }

    async fn switch(tag: &str, next: Option<&str>) -> Response {
        set_locale(
            Path(tag.to_string()),
            headers_with(&[("host", "crm.example.com")]),
            Query(SetLocaleQuery { next: next.map(str::to_string) }),
        )
        .await
    }

    fn location(res: &Response) -> &str {
        res.headers().get(header::LOCATION).unwrap().to_str().unwrap()
    }

    #[tokio::test]
    async fn switch_redirects_only_to_local_paths() {
        let res = switch("de", Some("/deals")).await;
        assert_eq!(res.status(), StatusCode::SEE_OTHER);
        assert_eq!(location(&res), "/deals");
        let cookie = res.headers().get(header::SET_COOKIE).unwrap().to_str().unwrap();
        assert!(cookie.starts_with("tiny_lang=de;"));
        // Hostile targets fall back to "/" instead of leaving the site
        // or failing (a newline used to end in a 500).
        for bad in ["//evil.com", "/\\evil.com", "/\t/evil.com", "/\n/evil", "https://evil.com"] {
            let res = switch("de", Some(bad)).await;
            assert_eq!(res.status(), StatusCode::SEE_OTHER, "{bad:?}");
            assert_eq!(location(&res), "/", "{bad:?}");
        }
        assert_eq!(switch("fr", None).await.status(), StatusCode::BAD_REQUEST);
    }
}
