//! End-to-end auth flow tests: boot a real tiny-auth server in-process
//! (dev-mode mailer) and drive the REST API + web UI over real HTTP —
//! bootstrap, magic links, codes, sessions, invites, admin guards.

use tiny_auth::mailer::Mailer;
use tiny_auth::{service, AppState, AuthConfig};
use tiny_auth_api::*;
use tiny_core::i18n::Locale;

/// A unique temporary database per test.
fn temp_db_url(tag: &str) -> (String, std::path::PathBuf) {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-auth-test-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

fn test_config() -> AuthConfig {
    AuthConfig {
        admin_email: Some("admin@example.com".to_string()),
        public_url: "http://127.0.0.1:3003".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: None,
        stack_secret_previous: None,
    }
}

struct TestApp {
    addr: std::net::SocketAddr,
    state: AppState,
    _handle: tokio::task::JoinHandle<()>,
}

/// Boot a fresh tiny-auth with the given admin email (or none).
async fn boot(tag: &str, admin_email: Option<&str>) -> TestApp {
    boot_with_mailer(tag, admin_email, Mailer::dev()).await
}

/// Boot with a specific mailer (e.g. SMTP to an unreachable host).
async fn boot_with_mailer(tag: &str, admin_email: Option<&str>, mailer: Mailer) -> TestApp {
    boot_with(tag, admin_email, mailer, None).await
}

async fn boot_with(tag: &str, admin_email: Option<&str>, mailer: Mailer, stack_secret: Option<&str>) -> TestApp {
    let (db_url, _path) = temp_db_url(tag);
    let pool = tiny_core::db::init_pool(&db_url, tiny_auth::migrator()).await.expect("init pool");
    let mut config = test_config();
    config.admin_email = admin_email.map(|e| e.to_string());
    config.stack_secret = stack_secret.map(str::to_string);
    let dev_toolbar = tiny_ui::DevToolbar::disabled();
    let state = AppState { pool: pool.clone(), mailer: mailer.clone(), config: config.clone(), dev_toolbar: dev_toolbar.clone() };
    let (addr, handle) = tiny_auth::spawn_ephemeral(pool, mailer, config, dev_toolbar).await.expect("spawn");
    TestApp { addr, state, _handle: handle }
}

impl TestApp {
    fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.addr, path)
    }

    /// A client that sends what a browser sends with a form posted
    /// from tiny-auth's own pages: state-changing requests to the
    /// pages need it (ADR 59).
    fn http(&self) -> reqwest::Client {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(reqwest::header::ORIGIN, format!("http://{}", self.addr).parse().unwrap());
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(headers).build().unwrap()
    }

    /// A client that sends no `Origin`, like a script would.
    fn bare_http(&self) -> reqwest::Client {
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap()
    }
}

/// Extract the magic-link token from a dev-mode mail body.
fn mail_token(body: &str) -> String {
    let link = body.lines().find(|l| l.starts_with("http")).expect("mail contains a link");
    let query = link.split("token=").nth(1).expect("link has token");
    query.split('&').next().unwrap().to_string()
}

/// Extract the 6-digit code from a dev-mode mail body.
/// Locale-independent (i18n plan step 6), like web.rs extract_code.
fn mail_code(body: &str) -> String {
    body.lines()
        .filter(|l| !l.starts_with("http"))
        .find_map(|l| l.split(|c: char| !c.is_ascii_digit()).find(|tok| tok.len() == 6).map(str::to_string))
        .expect("mail contains a code")
}

/// Request a link via the service layer (dev mailer returns the mail)
/// and return (token, code).
async fn request_token_and_code(state: &AppState, email: &str, purpose: &str, name: &str) -> (String, String) {
    let mail = service::request_link(state, email, None, purpose, name, Locale::En).await.expect("request link ok").expect("mail sent");
    (mail_token(&mail.body), mail_code(&mail.body))
}

async fn redeem_token(app: &TestApp, token: &str) -> reqwest::Response {
    app.http()
        .post(app.url("/api/v1/redeem"))
        .json(&RedeemInput { token: Some(token.to_string()), email: None, code: None })
        .send()
        .await
        .unwrap()
}

// ---- Tests ----

#[tokio::test]
async fn bootstrap_creates_admin_and_sends_link() {
    let app = boot("bootstrap", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.expect("bootstrap");

    let count = tiny_auth::db::count_users(&app.state.pool).await.unwrap();
    assert_eq!(count, 1);
    let admin = tiny_auth::db::get_user_by_email(&app.state.pool, "admin@example.com").await.unwrap();
    assert!(admin.is_admin());

    // Second run is a no-op (user table not empty).
    service::bootstrap_admin(&app.state).await.expect("bootstrap 2");
    assert_eq!(tiny_auth::db::count_users(&app.state.pool).await.unwrap(), 1);
}

#[tokio::test]
async fn bootstrap_without_admin_email_warns_but_does_not_fail() {
    let app = boot("bootstrap-none", None).await;
    service::bootstrap_admin(&app.state).await.expect("bootstrap");
    assert_eq!(tiny_auth::db::count_users(&app.state.pool).await.unwrap(), 0);
}

#[tokio::test]
async fn request_link_is_anti_enumerating() {
    let app = boot("enumeration", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();

    // Known and unknown emails get identical responses.
    for email in ["admin@example.com", "nobody@example.com"] {
        let resp = app
            .http()
            .post(app.url("/api/v1/request-link"))
            .json(&RequestLinkInput { email: email.to_string(), next: None })
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "email: {email}");
        let body: OkResponse = resp.json().await.unwrap();
        assert!(body.ok);
    }

    // But only the known user got a token in the DB.
    let known = service::request_link(&app.state, "admin@example.com", None, "login", "", Locale::En).await.unwrap();
    assert!(known.is_some());
    let unknown = service::request_link(&app.state, "nobody@example.com", None, "login", "", Locale::En).await.unwrap();
    assert!(unknown.is_none());
}

#[tokio::test]
async fn redeem_by_token_creates_working_session() {
    let app = boot("redeem-token", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;

    let resp = redeem_token(&app, &token).await;
    assert_eq!(resp.status(), 200);
    let result: RedeemResult = resp.json().await.unwrap();
    assert!(result.user.is_admin());
    assert!(!result.token.is_empty());

    // The session token validates.
    let resp = app.http().get(app.url("/api/v1/session")).bearer_auth(&result.token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let info: SessionInfo = resp.json().await.unwrap();
    assert_eq!(info.user.email, "admin@example.com");
}

#[tokio::test]
async fn redeem_by_email_and_code() {
    let app = boot("redeem-code", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (_token, code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;

    let resp = app
        .http()
        .post(app.url("/api/v1/redeem"))
        .json(&RedeemInput { token: None, email: Some("admin@example.com".to_string()), code: Some(code) })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let result: RedeemResult = resp.json().await.unwrap();
    assert_eq!(result.user.email, "admin@example.com");
}

#[tokio::test]
async fn redeem_tokens_are_single_use() {
    let app = boot("single-use", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;

    assert_eq!(redeem_token(&app, &token).await.status(), 200);
    // Second redeem of the same token fails.
    assert_eq!(redeem_token(&app, &token).await.status(), 401);
}

#[tokio::test]
async fn redeem_rejects_invalid_tokens_and_codes() {
    let app = boot("invalid", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();

    assert_eq!(redeem_token(&app, "does-not-exist").await.status(), 401);

    let resp = app
        .http()
        .post(app.url("/api/v1/redeem"))
        .json(&RedeemInput { token: None, email: Some("admin@example.com".to_string()), code: Some("000000".to_string()) })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn logout_invalidates_the_session() {
    let app = boot("logout", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let result: RedeemResult = redeem_token(&app, &token).await.json().await.unwrap();

    let session_status = async || app.http().get(app.url("/api/v1/session")).bearer_auth(&result.token).send().await.unwrap().status();
    assert_eq!(session_status().await, 200);

    let resp = app.http().post(app.url("/api/v1/logout")).bearer_auth(&result.token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(session_status().await, 401);
}

#[tokio::test]
async fn session_endpoint_requires_a_bearer_token() {
    let app = boot("session-anon", Some("admin@example.com")).await;
    let resp = app.http().get(app.url("/api/v1/session")).send().await.unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn invite_flow_creates_a_member_account() {
    let app = boot("invite", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (admin_token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let admin_session: RedeemResult = redeem_token(&app, &admin_token).await.json().await.unwrap();

    // Admin invites a new teammate.
    let resp = app
        .http()
        .post(app.url("/api/v1/admin/invites"))
        .bearer_auth(&admin_session.token)
        .json(&InviteInput { email: "new@example.com".to_string(), name: "New Person".to_string(), locale: None, role: None })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // The invite mail contains a link; redeeming it creates the member.
    // (Same service call the API handler makes, with the same name.)
    let (invite_token, _code) = request_token_and_code(&app.state, "new@example.com", "invite", "New Person").await;
    let resp = redeem_token(&app, &invite_token).await;
    assert_eq!(resp.status(), 200);
    let result: RedeemResult = resp.json().await.unwrap();
    assert_eq!(result.user.email, "new@example.com");
    assert_eq!(result.user.role, ROLE_MEMBER);
    assert_eq!(result.user.name, "New Person");

    // The new member shows up in the admin user list.
    let resp = app.http().get(app.url("/api/v1/admin/users")).bearer_auth(&admin_session.token).send().await.unwrap();
    let users: Vec<User> = resp.json().await.unwrap();
    assert_eq!(users.len(), 2);
}

#[tokio::test]
async fn admin_routes_reject_members_and_anonymous() {
    let app = boot("admin-guard", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();

    // Anonymous: 401.
    let resp = app.http().get(app.url("/api/v1/admin/users")).send().await.unwrap();
    assert_eq!(resp.status(), 401);

    // Member: 403. Bootstrap a member directly.
    tiny_auth::db::create_user(&app.state.pool, "member@example.com", "Mem", ROLE_MEMBER).await.unwrap();
    let (token, _code) = request_token_and_code(&app.state, "member@example.com", "login", "").await;
    let member: RedeemResult = redeem_token(&app, &token).await.json().await.unwrap();
    let resp = app.http().get(app.url("/api/v1/admin/users")).bearer_auth(&member.token).send().await.unwrap();
    assert_eq!(resp.status(), 403);
}

#[tokio::test]
async fn stack_secret_is_not_an_admin_credential() {
    // Every app holds the stack secret; it must not mint accounts (ADR 24).
    let app = boot("stack-secret", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    for path in ["/api/v1/admin/users"] {
        let resp = app.http().get(app.url(path)).bearer_auth("test-stack-secret").send().await.unwrap();
        assert_eq!(resp.status(), 401, "{path}");
    }
    let resp = app
        .http()
        .post(app.url("/api/v1/admin/invites"))
        .bearer_auth("test-stack-secret")
        .json(&InviteInput { email: "mallory@example.com".into(), name: String::new(), locale: None, role: None })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn user_directory_is_readable_with_the_stack_secret() {
    // Background jobs in other apps (mail ingest) have no session.
    let app = boot_with("directory", Some("admin@example.com"), Mailer::dev(), Some("test-stack-secret")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let resp = app.http().get(app.url("/api/v1/users")).bearer_auth("test-stack-secret").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let users: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(users[0]["email"], "admin@example.com");
    assert!(users[0].get("role").is_none(), "the directory has no roles");
    for token in [None, Some("wrong-secret")] {
        let req = app.http().get(app.url("/api/v1/users"));
        let req = match token {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        assert_eq!(req.send().await.unwrap().status(), 401);
    }
    // The secret still isn't an admin credential.
    let resp = app.http().get(app.url("/api/v1/admin/users")).bearer_auth("test-stack-secret").send().await.unwrap();
    assert_eq!(resp.status(), 401);
    // An admin session can read it too.
    let (admin_token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let admin_session: RedeemResult = redeem_token(&app, &admin_token).await.json().await.unwrap();
    let resp = app.http().get(app.url("/api/v1/users")).bearer_auth(&admin_session.token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn invite_to_existing_user_is_rejected() {
    let app = boot("invite-existing", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (admin_token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let admin_session: RedeemResult = redeem_token(&app, &admin_token).await.json().await.unwrap();

    let resp = app
        .http()
        .post(app.url("/api/v1/admin/invites"))
        .bearer_auth(&admin_session.token)
        .json(&InviteInput { email: "admin@example.com".to_string(), name: String::new(), locale: None, role: None })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400);
}

// ---- Web flow ----

#[tokio::test]
async fn web_login_redeem_sets_cookie_and_admin_page_works() {
    let app = boot("web-flow", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();

    // Login page renders.
    let resp = app.http().get(app.url("/login")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let html = resp.text().await.unwrap();
    assert!(html.contains("Email me a sign-in link"));
    // The code field follows once a link was asked for.
    assert!(!html.contains("one-time-code"));

    // Request a link via the web form (dev mode shows the mail inline).
    let resp = app
        .http()
        .post(app.url("/login"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("email=admin%40example.com&next=%2Fadmin")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    let html = resp.text().await.unwrap();
    assert!(html.contains("Dev mode"), "dev mail shown: {html}");
    let link = html
        .split("href=\"")
        .filter_map(|rest| rest.split('"').next())
        .find(|href| href.contains("/redeem?token="))
        .expect("magic link in page")
        // The mail link uses the configured public URL; point it at
        // this test's ephemeral server, and undo HTML escaping.
        .replace("http://127.0.0.1:3003", &format!("http://{}", app.addr))
        .replace("&amp;", "&");

    // Opening the link only shows a confirm page: no session yet, and
    // the token stays usable (mail scanners fetch links, ADR 22).
    let resp = app.http().get(&link).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp.headers().get("set-cookie").is_none(), "GET must not sign in");
    let html = resp.text().await.unwrap();
    assert!(html.contains("method=\"post\" action=\"/redeem\""), "confirm form: {html}");

    // Confirming POSTs the token: 303 redirect + session cookie.
    let query = link.split_once('?').unwrap().1.to_string();
    let resp =
        app.http().post(app.url("/redeem")).header("content-type", "application/x-www-form-urlencoded").body(query).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    let cookie = resp.headers().get("set-cookie").and_then(|v| v.to_str().ok()).expect("set-cookie header").to_string();
    assert!(cookie.contains("tiny_session="));
    assert!(cookie.contains("HttpOnly"));
    let location = resp.headers().get("location").and_then(|v| v.to_str().ok()).unwrap().to_string();
    assert_eq!(location, "/admin");

    // The cookie opens the admin page.
    let session_cookie = cookie.split(';').next().unwrap().to_string();
    let resp = app.http().get(app.url("/admin")).header("cookie", &session_cookie).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let html = resp.text().await.unwrap();
    assert!(html.contains("admin@example.com"));

    // Without the cookie, /admin redirects to login.
    let resp = app.http().get(app.url("/admin")).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    assert_eq!(resp.headers().get("location").unwrap().to_str().unwrap(), "/login");
}

#[tokio::test]
async fn web_redeem_with_bad_token_redirects_to_login_with_error() {
    let app = boot("web-bad-token", Some("admin@example.com")).await;
    let resp = app
        .http()
        .post(app.url("/redeem"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("token=bogus")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 303);
    let location = resp.headers().get("location").and_then(|v| v.to_str().ok()).unwrap().to_string();
    assert!(location.starts_with("/login?error="));
}

#[tokio::test]
async fn web_logout_clears_the_cookie() {
    let app = boot("web-logout", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, _code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let result: RedeemResult = redeem_token(&app, &token).await.json().await.unwrap();

    let resp = app.http().post(app.url("/logout")).header("cookie", format!("tiny_session={}", result.token)).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    let cookie = resp.headers().get("set-cookie").and_then(|v| v.to_str().ok()).unwrap().to_string();
    assert!(cookie.contains("Max-Age=0"));

    // The old session token no longer validates.
    let resp = app.http().get(app.url("/api/v1/session")).bearer_auth(&result.token).send().await.unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn health_endpoint_is_open() {
    let app = boot("health", None).await;
    let resp = app.http().get(app.url("/api/v1/health")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn sanitize_next_rejects_external_urls() {
    let app = boot("next", None).await;
    // Relative paths are fine.
    assert_eq!(service::sanitize_next(&app.state, Some("/orders")).unwrap(), "/orders");
    // Suite app public URLs are fine.
    assert!(service::sanitize_next(&app.state, Some("http://127.0.0.1:3000/contacts")).is_ok());
    // External URLs are rejected.
    assert!(service::sanitize_next(&app.state, Some("https://evil.example/phish")).is_err());
    // Protocol-relative URLs are rejected.
    assert!(service::sanitize_next(&app.state, Some("//evil.example")).is_err());
    // Origins are compared exactly, not by prefix (ADR 22).
    for bad in [
        "http://127.0.0.1:3000.evil.example/",
        "http://127.0.0.1:30000/",
        "http://127.0.0.1:3000@evil.example/",
        "/\\evil.example",
        "javascript:alert(1)",
    ] {
        assert!(service::sanitize_next(&app.state, Some(bad)).is_err(), "accepted: {bad}");
    }
}

// ---- Brute-force and abuse limits (ADR 22) ----

async fn redeem_code_api(app: &TestApp, email: &str, code: &str) -> reqwest::Response {
    app.http().post(app.url("/api/v1/redeem")).json(&serde_json::json!({ "email": email, "code": code })).send().await.unwrap()
}

fn wrong_code(right: &str) -> String {
    if right == "000000" {
        "000001".into()
    } else {
        "000000".into()
    }
}

#[tokio::test]
async fn code_stops_working_after_too_many_wrong_guesses() {
    let app = boot("code-attempts", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    for _ in 0..service::MAX_ATTEMPTS_PER_TOKEN {
        let resp = redeem_code_api(&app, "admin@example.com", &wrong_code(&code)).await;
        assert_eq!(resp.status(), 401);
    }
    // The right code no longer works for this token...
    assert_eq!(redeem_code_api(&app, "admin@example.com", &code).await.status(), 401);
    // ...but the link still does.
    assert_eq!(redeem_token(&app, &token).await.status(), 200);
}

#[tokio::test]
async fn code_sign_in_locks_after_too_many_failures_per_email() {
    let app = boot("code-lockout", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    for _ in 0..service::MAX_CODE_FAILURES {
        redeem_code_api(&app, "admin@example.com", "123456").await;
    }
    // Even a freshly issued, correct code is refused for now.
    let (token, code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let resp = redeem_code_api(&app, "admin@example.com", &code).await;
    assert_eq!(resp.status(), 401);
    assert!(resp.text().await.unwrap().contains("\"code\":\"code-attempts-exceeded\""));
    // The link is unaffected.
    assert_eq!(redeem_token(&app, &token).await.status(), 200);
}

#[tokio::test]
async fn a_new_request_retires_the_previous_code() {
    let app = boot("retire", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (old_token, old_code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let (_new_token, new_code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    if old_code != new_code {
        assert_eq!(redeem_code_api(&app, "admin@example.com", &old_code).await.status(), 401);
    }
    assert_eq!(redeem_token(&app, &old_token).await.status(), 401);
    assert_eq!(redeem_code_api(&app, "admin@example.com", &new_code).await.status(), 200);
}

#[tokio::test]
async fn link_requests_are_rate_limited_per_email() {
    let app = boot("rate-limit", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap(); // request 1
    for _ in 1..service::MAX_LINK_REQUESTS {
        let sent = service::request_link(&app.state, "admin@example.com", None, "login", "", Locale::En).await.unwrap();
        assert!(sent.is_some());
    }
    let sent = service::request_link(&app.state, "admin@example.com", None, "login", "", Locale::En).await.unwrap();
    assert!(sent.is_none(), "request over the limit sends nothing");
    // The API answers exactly as for any other request.
    let resp =
        app.http().post(app.url("/api/v1/request-link")).json(&serde_json::json!({ "email": "admin@example.com" })).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

/// Whoever knows a person's email can ask for links too. That neither
/// uses up the person's own requests nor cancels their link (ADR 68).
#[tokio::test]
async fn others_cannot_use_up_a_persons_link_requests() {
    let app = boot("rate-limit-clients", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap(); // request 1, by the app
    let ask = |client: &'static str| service::request_sign_in_link(&app.state, client, "admin@example.com", None, Locale::En);

    let mine = ask("192.0.2.1").await.unwrap().expect("my link");
    for _ in 0..service::MAX_LINK_REQUESTS {
        assert!(ask("198.51.100.7").await.unwrap().is_some());
    }
    assert!(ask("198.51.100.7").await.unwrap().is_none(), "the other client is out of requests");
    // My code stopped working with the newer one, my link did not.
    assert_eq!(redeem_code_api(&app, "admin@example.com", &mail_code(&mine.body)).await.status(), 401);
    assert_eq!(redeem_token(&app, &mail_token(&mine.body)).await.status(), 200);
    // And I can still ask for another, code included.
    let again = ask("192.0.2.1").await.unwrap().expect("a new link for me");
    assert_eq!(redeem_code_api(&app, "admin@example.com", &mail_code(&again.body)).await.status(), 200);

    // However many clients ask, the mailbox gets a bounded number.
    let mut sent = 0;
    for client in ["203.0.113.1", "203.0.113.2", "203.0.113.3", "203.0.113.4", "203.0.113.5"] {
        for _ in 0..service::MAX_LINK_REQUESTS {
            sent += i64::from(ask(client).await.unwrap().is_some());
        }
    }
    assert_eq!(sent + 1 + 1 + service::MAX_LINK_REQUESTS + 1, service::MAX_LINK_REQUESTS_PER_EMAIL);
}

#[tokio::test]
async fn web_login_notice_is_identical_for_known_and_unknown_emails() {
    // Real SMTP mode (to a dead port: delivery fails in the background).
    let mailer = Mailer::smtp("127.0.0.1", 1, tiny_auth::mailer::SmtpTls::None, None, "tiny-auth@localhost").expect("smtp mailer");
    let app = boot_with_mailer("web-enum", Some("admin@example.com"), mailer).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let mut pages = Vec::new();
    for email in ["admin%40example.com", "nobody%40example.com"] {
        let html = app
            .http()
            .post(app.url("/login"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("email={email}"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        // The page names the address it was asked for, and nothing else
        // about it.
        assert!(html.contains("one-time-code"));
        pages.push(html.replace("admin@example.com", "<email>").replace("nobody@example.com", "<email>"));
    }
    assert!(pages[0].contains("sign-in link is on its way"));
    assert_eq!(pages[0], pages[1], "known and unknown emails must render the same page");
}

/// The sign-in page asks for the address once: the code step carries it
/// along, and a wrong code stays on that step.
#[tokio::test]
async fn web_login_asks_for_the_email_once() {
    let app = boot("web-one-email", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let form = |path: &str, body: String| {
        app.http().post(app.url(path)).header("content-type", "application/x-www-form-urlencoded").body(body).send()
    };

    let first = app.http().get(app.url("/login")).send().await.unwrap().text().await.unwrap();
    assert_eq!(first.matches("type=\"email\"").count(), 1);
    assert!(!first.contains("name=\"code\""), "the code is asked for after the link was sent");

    let step = form("/login", "email=admin%40example.com".to_string()).await.unwrap().text().await.unwrap();
    assert!(!step.contains("type=\"email\""));
    assert!(step.contains("<input type=\"hidden\" name=\"email\" value=\"admin@example.com\">"));
    assert!(step.contains("name=\"code\""));

    let wrong = form("/redeem-code", "email=admin%40example.com&code=000000".to_string()).await.unwrap();
    assert!(wrong.headers().get("set-cookie").is_none());
    let wrong = wrong.text().await.unwrap();
    assert!(wrong.contains("notification is-danger"));
    assert!(wrong.contains("name=\"code\""), "a wrong code stays on the code step");

    let (_token, code) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let ok = form("/redeem-code", format!("email=admin%40example.com&code={code}")).await.unwrap();
    assert!(ok.headers().get("set-cookie").is_some() || ok.url().path() != "/redeem-code", "the right code signs in");
}

#[tokio::test]
async fn web_redeem_ignores_an_unsafe_next_override() {
    let app = boot("web-next", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (token, _) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let resp = app
        .http()
        .post(app.url("/redeem"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("token={token}&next=%2F%5Cevil.example"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 303);
    assert_eq!(resp.headers().get("location").unwrap(), "/");
}

#[tokio::test]
async fn dev_toolbar_publishes_latest_link_and_clears_on_redeem() {
    let (db_url, _path) = temp_db_url("toolbar");
    let pool = tiny_core::db::init_pool(&db_url, tiny_auth::migrator()).await.expect("pool");
    let toolbar = tiny_ui::DevToolbar::new("tiny-auth", vec![], true);
    let state = AppState { pool, mailer: Mailer::dev(), config: test_config(), dev_toolbar: toolbar.clone() };

    // Bootstrap publishes the admin's link to the toolbar.
    service::bootstrap_admin(&state).await.expect("bootstrap");
    let rendered = toolbar.render();
    assert!(rendered.contains("DEV MODE"));
    assert!(rendered.contains("/redeem?token="), "bootstrap link shown");
    assert!(rendered.contains("admin@example.com"));

    // A new request replaces it.
    let mail = service::request_link(&state, "admin@example.com", None, "login", "", Locale::En).await.expect("request").expect("mail");
    let token = mail_token(&mail.body);
    assert!(toolbar.render().contains(&token), "latest link shown");

    // Redeeming consumes the link and clears the toolbar slot.
    service::redeem(&state, &RedeemInput { token: Some(token), email: None, code: None }).await.expect("redeem");
    assert!(!toolbar.render().contains("/redeem?token="), "cleared after redeem");
}

#[tokio::test]
async fn dev_toolbar_escapes_user_input_in_the_link_slot() {
    let (db_url, _path) = temp_db_url("toolbar-xss");
    let pool = tiny_core::db::init_pool(&db_url, tiny_auth::migrator()).await.expect("pool");
    let toolbar = tiny_ui::DevToolbar::new("tiny-auth", vec![], true);
    let state = AppState { pool: pool.clone(), mailer: Mailer::dev(), config: test_config(), dev_toolbar: toolbar.clone() };
    // An email that passes validation but contains markup.
    let evil = "\"><script>alert(1)</script>@x.com";
    tiny_auth::db::create_user(&pool, evil, "Evil", ROLE_MEMBER).await.expect("create user");
    service::request_link(&state, evil, None, "login", "", Locale::En).await.expect("request").expect("mail");
    let rendered = toolbar.render();
    assert!(!rendered.contains("<script>"), "raw markup must not reach the toolbar: {rendered}");
    assert!(rendered.contains("&lt;script&gt;"), "escaped: {rendered}");
}

#[tokio::test]
async fn disabled_mailer_delivers_nothing_and_stays_anti_enumerating() {
    let (db_url, _path) = temp_db_url("mail-disabled");
    let pool = tiny_core::db::init_pool(&db_url, tiny_auth::migrator()).await.expect("pool");
    let toolbar = tiny_ui::DevToolbar::new("tiny-auth", vec![], true);
    let state = AppState { pool: pool.clone(), mailer: Mailer::disabled(), config: test_config(), dev_toolbar: toolbar.clone() };
    tiny_auth::db::create_user(&pool, "admin@example.com", "Admin", ROLE_ADMIN).await.expect("user");

    // Known user: delivery fails -> Ok(None), logged, no toolbar link.
    let known = service::request_link(&state, "admin@example.com", None, "login", "", Locale::En).await.expect("no error surfaces");
    assert!(known.is_none(), "disabled mailer sends nothing");
    assert!(!toolbar.render().contains("/redeem?token="), "no link published without explicit dev mode");

    // Unknown user: identical result (anti-enumeration, ADR 17/21).
    let unknown = service::request_link(&state, "nobody@example.com", None, "login", "", Locale::En).await.expect("no error surfaces");
    assert!(unknown.is_none());
}

// ---- Single sign-on across hostnames (ADR 23) ----

#[test]
fn cookie_domain_and_secure_attributes() {
    let mut config = test_config();
    assert_eq!(config.cookie_attributes(), "; Path=/; HttpOnly; SameSite=Lax");
    config.cookie_domain = Some("example.com".into());
    config.cookie_secure = true;
    assert_eq!(config.cookie_attributes(), "; Path=/; HttpOnly; SameSite=Lax; Domain=example.com; Secure");
}

#[test]
fn cookie_domain_must_contain_the_auth_host() {
    let mut config = test_config();
    config.public_url = "https://auth.example.com".into();
    config.cookie_domain = Some("example.com".into());
    assert!(config.validate().is_ok());
    config.cookie_domain = Some("other.com".into());
    assert!(config.validate().is_err());
    // A suffix that isn't a label boundary doesn't count.
    config.public_url = "https://auth.notexample.com".into();
    config.cookie_domain = Some("example.com".into());
    assert!(config.validate().is_err());
}

#[tokio::test]
async fn login_form_keeps_a_suite_app_return_url() {
    let app = boot("login-next", Some("admin@example.com")).await;
    let next = "http://127.0.0.1:3000/contacts";
    let html =
        app.http().get(app.url(&format!("/login?next={}", tiny_core::web::urlencode(next)))).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(&format!("name=\"next\" value=\"{next}\"")), "{html}");
    // A foreign URL is dropped.
    let html = app.http().get(app.url("/login?next=https%3A%2F%2Fevil.example%2F")).send().await.unwrap().text().await.unwrap();
    assert!(!html.contains("evil.example"));
}

// ---- User lifecycle (ADR 24) ----

async fn admin_and_member(app: &TestApp) -> (RedeemResult, RedeemResult) {
    service::bootstrap_admin(&app.state).await.unwrap();
    let (t, _) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let admin: RedeemResult = redeem_token(app, &t).await.json().await.unwrap();
    let (t, _) = request_token_and_code(&app.state, "member@example.com", "invite", "M").await;
    let member: RedeemResult = redeem_token(app, &t).await.json().await.unwrap();
    (admin, member)
}

async fn session_status(app: &TestApp, token: &str) -> u16 {
    app.http().get(app.url("/api/v1/session")).bearer_auth(token).send().await.unwrap().status().as_u16()
}

#[tokio::test]
async fn admin_can_change_roles_revoke_and_remove_users() {
    let app = boot("lifecycle", Some("admin@example.com")).await;
    let (admin, member) = admin_and_member(&app).await;
    let mid = member.user.id;

    // Members can't manage users.
    let resp =
        app.http().delete(app.url(&format!("/api/v1/admin/users/{}", admin.user.id))).bearer_auth(&member.token).send().await.unwrap();
    assert_eq!(resp.status(), 403);

    // Promote, then demote again.
    let user: User = app
        .http()
        .put(app.url(&format!("/api/v1/admin/users/{mid}")))
        .bearer_auth(&admin.token)
        .json(&UpdateUserInput { role: "admin".into() })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(user.is_admin());
    let resp = app
        .http()
        .put(app.url(&format!("/api/v1/admin/users/{mid}")))
        .bearer_auth(&admin.token)
        .json(&UpdateUserInput { role: "owner".into() })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400, "unknown role rejected");

    // Sign out everywhere ends the member's session.
    assert_eq!(session_status(&app, &member.token).await, 200);
    let resp =
        app.http().post(app.url(&format!("/api/v1/admin/users/{mid}/revoke-sessions"))).bearer_auth(&admin.token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(session_status(&app, &member.token).await, 401);

    // Removing the user deletes the account; they can't sign in again.
    let resp = app.http().delete(app.url(&format!("/api/v1/admin/users/{mid}"))).bearer_auth(&admin.token).send().await.unwrap();
    assert_eq!(resp.status(), 204);
    assert!(!db_user_exists(&app, "member@example.com").await);
    let sent = service::request_link(&app.state, "member@example.com", None, "login", "", Locale::En).await.unwrap();
    assert!(sent.is_none(), "removed users get no sign-in link");
}

async fn db_user_exists(app: &TestApp, email: &str) -> bool {
    tiny_auth::db::get_user_by_email(&app.state.pool, email).await.is_ok()
}

#[tokio::test]
async fn the_last_admin_cannot_be_demoted_or_removed() {
    let app = boot("last-admin", Some("admin@example.com")).await;
    let (admin, _member) = admin_and_member(&app).await;
    let aid = admin.user.id;
    let resp = app
        .http()
        .put(app.url(&format!("/api/v1/admin/users/{aid}")))
        .bearer_auth(&admin.token)
        .json(&UpdateUserInput { role: "member".into() })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400);
    let resp = app.http().delete(app.url(&format!("/api/v1/admin/users/{aid}"))).bearer_auth(&admin.token).send().await.unwrap();
    assert_eq!(resp.status(), 400);
    assert!(db_user_exists(&app, "admin@example.com").await);
}

#[tokio::test]
async fn invites_last_longer_than_sign_in_links() {
    let app = boot("invite-ttl", Some("admin@example.com")).await;
    let mail = service::request_link(&app.state, "new@example.com", None, "invite", "", Locale::En).await.unwrap().unwrap();
    assert!(mail.body.contains("expire in 72 hours"), "{}", mail.body);
    let ttl_hours: f64 =
        sqlx::query_scalar("SELECT (julianday(expires_at) - julianday(created_at)) * 24 FROM magic_tokens ORDER BY id DESC LIMIT 1")
            .fetch_one(&app.state.pool)
            .await
            .unwrap();
    assert!((ttl_hours - 72.0).abs() < 0.1, "ttl {ttl_hours}");
}

#[tokio::test]
async fn admin_page_offers_user_actions() {
    let app = boot("admin-actions", Some("admin@example.com")).await;
    let (admin, member) = admin_and_member(&app).await;
    let cookie = format!("tiny_session={}", admin.token);
    let html = app.http().get(app.url("/admin")).header("cookie", &cookie).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(&format!("/admin/users/{}/delete", member.user.id)));
    assert!(!html.contains(&format!("/admin/users/{}/delete", admin.user.id)), "no self-remove button");
    // Web removal works and redirects back with a notice.
    let resp = app.http().post(app.url(&format!("/admin/users/{}/delete", member.user.id))).header("cookie", &cookie).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    assert!(resp.headers().get("location").unwrap().to_str().unwrap().starts_with("/admin?done="));
    assert!(!db_user_exists(&app, "member@example.com").await);
}

/// i18n plan step 6: sign-in mails go out in the recipient's stored
/// language when they have one, overriding the request locale.
#[tokio::test]
async fn signin_mail_uses_the_recipients_stored_locale() {
    let app = boot("mail-locale", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let admin = tiny_auth::db::get_user_by_email(&app.state.pool, "admin@example.com").await.unwrap();

    // No preference yet: the request locale decides.
    let mail = service::request_link(&app.state, "admin@example.com", None, "login", "", Locale::En).await.unwrap().unwrap();
    assert_eq!(mail.subject, "Your sign-in link");

    // Store a German preference: the mail turns German even when the
    // request locale is English.
    service::update_preferences(&app.state, admin.id, "de", "", None).await.unwrap();
    let mail = service::request_link(&app.state, "admin@example.com", None, "login", "", Locale::En).await.unwrap().unwrap();
    assert_eq!(mail.subject, "Dein Anmeldelink");
    assert!(mail.body.starts_with("Hallo,"), "{}", mail.body);
    // And the dev-mode extraction still finds link + code.
    assert!(mail_token(&mail.body).len() > 10);
    assert_eq!(mail_code(&mail.body).len(), 6);
}

/// i18n plan step 6: invite mails use the language the inviting
/// admin picked.
#[tokio::test]
async fn invite_mail_uses_the_picked_locale() {
    let app = boot("invite-mail-locale", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();

    let mail = service::request_link(&app.state, "new@example.com", None, "invite", "", Locale::De).await.unwrap().unwrap();
    assert_eq!(mail.subject, "Du bist ins Team eingeladen");
    assert!(mail.body.contains("72 Stunden"), "{}", mail.body);
    assert_eq!(mail_code(&mail.body).len(), 6);
}

// ---- Sign-in hardening (ADR 59) ----

/// The pages act on the session cookie, so a state-changing request
/// must come from tiny-auth's own pages: a sibling app of the stack
/// (same site, so `SameSite=Lax` lets the cookie through) can't sign
/// someone out, and can't make a browser redeem a link.
#[tokio::test]
async fn pages_refuse_writes_from_other_origins() {
    let app = boot("same-origin", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (admin, member) = admin_and_member(&app).await;
    let cookie = format!("tiny_session={}", admin.token);
    let own = format!("http://{}", app.addr);
    let remove = format!("/admin/users/{}/delete", member.user.id);

    // What other origins look like: the browser's own verdict, an
    // `Origin` that isn't ours, and no header at all.
    let refused: [&[(&str, &str)]; 5] = [
        &[("sec-fetch-site", "same-site")],
        &[("sec-fetch-site", "cross-site")],
        // Typed into the address bar: not a page of ours either.
        &[("sec-fetch-site", "none")],
        &[("origin", "http://wiki.example.com")],
        &[],
    ];
    for headers in refused {
        let mut req = app.bare_http().post(app.url(&remove)).header("cookie", &cookie);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        assert_eq!(req.send().await.unwrap().status(), 403, "{headers:?}");
    }
    assert!(db_user_exists(&app, "member@example.com").await, "nothing was removed");
    // A matching `Origin` doesn't outvote the browser saying "same-site".
    let resp = app
        .bare_http()
        .post(app.url("/logout"))
        .header("cookie", &cookie)
        .header("origin", &own)
        .header("sec-fetch-site", "same-site")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);
    assert_eq!(session_status(&app, &admin.token).await, 200, "still signed in");

    // Signing in is covered too: no site can make a browser redeem a
    // link (and so sign someone into an account that isn't theirs).
    let (token, _) = request_token_and_code(&app.state, "admin@example.com", "login", "").await;
    let redeem = |client: reqwest::Client| {
        client.post(app.url("/redeem")).header("content-type", "application/x-www-form-urlencoded").body(format!("token={token}")).send()
    };
    assert_eq!(redeem(app.bare_http()).await.unwrap().status(), 403);
    assert_eq!(redeem(app.http()).await.unwrap().status(), 303, "the link was not used up by the refused request");

    // Our own pages: by fetch metadata, or by `Origin` in a browser without it.
    let resp =
        app.bare_http().post(app.url(&remove)).header("cookie", &cookie).header("sec-fetch-site", "same-origin").send().await.unwrap();
    assert_eq!(resp.status(), 303);
    assert!(!db_user_exists(&app, "member@example.com").await);
    let resp = app.bare_http().post(app.url("/logout")).header("cookie", &cookie).header("origin", &own).send().await.unwrap();
    assert_eq!(resp.status(), 303);

    // Reading is never refused, and the API takes bearer tokens only,
    // which no other site can attach: no `Origin` needed.
    let resp = app.bare_http().get(app.url("/login")).header("sec-fetch-site", "cross-site").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let resp = app
        .bare_http()
        .post(app.url("/api/v1/request-link"))
        .json(&RequestLinkInput { email: "admin@example.com".to_string(), next: None })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
}

/// An invitation carries the role it grants: a guest is invited as a
/// guest, not as a member to be demoted later.
#[tokio::test]
async fn an_invitation_grants_the_role_it_was_sent_with() {
    let app = boot("invite-role", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    let (admin, member) = admin_and_member(&app).await;
    let invite = |email: &str, role: Option<&str>| {
        app.http()
            .post(app.url("/api/v1/admin/invites"))
            .bearer_auth(&admin.token)
            .json(&InviteInput { email: email.to_string(), name: String::new(), locale: None, role: role.map(str::to_string) })
            .send()
    };
    let stored_role = |email: &'static str| {
        let pool = app.state.pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT role FROM magic_tokens WHERE email = ?1 AND purpose = 'invite' ORDER BY id DESC LIMIT 1",
            )
            .bind(email)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };

    // Over the API: the role is stored with the invitation…
    assert_eq!(invite("guest@example.com", Some("guest")).await.unwrap().status(), 200);
    assert_eq!(stored_role("guest@example.com").await, ROLE_GUEST);
    // …no role means a member, as before…
    assert_eq!(invite("plain@example.com", None).await.unwrap().status(), 200);
    assert_eq!(stored_role("plain@example.com").await, ROLE_MEMBER);
    // …and something that isn't a role is refused.
    let resp = invite("owner@example.com", Some("owner")).await.unwrap();
    assert_eq!(resp.status(), 400);
    assert_eq!(resp.json::<serde_json::Value>().await.unwrap()["code"], "role-invalid");
    // Inviting stays with those who manage users.
    let resp = app
        .http()
        .post(app.url("/api/v1/admin/invites"))
        .bearer_auth(&member.token)
        .json(&InviteInput { email: "x@example.com".into(), name: String::new(), locale: None, role: Some("guest".into()) })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 403);

    // Accepting creates the account with the stored role.
    let admin_user = tiny_auth::db::get_user_by_email(&app.state.pool, "admin@example.com").await.unwrap();
    let mail = service::invite(&app.state, &admin_user, "Tax@Example.com", "Tax Adviser", ROLE_GUEST, Locale::En).await.unwrap().unwrap();
    let accepted: RedeemResult = redeem_token(&app, &mail_token(&mail.body)).await.json().await.unwrap();
    assert_eq!((accepted.user.email.as_str(), accepted.user.role.as_str()), ("tax@example.com", ROLE_GUEST));
    let session: SessionInfo =
        app.http().get(app.url("/api/v1/session")).bearer_auth(&accepted.token).send().await.unwrap().json().await.unwrap();
    assert!(session.user.is_guest());
    let mail = service::invite(&app.state, &admin_user, "boss@example.com", "", ROLE_ADMIN, Locale::En).await.unwrap().unwrap();
    let accepted: RedeemResult = redeem_token(&app, &mail_token(&mail.body)).await.json().await.unwrap();
    assert_eq!(accepted.user.role, ROLE_ADMIN);
    // An invitation from before the role column (the column's default,
    // which `request_link` also writes) still makes a member.
    let (token, _) = request_token_and_code(&app.state, "old@example.com", "invite", "").await;
    let accepted: RedeemResult = redeem_token(&app, &token).await.json().await.unwrap();
    assert_eq!(accepted.user.role, ROLE_MEMBER);

    // Nobody grants more than they hold; only admins invite today.
    assert_eq!(service::grantable_roles(&admin_user), ROLES);
    assert_eq!(service::grantable_roles(&member.user), [ROLE_MEMBER, ROLE_GUEST]);
    let err = service::invite(&app.state, &member.user, "up@example.com", "", ROLE_ADMIN, Locale::En).await.unwrap_err();
    assert!(matches!(err, tiny_auth::AppError::Forbidden(_)), "{err:?}");
    assert!(!db_user_exists(&app, "up@example.com").await);
    let none: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM magic_tokens WHERE email = 'up@example.com'").fetch_one(&app.state.pool).await.unwrap();
    assert_eq!(none, 0, "no invitation was written");

    // The admin page: a role picker, member preselected; the form sends the role.
    let cookie = format!("tiny_session={}", admin.token);
    let html = app.http().get(app.url("/admin")).header("cookie", &cookie).send().await.unwrap().text().await.unwrap();
    let picker =
        html.split(r#"<select id="invite-role" name="role""#).nth(1).and_then(|rest| rest.split("</select>").next()).expect("role picker");
    assert!(picker.contains(r#"<option value="member" selected>"#) && picker.contains(r#"<option value="guest">"#), "{picker}");
    let resp = app
        .http()
        .post(app.url("/admin/invite"))
        .header("cookie", &cookie)
        .form(&[("email", "form@example.com"), ("name", "Form"), ("locale", "en"), ("role", "guest")])
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(stored_role("form@example.com").await, ROLE_GUEST);
    // A form without the field (an open tab from before the upgrade): a member.
    let resp =
        app.http().post(app.url("/admin/invite")).header("cookie", &cookie).form(&[("email", "tab@example.com")]).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(stored_role("tab@example.com").await, ROLE_MEMBER);
    let resp = app
        .http()
        .post(app.url("/admin/invite"))
        .header("cookie", &cookie)
        .form(&[("email", "bad@example.com"), ("role", "owner")])
        .send()
        .await
        .unwrap();
    // Refused: the page again, with what was typed.
    assert_eq!(resp.status(), 422);
    assert!(resp.text().await.unwrap().contains(r#"value="bad@example.com""#));
}

async fn request_link_as(app: &TestApp, client: &str, email: &str) -> reqwest::Response {
    // The test server's peer is loopback, so it is believed like the
    // stack's proxy would be: the header names the client.
    app.http()
        .post(app.url("/api/v1/request-link"))
        .header("x-forwarded-for", client)
        .json(&RequestLinkInput { email: email.to_string(), next: None })
        .send()
        .await
        .unwrap()
}

/// Link requests are limited per client address, whatever email they
/// ask for, and apart from the wrong-code counter: flooding requests
/// for someone's address doesn't stop their link or code from working.
#[tokio::test]
async fn link_requests_are_limited_per_client_address() {
    let app = boot("client-throttle", Some("admin@example.com")).await;
    service::bootstrap_admin(&app.state).await.unwrap();
    tiny_auth::db::create_user(&app.state.pool, "victim@example.com", "V", ROLE_MEMBER).await.unwrap();
    let (_link, code) = request_token_and_code(&app.state, "victim@example.com", "login", "").await;

    // One address asks for links for addresses that have no account:
    // nothing is stored per email, and the limit still arrives.
    for i in 0..service::MAX_LINK_REQUESTS_PER_CLIENT {
        let resp = request_link_as(&app, "198.51.100.7", &format!("nobody{i}@example.com")).await;
        assert_eq!(resp.status(), 200, "request {i}");
    }
    // Past it: the same answer for an account and for none.
    let mut answers = Vec::new();
    for email in ["victim@example.com", "nobody@example.com"] {
        let resp = request_link_as(&app, "198.51.100.7", email).await;
        assert_eq!(resp.status(), 429, "{email}");
        answers.push(resp.text().await.unwrap());
    }
    assert_eq!(answers[0], answers[1]);
    assert!(answers[0].contains(r#""code":"link-requests-throttled""#), "{}", answers[0]);
    // The sign-in page says so as well, again whatever the email.
    let page = |email: &'static str| {
        let req = app.http().post(app.url("/login")).header("x-forwarded-for", "198.51.100.7").form(&[("email", email)]);
        async move { req.send().await.unwrap().text().await.unwrap() }
    };
    let (known, unknown) = (page("victim@example.com").await, page("nobody@example.com").await);
    assert!(known.contains("Too many sign-in links were requested"), "{known}");
    assert_eq!(known.replace("victim@example.com", ""), unknown.replace("nobody@example.com", ""));

    // The victim was never mailed by the refused requests, their link
    // from before still works, and so would their code: nothing here
    // counts as a wrong code.
    let failures: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM code_failures").fetch_one(&app.state.pool).await.unwrap();
    assert_eq!(failures, 0);
    let live: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM magic_tokens WHERE email = 'victim@example.com' AND used_at IS NULL")
        .fetch_one(&app.state.pool)
        .await
        .unwrap();
    assert_eq!(live, 1, "the refused requests issued nothing and retired nothing");
    assert_eq!(redeem_code_api(&app, "victim@example.com", &code).await.status(), 200);

    // Another address is not affected.
    assert_eq!(request_link_as(&app, "203.0.113.9", "victim@example.com").await.status(), 200);
    // One row per address, not per request.
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM link_request_clients").fetch_one(&app.state.pool).await.unwrap();
    assert_eq!(rows, 2);
}

/// The table behind the per-address limit can't be grown by sending
/// many addresses: past the cap they share one counter, and ended
/// windows are cleared.
#[tokio::test]
async fn the_client_throttle_table_is_bounded() {
    let app = boot("client-throttle-bound", None).await;
    let pool = &app.state.pool;
    let count =
        |client: String| async move { tiny_auth::db::count_link_request(pool, &client, "-15 minutes", 2, 3, "overflow").await.unwrap() };
    let rows = || async { sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM link_request_clients").fetch_one(pool).await.unwrap() };

    // Three addresses get a row each; the limit is per address.
    for client in ["a", "b", "c"] {
        assert!(count(client.to_string()).await);
    }
    assert!(count("a".to_string()).await);
    assert!(!count("a".to_string()).await, "third request of a");
    assert!(!count("a".to_string()).await, "and it stays refused");
    assert_eq!(rows().await, 3);
    let a: i64 = sqlx::query_scalar("SELECT requests FROM link_request_clients WHERE client = 'a'").fetch_one(pool).await.unwrap();
    assert_eq!(a, 2, "refused requests aren't counted on");

    // A flood of new addresses shares one more row, with the same limit.
    let mut allowed = 0;
    for i in 0..50 {
        if count(format!("flood-{i}")).await {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 2);
    assert_eq!(rows().await, 4);
    // Addresses with a row keep their own count.
    assert!(count("b".to_string()).await);

    // When the window has ended the rows go, and everyone starts over.
    sqlx::query("UPDATE link_request_clients SET window_start = strftime('%Y-%m-%dT%H:%M:%fZ','now','-16 minutes')")
        .execute(pool)
        .await
        .unwrap();
    assert!(count("a".to_string()).await);
    assert_eq!(rows().await, 1);
}
