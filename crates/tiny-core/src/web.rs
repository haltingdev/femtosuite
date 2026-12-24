//! Small web helpers shared by every app, so they exist once.

use axum::http::{header, HeaderMap};

/// Percent-encode a value for use in a URL query (everything but the
/// RFC 3986 unreserved characters is encoded).
pub fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Escape text for HTML element content and quoted attributes.
pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// The `Authorization: Bearer <token>` value, if present and non-empty.
pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Name of tiny-auth's session cookie. Mirrors
/// `tiny_auth_api::SESSION_COOKIE` (contract crates don't depend on
/// tiny-core, ADR 4); a tiny-auth test checks that both match.
pub const SESSION_COOKIE: &str = "tiny_session";

/// The session token of a browser request: the session cookie, else a
/// bearer token.
pub fn session_token(headers: &HeaderMap) -> Option<String> {
    cookie_value(headers, SESSION_COOKIE).or_else(|| bearer_token(headers))
}

/// A named cookie's value from the `Cookie` header, if non-empty.
pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|pair| {
        let (k, v) = pair.trim().split_once('=')?;
        (k == name && !v.is_empty()).then(|| v.to_string())
    })
}

/// A random 32-byte token, hex-encoded (64 lowercase hex characters,
/// see [`crate::security::is_token_shaped`]). Delegates to
/// `fundament_auth::token::random`, which reads the OS generator.
pub fn random_token() -> String {
    fundament_auth::token::random(fundament_auth::token::Encoding::Hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_escapes() {
        assert_eq!(urlencode("/a b?c=d&e"), "%2Fa%20b%3Fc%3Dd%26e");
        assert_eq!(html_escape("<a href=\"x\">'&"), "&lt;a href=&quot;x&quot;&gt;&#39;&amp;");
        assert!(crate::security::is_token_shaped(&random_token()));
    }

    #[test]
    fn reads_bearer_and_cookie() {
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, "Bearer abc ".parse().unwrap());
        h.insert(header::COOKIE, "a=1; tiny_session=xyz; b=".parse().unwrap());
        assert_eq!(bearer_token(&h).as_deref(), Some("abc"));
        assert_eq!(cookie_value(&h, "tiny_session").as_deref(), Some("xyz"));
        assert_eq!(cookie_value(&h, "b"), None);
    }
}
