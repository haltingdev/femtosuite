//! Small security helpers shared across the suite.

/// Constant-time equality for secrets (stack secret, ingest tokens).
/// The length check may short-circuit; the content comparison does not.
/// Delegates to `fundament_core::security::ct_eq`, which compares bytes.
pub fn ct_eq(a: &str, b: &str) -> bool {
    fundament_core::security::ct_eq(a.as_bytes(), b.as_bytes())
}

/// From fundament, under the names the suite uses:
///
/// - `is_safe_relative_path`: whether a string is a safe same-origin
///   relative path for redirects (a single leading `/`, no backslashes
///   or control characters; browsers treat `/\host` like `//host`).
/// - `http_origin`: the `(scheme, host, port)` origin of an absolute
///   http(s) URL, or None when it isn't one (or carries userinfo).
pub use fundament_core::security::{http_origin, is_safe_relative_path};

/// Whether a request's method changes state: everything but the
/// methods HTTP defines as safe.
pub fn is_unsafe_method(method: &axum::http::Method) -> bool {
    use axum::http::Method;
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS | Method::TRACE)
}

/// The first value of a (possibly comma-joined) header, trimmed.
fn first_header_value<'a>(headers: &'a axum::http::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(|v| v.split(',').next().unwrap_or("").trim()).filter(|v| !v.is_empty())
}

/// Whether a request was made by a page of the origin it is sent to
/// (ADR 59). This is the suite's protection against cross-site request
/// forgery for everything a session cookie authorises: the cookie is
/// `SameSite=Lax`, which stops other sites but not the suite's own
/// sibling hosts, and those must not be able to act in another app.
///
/// - `Sec-Fetch-Site`, which every current browser sends and no page
///   can set, must be `same-origin`. `same-site` (a sibling host),
///   `cross-site` and `none` (not started by a page) are refused.
/// - Without it (older browsers), `Origin` must name the host the
///   request was sent to: `X-Forwarded-Host`, else `Host`, as for
///   sign-in redirects (ADR 23). The scheme is compared when the proxy
///   says which one the browser used (`X-Forwarded-Proto`).
/// - With neither header the request is refused: a browser sends at
///   least `Origin` with every state-changing request.
///
/// Only meaningful for requests that carry the session cookie; callers
/// exempt bearer tokens, which no other site can attach.
pub fn is_same_origin_request(headers: &axum::http::HeaderMap) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return site.to_str().is_ok_and(|s| s.trim().eq_ignore_ascii_case("same-origin"));
    }
    let Some((scheme, host, port)) = headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok()).and_then(http_origin) else {
        // Absent, `null` (sandboxed pages, some redirects) or not http.
        return false;
    };
    let Some(own) = first_header_value(headers, "x-forwarded-host").or_else(|| first_header_value(headers, "host")) else {
        return false;
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    // `host`, `host:port` or `[v6]:port`. No port means the scheme's
    // default: that is what the browser left out.
    let (own_host, own_port) = match own.rsplit_once(':') {
        Some((h, p)) if !p.contains(']') => match p.parse::<u16>() {
            Ok(p) => (h, p),
            Err(_) => return false,
        },
        _ => (own, default_port),
    };
    if !own_host.eq_ignore_ascii_case(&host) || own_port != port {
        return false;
    }
    match first_header_value(headers, "x-forwarded-proto") {
        Some(proto) => proto.eq_ignore_ascii_case(&scheme),
        None => true,
    }
}

/// Whether a request was made by a page of one of the suite's apps:
/// its `Origin` is exactly the public origin of an app in the registry
/// (`TINY_<ID>_PUBLIC_URL`). For the few routes one app's pages post
/// to in another app by design (the attachments panel posts uploads
/// straight to the files app); everything else takes
/// [`is_same_origin_request`]. A page can't set `Origin`, so a host
/// that merely shares the suite's domain doesn't pass.
pub fn is_suite_origin_request(headers: &axum::http::HeaderMap) -> bool {
    let Some(origin) = headers.get(axum::http::header::ORIGIN).and_then(|v| v.to_str().ok()).and_then(http_origin) else {
        return false;
    };
    crate::config::suite_apps().iter().filter_map(|app| http_origin(&app.public_url)).any(|app| app == origin)
}

/// The answer to a state-changing request another origin made with the
/// session cookie: 403, as JSON for API and MCP paths.
pub fn cross_origin_refused(path: &str) -> axum::response::Response {
    use axum::http::{header, HeaderValue, StatusCode};
    use axum::response::IntoResponse;
    if path.starts_with("/api/") || path.starts_with("/mcp") {
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))],
            r#"{"error":"cross-origin request refused","code":"cross-origin-refused"}"#,
        )
            .into_response();
    }
    (StatusCode::FORBIDDEN, "This request did not come from this app's own pages. Go back, reload the page and try again.").into_response()
}

/// Middleware for routes that act on the session cookie alone: refuses
/// state-changing requests another origin made ([`is_same_origin_request`]).
/// The apps get this check from `tiny_auth_client::auth_mw`; tiny-auth,
/// which is its own session authority, mounts it on its pages.
pub async fn same_origin_mw(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    if is_unsafe_method(req.method()) && !is_same_origin_request(req.headers()) {
        let path = req.uri().path().to_string();
        tracing::warn!(target: "audit", log = "audit", event = "request.cross_origin_refused", method = %req.method(), path = %path);
        return cross_origin_refused(&path);
    }
    next.run(req).await
}

/// Whether a session/magic token looks like one we issue (64 lowercase
/// hex chars). Lets callers reject garbage without a lookup.
pub fn is_token_shaped(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The placeholder stack secret `docker-compose.yml` falls back to
/// when `TINY_STACK_SECRET` is unset. It's public, so it may only be
/// used in explicit dev mode.
pub const DEMO_STACK_SECRET: &str = "dev-stack-secret-change-me";

/// The shortest stack secret accepted outside dev mode (ADR 68):
/// `openssl rand -hex 32` gives 64 characters, 32 leaves room for other
/// generators.
pub const MIN_STACK_SECRET_LEN: usize = 32;

/// Refuse a placeholder or short stack secret outside dev mode: anyone
/// who knows or guesses it passes every app's auth check. `var` is the
/// variable it came from.
pub fn check_stack_secret(var: &str, secret: Option<&str>, dev: bool) -> Result<(), String> {
    let Some(secret) = secret.filter(|s| !s.is_empty() && !dev) else {
        return Ok(());
    };
    let problem = if secret == DEMO_STACK_SECRET {
        format!("is the public placeholder {DEMO_STACK_SECRET:?}")
    } else if secret.trim().len() < MIN_STACK_SECRET_LEN {
        format!("is shorter than {MIN_STACK_SECRET_LEN} characters")
    } else {
        return Ok(());
    };
    Err(format!(
        "{var} {problem} — refusing to start outside dev mode. Set a random secret \
         (e.g. `openssl rand -hex 32`) on every app, or TINY_DEV=1 for local dev."
    ))
}

/// [`check_stack_secret`] against the process environment, for the
/// current secret and the previous one.
pub fn stack_secret_guard() -> Result<(), String> {
    let dev = crate::config::dev_mode();
    ["TINY_STACK_SECRET", "TINY_STACK_SECRET_PREVIOUS"]
        .into_iter()
        .try_for_each(|var| check_stack_secret(var, std::env::var(var).ok().as_deref(), dev))
}

/// Whether a request came through a reverse proxy: every proxy in front
/// of the suite adds at least one of these headers, and calls between
/// the apps carry none.
pub fn is_proxied(headers: &axum::http::HeaderMap) -> bool {
    ["x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "forwarded"].iter().any(|name| headers.contains_key(*name))
}

/// Whether another app of the stack sent this request: its bearer token
/// is the stack secret, or the one before the last change.
///
/// The apps call each other directly, so the secret is refused on a
/// request that came through the reverse proxy (ADR 68): a leaked secret
/// is then of no use from outside. A client can add the headers but not
/// remove those the proxy adds.
pub fn is_stack_request(headers: &axum::http::HeaderMap, current: Option<&str>, previous: Option<&str>) -> bool {
    let Some(token) = crate::web::bearer_token(headers) else {
        return false;
    };
    let known = [current, previous].into_iter().flatten().filter(|s| !s.trim().is_empty()).any(|secret| ct_eq(&token, secret));
    if known && is_proxied(headers) {
        tracing::warn!(target: "audit", log = "audit", event = "stack_secret.refused_from_outside");
        return false;
    }
    known
}

/// Refuse explicit dev mode on a non-loopback bind address (ADR 24):
/// dev mode turns auth off and shows sign-in links on pages, so it must
/// not be reachable from the network. `allow_remote` is the escape
/// hatch for containers, which bind `0.0.0.0` but publish only on the
/// host's loopback (docker-compose.yml sets `TINY_DEV_ALLOW_REMOTE=1`).
pub fn check_dev_bind(addr: &str, dev: bool, allow_remote: bool) -> Result<(), String> {
    if !dev || allow_remote {
        return Ok(());
    }
    let host = addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let loopback = host == "localhost" || host.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false);
    if loopback {
        Ok(())
    } else {
        Err(format!(
            "TINY_DEV=1 with bind address {addr}: dev mode disables auth and shows sign-in \
             links, so it only runs on loopback (127.0.0.1). Bind to 127.0.0.1, or set \
             TINY_DEV_ALLOW_REMOTE=1 if the port is only published on loopback (containers)."
        ))
    }
}

/// [`check_dev_bind`] against the process environment.
pub fn dev_bind_guard(addr: &str) -> Result<(), String> {
    check_dev_bind(addr, crate::config::dev_mode(), crate::config::flag("TINY_DEV_ALLOW_REMOTE"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ct_eq_compares_content_and_length() {
        assert!(ct_eq("secret", "secret"));
        assert!(!ct_eq("secret", "secreT"));
        assert!(!ct_eq("secret", "secret2"));
        assert!(!ct_eq("", "x"));
    }

    #[test]
    fn a_weak_stack_secret_needs_dev_mode() {
        let check = |secret: Option<&str>, dev| check_stack_secret("TINY_STACK_SECRET", secret, dev);
        assert!(check(Some(DEMO_STACK_SECRET), false).is_err());
        assert!(check(Some(DEMO_STACK_SECRET), true).is_ok());
        assert!(check(Some("dev-secret"), true).is_ok());
        let err = check(Some("a-short-random-secret"), false).unwrap_err();
        assert!(err.contains("TINY_STACK_SECRET") && err.contains("32"), "{err}");
        assert!(check(Some(&"x".repeat(MIN_STACK_SECRET_LEN - 1)), false).is_err());
        assert!(check(Some(&"x".repeat(MIN_STACK_SECRET_LEN)), false).is_ok());
        assert!(check(None, false).is_ok());
        assert!(check(Some(""), false).is_ok(), "unset in a compose file");
    }

    #[test]
    fn the_stack_secret_works_between_apps_only() {
        let ok = |pairs: &[(&str, &str)]| is_stack_request(&headers(pairs), Some("current"), Some("previous"));
        assert!(ok(&[("authorization", "Bearer current")]));
        assert!(ok(&[("authorization", "Bearer previous")]), "apps not restarted yet");
        assert!(!ok(&[("authorization", "Bearer other")]));
        assert!(!ok(&[]));
        assert!(!ok(&[("cookie", "tiny_session=current")]), "a bearer token, never a cookie");
        for proxy in ["x-forwarded-for", "x-forwarded-host", "x-forwarded-proto", "forwarded"] {
            assert!(!ok(&[("authorization", "Bearer current"), (proxy, "x")]), "{proxy}");
        }
        let h = headers(&[("authorization", "Bearer previous")]);
        assert!(!is_stack_request(&h, Some("current"), None));
        assert!(!is_stack_request(&headers(&[("authorization", "Bearer ")]), Some(""), None));
    }

    #[test]
    fn dev_mode_needs_loopback() {
        assert!(check_dev_bind("127.0.0.1:3000", true, false).is_ok());
        assert!(check_dev_bind("[::1]:3000", true, false).is_ok());
        assert!(check_dev_bind("localhost:3000", true, false).is_ok());
        assert!(check_dev_bind("0.0.0.0:3000", true, false).is_err());
        assert!(check_dev_bind("192.168.1.5:3000", true, false).is_err());
        assert!(check_dev_bind("0.0.0.0:3000", true, true).is_ok());
        assert!(check_dev_bind("0.0.0.0:3000", false, false).is_ok());
    }

    fn headers(pairs: &[(&str, &str)]) -> axum::http::HeaderMap {
        let mut h = axum::http::HeaderMap::new();
        for (k, v) in pairs {
            h.insert(axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(), v.parse().unwrap());
        }
        h
    }

    #[test]
    fn fetch_metadata_decides_when_present() {
        assert!(is_same_origin_request(&headers(&[("sec-fetch-site", "same-origin")])));
        for site in ["same-site", "cross-site", "none", ""] {
            // A matching Origin doesn't rescue it: the browser's own verdict wins.
            let h = headers(&[("sec-fetch-site", site), ("host", "crm.example.com"), ("origin", "https://crm.example.com")]);
            assert!(!is_same_origin_request(&h), "{site}");
        }
    }

    #[test]
    fn origin_must_name_the_host_asked() {
        let ok = |pairs: &[(&str, &str)]| is_same_origin_request(&headers(pairs));
        assert!(ok(&[("host", "crm.example.com"), ("origin", "https://crm.example.com")]));
        assert!(ok(&[("host", "127.0.0.1:3000"), ("origin", "http://127.0.0.1:3000")]));
        assert!(ok(&[("host", "CRM.example.com:443"), ("origin", "https://crm.example.com")]));
        assert!(ok(&[("host", "[::1]:3000"), ("origin", "http://[::1]:3000")]));
        // A sibling host, another port, a look-alike.
        assert!(!ok(&[("host", "crm.example.com"), ("origin", "https://wiki.example.com")]));
        assert!(!ok(&[("host", "127.0.0.1:3000"), ("origin", "http://127.0.0.1:3005")]));
        assert!(!ok(&[("host", "crm.example.com"), ("origin", "https://crm.example.com.evil.test")]));
        // Behind the proxy the browser-facing host and scheme count.
        let proxied = [("host", "crm:3000"), ("x-forwarded-host", "crm.example.com"), ("x-forwarded-proto", "https")];
        assert!(ok(&[proxied[0], proxied[1], proxied[2], ("origin", "https://crm.example.com")]));
        assert!(!ok(&[proxied[0], proxied[1], proxied[2], ("origin", "http://crm.example.com:443")]));
        assert!(!ok(&[proxied[0], proxied[1], proxied[2], ("origin", "https://crm:3000")]));
        // No way to tell: refused.
        assert!(!ok(&[("host", "crm.example.com")]));
        assert!(!ok(&[("host", "crm.example.com"), ("origin", "null")]));
        assert!(!ok(&[("origin", "https://crm.example.com")]));
    }

    #[test]
    fn suite_origins_are_the_registered_apps_only() {
        // The registry's defaults: the apps on their local ports.
        assert!(is_suite_origin_request(&headers(&[("origin", "http://127.0.0.1:3000")])));
        assert!(is_suite_origin_request(&headers(&[("origin", "http://127.0.0.1:3006"), ("sec-fetch-site", "same-site")])));
        // Same host, a port no app has; another scheme; nothing at all.
        assert!(!is_suite_origin_request(&headers(&[("origin", "http://127.0.0.1:9999")])));
        assert!(!is_suite_origin_request(&headers(&[("origin", "https://127.0.0.1:3000")])));
        assert!(!is_suite_origin_request(&headers(&[("origin", "null")])));
        assert!(!is_suite_origin_request(&headers(&[])));
    }

    #[test]
    fn safe_methods_are_not_writes() {
        use axum::http::Method;
        assert!(!is_unsafe_method(&Method::GET) && !is_unsafe_method(&Method::HEAD) && !is_unsafe_method(&Method::OPTIONS));
        assert!(is_unsafe_method(&Method::POST) && is_unsafe_method(&Method::PUT));
        assert!(is_unsafe_method(&Method::PATCH) && is_unsafe_method(&Method::DELETE));
    }

    #[test]
    fn relative_paths() {
        assert!(is_safe_relative_path("/orders?x=1"));
        assert!(!is_safe_relative_path("//evil.example"));
        assert!(!is_safe_relative_path("/\\evil.example"));
        assert!(!is_safe_relative_path("/\t/evil.example"));
        assert!(!is_safe_relative_path("https://evil.example"));
    }

    #[test]
    fn origins_compare_exactly() {
        assert_eq!(http_origin("http://127.0.0.1:3000/contacts"), Some(("http".into(), "127.0.0.1".into(), 3000)));
        // A prefix match would accept this; an origin compare doesn't.
        assert_ne!(http_origin("http://127.0.0.1:3000.evil.com/"), http_origin("http://127.0.0.1:3000/"));
        assert_eq!(http_origin("http://crm.example.com@evil.com/"), None);
        assert_eq!(http_origin("javascript:alert(1)"), None);
    }
}
