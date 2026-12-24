//! Middleware behavior tests: boot a real tiny-auth plus a dummy
//! "protected app" with `auth_mw` mounted, and verify the enforcement
//! rules over real HTTP (ADR 17).

use axum::{routing::get, Json, Router};
use tiny_auth::mailer::Mailer;
use tiny_auth::{service, AppState, AuthConfig};
use tiny_auth_client::{auth_mw, AuthClient};

const STACK_SECRET: &str = "test-stack-secret";

fn temp_db_url(tag: &str) -> String {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-auth-client-test-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    format!("sqlite:{}", path.display())
}

/// Boot a real tiny-auth with a bootstrapped admin; returns its addr.
async fn boot_auth(tag: &str) -> std::net::SocketAddr {
    let pool = tiny_core::db::init_pool(&temp_db_url(tag), tiny_auth::migrator()).await.expect("init pool");
    let config = AuthConfig {
        admin_email: Some("admin@example.com".to_string()),
        public_url: "http://127.0.0.1:3003".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: None,
        stack_secret_previous: None,
    };
    let state =
        AppState { pool: pool.clone(), mailer: Mailer::dev(), config: config.clone(), dev_toolbar: tiny_ui::DevToolbar::disabled() };
    service::bootstrap_admin(&state).await.expect("bootstrap");
    let (addr, _handle) =
        tiny_auth::spawn_ephemeral(pool, Mailer::dev(), config, tiny_ui::DevToolbar::disabled()).await.expect("spawn auth");
    addr
}

/// A dummy protected app: one web page, one API endpoint, health, static.
fn protected_app(auth: AuthClient) -> Router {
    Router::new()
        .route("/", get(|| async { "web page" }))
        .route("/api/v1/things", get(|| async { Json(serde_json::json!({"ok": true})) }))
        .route("/api/v1/health", get(|| async { Json(serde_json::json!({"status": "ok"})) }))
        .route("/static/suite.css", get(|| async { "css" }))
        .route("/things", axum::routing::post(|| async { "created" }).delete(|| async { "deleted" }))
        .route("/api/v1/things/{id}", axum::routing::put(|| async { "updated" }))
        .route("/s/{token}/answer", axum::routing::post(|| async { "answered" }))
        .route("/attach/upload", axum::routing::post(|| async { "attached" }))
        .layer(axum::middleware::from_fn_with_state(auth, auth_mw))
}

async fn spawn(app: Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

fn http() -> reqwest::Client {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap()
}

/// Redeem a magic link against the real auth server; returns the
/// session token.
async fn login(auth_addr: std::net::SocketAddr) -> String {
    // Request a link through the web form; dev mode shows the mail
    // (the API's request-link response is deliberately token-less).
    let resp = http()
        .post(format!("http://{auth_addr}/login"))
        .header("origin", format!("http://{auth_addr}"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("email=admin%40example.com")
        .send()
        .await
        .unwrap();
    let html = resp.text().await.unwrap();
    let link = html
        .split("href=\"")
        .filter_map(|rest| rest.split('"').next())
        .find(|href| href.contains("/redeem?token="))
        .expect("magic link in dev-mode page")
        .replace("http://127.0.0.1:3003", &format!("http://{auth_addr}"))
        .replace("&amp;", "&");
    // The link opens a confirm page; the sign-in itself is a POST.
    let query = link.split_once('?').unwrap().1.to_string();
    let resp = http()
        .post(format!("http://{auth_addr}/redeem"))
        .header("origin", format!("http://{auth_addr}"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(query)
        .send()
        .await
        .unwrap();
    let cookie = resp.headers().get("set-cookie").and_then(|v| v.to_str().ok()).expect("set-cookie").to_string();
    cookie.split(';').next().unwrap().strip_prefix("tiny_session=").unwrap().to_string()
}

#[tokio::test]
async fn health_and_static_stay_open() {
    let auth_addr = boot_auth("open").await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    for path in ["/api/v1/health", "/static/suite.css"] {
        let resp = http().get(format!("http://{app_addr}{path}")).send().await.unwrap();
        assert_eq!(resp.status(), 200, "path: {path}");
    }
}

#[tokio::test]
async fn api_without_token_gets_401_json() {
    let auth_addr = boot_auth("api-401").await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/api/v1/things")).send().await.unwrap();
    assert_eq!(resp.status(), 401);
    assert_eq!(resp.headers().get("content-type").unwrap().to_str().unwrap(), "application/json");
}

#[tokio::test]
async fn web_without_token_redirects_to_login_with_next() {
    let auth_addr = boot_auth("web-redirect").await;
    let public = format!("http://{auth_addr}");
    let auth = AuthClient::new(format!("http://{auth_addr}"), &public).with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/")).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    let location = resp.headers().get("location").and_then(|v| v.to_str().ok()).unwrap().to_string();
    assert!(location.starts_with(&format!("{public}/login?next=")), "location: {location}");
    assert!(location.contains("http%3A%2F%2F"), "next is urlencoded: {location}");

    // Behind a TLS proxy, next uses the browser-facing scheme and host.
    let resp = http()
        .get(format!("http://{app_addr}/contacts?x=1"))
        .header("x-forwarded-proto", "https")
        .header("x-forwarded-host", "crm.example.com")
        .send()
        .await
        .unwrap();
    let location = resp.headers().get("location").unwrap().to_str().unwrap().to_string();
    assert!(
        location.ends_with(&format!("next={}", tiny_core::web::urlencode("https://crm.example.com/contacts?x=1"))),
        "location: {location}"
    );
}

#[tokio::test]
async fn stack_secret_bearer_passes() {
    let auth_addr = boot_auth("secret").await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/api/v1/things")).bearer_auth(STACK_SECRET).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    // A wrong secret does not pass.
    let resp = http().get(format!("http://{app_addr}/api/v1/things")).bearer_auth("wrong").send().await.unwrap();
    assert_eq!(resp.status(), 401);
}

/// The secret is for calls between the apps: one that came through the
/// reverse proxy, or in a cookie, is refused (ADR 68).
#[tokio::test]
async fn the_stack_secret_is_refused_from_outside() {
    let auth_addr = boot_auth("secret-outside").await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003")
        .with_stack_secret(STACK_SECRET)
        .with_previous_stack_secret("the-one-before");
    let url = format!("http://{}/api/v1/things", spawn(protected_app(auth)).await);

    let resp = http().get(&url).bearer_auth(STACK_SECRET).header("x-forwarded-for", "198.51.100.7").send().await.unwrap();
    assert_eq!(resp.status(), 401);
    let resp = http().get(&url).header("cookie", format!("tiny_session={STACK_SECRET}")).send().await.unwrap();
    assert_eq!(resp.status(), 401);
    // While the secret is being changed, the one before works too.
    assert_eq!(http().get(&url).bearer_auth("the-one-before").send().await.unwrap().status(), 200);
}

/// `TINY_AUTH_URL` missing outside dev mode (ADR 68).
#[tokio::test]
async fn a_closed_client_lets_nobody_in() {
    let app_addr = spawn(protected_app(AuthClient::closed())).await;
    let get = |path: &str| http().get(format!("http://{app_addr}{path}"));
    assert_eq!(get("/api/v1/things").send().await.unwrap().status(), 401);
    assert_eq!(get("/api/v1/things").bearer_auth("").send().await.unwrap().status(), 401);
    assert_eq!(get("/api/v1/things").bearer_auth("a".repeat(64)).send().await.unwrap().status(), 401);
    assert_eq!(get("/").send().await.unwrap().status(), 303);
    assert_eq!(get("/api/v1/health").send().await.unwrap().status(), 200);
}

#[tokio::test]
async fn valid_session_cookie_passes() {
    let auth_addr = boot_auth("cookie").await;
    let token = login(auth_addr).await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/")).header("cookie", format!("tiny_session={token}")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    // The same token as a bearer works for API calls (mobile app pattern).
    let resp = http().get(format!("http://{app_addr}/api/v1/things")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn invalid_cookie_is_rejected() {
    let auth_addr = boot_auth("bad-cookie").await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/api/v1/things")).header("cookie", "tiny_session=bogus").send().await.unwrap();
    assert_eq!(resp.status(), 401);
}

#[tokio::test]
async fn auth_down_fails_closed() {
    // Point the client at a port where nothing listens.
    let auth = AuthClient::new("http://127.0.0.1:1", "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    let resp = http().get(format!("http://{app_addr}/api/v1/things")).header("cookie", "tiny_session=whatever").send().await.unwrap();
    assert_eq!(resp.status(), 401, "auth unreachable must fail closed");

    // Web requests redirect to login rather than erroring.
    let resp = http().get(format!("http://{app_addr}/")).header("cookie", "tiny_session=whatever").send().await.unwrap();
    assert_eq!(resp.status(), 303);
}

#[tokio::test]
async fn disabled_auth_passes_everything_through() {
    let app_addr = spawn(protected_app(AuthClient::disabled())).await;
    let resp = http().get(format!("http://{app_addr}/api/v1/things")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn positive_validations_are_cached() {
    let auth_addr = boot_auth("cache").await;
    let token = login(auth_addr).await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET);
    let app_addr = spawn(protected_app(auth)).await;

    // First request validates against tiny-auth (populates the cache).
    let resp = http().get(format!("http://{app_addr}/api/v1/things")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    // Log the session out at the auth server: the token is now invalid
    // there, but the app's positive cache still accepts it briefly.
    let resp = http().post(format!("http://{auth_addr}/api/v1/logout")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let resp = http().get(format!("http://{app_addr}/api/v1/things")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200, "positive cache still valid");
}

/// ADR 59: a state-changing request that rides on the session cookie
/// must come from the app's own pages. The apps of a stack are sibling
/// hosts, so `SameSite=Lax` lets a sibling's request carry the cookie.
#[tokio::test]
async fn cookie_writes_must_come_from_the_apps_own_pages() {
    let auth_addr = boot_auth("same-origin").await;
    let token = login(auth_addr).await;
    let auth =
        AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET).with_open_prefix("/s/");
    let app_addr = spawn(protected_app(auth)).await;
    let cookie = format!("tiny_session={token}");
    let own = format!("http://{app_addr}");
    let post = |headers: &[(&str, &str)]| {
        let mut req = http().post(format!("{own}/things")).header("cookie", &cookie);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        async move { req.send().await.unwrap().status().as_u16() }
    };

    // The browser says where the request came from.
    assert_eq!(post(&[("sec-fetch-site", "same-origin")]).await, 200);
    assert_eq!(post(&[("sec-fetch-site", "same-site")]).await, 403, "a sibling app of the stack");
    assert_eq!(post(&[("sec-fetch-site", "cross-site")]).await, 403);
    assert_eq!(post(&[("sec-fetch-site", "none")]).await, 403, "not started by a page");
    // Its verdict wins over an Origin that looks right.
    assert_eq!(post(&[("sec-fetch-site", "same-site"), ("origin", &own)]).await, 403);
    // A browser without fetch metadata: Origin must be the app itself.
    assert_eq!(post(&[("origin", &own)]).await, 200);
    assert_eq!(post(&[("origin", &format!("http://{auth_addr}"))]).await, 403, "another port is another origin");
    assert_eq!(post(&[("origin", "null")]).await, 403);
    // Behind the proxy the browser-facing host and scheme count.
    let proxied = [("x-forwarded-host", "crm.example.com"), ("x-forwarded-proto", "https")];
    assert_eq!(post(&[proxied[0], proxied[1], ("origin", "https://crm.example.com")]).await, 200);
    assert_eq!(post(&[proxied[0], proxied[1], ("origin", "https://wiki.example.com")]).await, 403);
    assert_eq!(post(&[proxied[0], proxied[1], ("origin", "http://crm.example.com")]).await, 403);
    // Neither header: refused, a browser always sends one of them.
    assert_eq!(post(&[]).await, 403);

    // Every state-changing method, and the API with a cookie as well.
    let resp = http().delete(format!("{own}/things")).header("cookie", &cookie).header("sec-fetch-site", "same-site").send().await.unwrap();
    assert_eq!(resp.status(), 403);
    let resp = http().put(format!("{own}/api/v1/things/1")).header("cookie", &cookie).send().await.unwrap();
    assert_eq!(resp.status(), 403);
    assert_eq!(resp.headers()["content-type"], "application/json");
    assert!(resp.text().await.unwrap().contains("cross-origin-refused"));
    let resp = http().put(format!("{own}/api/v1/things/1")).header("cookie", &cookie).header("origin", &own).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    // Reading with the cookie is not refused, wherever it comes from.
    let resp = http().get(format!("{own}/")).header("cookie", &cookie).header("sec-fetch-site", "cross-site").send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

/// Callers that don't ride on the cookie are exempt: no page of
/// another origin can attach a bearer token, and a public page has no
/// session to abuse.
#[tokio::test]
async fn bearer_tokens_and_public_pages_need_no_origin() {
    let auth_addr = boot_auth("same-origin-exempt").await;
    let token = login(auth_addr).await;
    let auth =
        AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003").with_stack_secret(STACK_SECRET).with_open_prefix("/s/");
    let app_addr = spawn(protected_app(auth)).await;
    let own = format!("http://{app_addr}");

    // A session as bearer token (API and MCP clients), no Origin.
    let resp = http().post(format!("{own}/things")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let resp = http().put(format!("{own}/api/v1/things/1")).bearer_auth(&token).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    // The stack secret (another app of the stack, server to server).
    let resp = http().post(format!("{own}/things")).bearer_auth(STACK_SECRET).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    // A bearer token decides even when a cookie comes along.
    let resp = http().post(format!("{own}/things")).bearer_auth(&token).header("cookie", "tiny_session=stale").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    // A public page's form, posted by someone without an account, with
    // or without a session cookie in the jar.
    let resp = http().post(format!("{own}/s/abc/answer")).header("sec-fetch-site", "cross-site").send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let resp = http().post(format!("{own}/s/abc/answer")).header("cookie", format!("tiny_session={token}")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    // No credentials at all: the usual answer, not the 403.
    let resp = http().post(format!("{own}/things")).send().await.unwrap();
    assert_eq!(resp.status(), 303);
    // Auth off (dev mode): nothing is checked.
    let dev_addr = spawn(protected_app(AuthClient::disabled())).await;
    let resp = http().post(format!("http://{dev_addr}/things")).send().await.unwrap();
    assert_eq!(resp.status(), 200);
}

/// Routes another suite app's pages post to by design take those
/// apps' origins, compared exactly, and nothing else of the site.
#[tokio::test]
async fn suite_write_routes_take_the_suite_apps_origins() {
    let auth_addr = boot_auth("suite-writes").await;
    let token = login(auth_addr).await;
    let auth = AuthClient::new(format!("http://{auth_addr}"), "http://127.0.0.1:3003")
        .with_stack_secret(STACK_SECRET)
        .with_suite_writes("/attach/");
    let app_addr = spawn(protected_app(auth)).await;
    let cookie = format!("tiny_session={token}");
    let post = |path: &str, headers: &[(&str, &str)]| {
        let mut req = http().post(format!("http://{app_addr}{path}")).header("cookie", &cookie);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        async move { req.send().await.unwrap().status().as_u16() }
    };
    // The CRM's page (the registry's default origin) posts an upload.
    let crm = [("origin", "http://127.0.0.1:3000"), ("sec-fetch-site", "same-site")];
    assert_eq!(post("/attach/upload", &crm).await, 200);
    // The app's own pages still may.
    assert_eq!(post("/attach/upload", &[("sec-fetch-site", "same-origin")]).await, 200);
    // Another host of the site that is no suite app, and no origin at all.
    assert_eq!(post("/attach/upload", &[("origin", "http://127.0.0.1:9"), ("sec-fetch-site", "same-site")]).await, 403);
    assert_eq!(post("/attach/upload", &[("sec-fetch-site", "same-site")]).await, 403);
    assert_eq!(post("/attach/upload", &[]).await, 403);
    // Only those routes: the rest of the app stays same-origin.
    assert_eq!(post("/things", &crm).await, 403);
}
