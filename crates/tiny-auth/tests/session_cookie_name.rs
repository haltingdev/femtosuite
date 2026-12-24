//! tiny-core mirrors the session cookie name so shared UI code (the
//! language switch, ADR 30) can find the session without depending on
//! the auth contract crate. The two must never drift apart.

#[test]
fn session_cookie_names_match() {
    assert_eq!(tiny_core::web::SESSION_COOKIE, tiny_auth_api::SESSION_COOKIE);
}
