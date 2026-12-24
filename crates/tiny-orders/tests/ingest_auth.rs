//! Verifies the push ingest endpoint bypasses the stack session auth
//! (ADR 17/18): external systems are not stack users, so the ingest
//! route is mounted after the auth middleware and authenticates with
//! the source's ingest token instead. Everything else stays protected.
//!
//! This is its own test binary because it sets TINY_AUTH_URL process-
//! wide (app() reads it at construction) — one test, no races.

use tiny_auth::mailer::Mailer;
use tiny_auth::{service, AppState as AuthState, AuthConfig};
use tiny_auth_api::RedeemInput;
use tiny_orders::crm::CrmLink;
use tiny_orders_client::api::*;
use tiny_orders_client::TinyOrdersClient;

#[tokio::test]
async fn ingest_bypasses_session_auth_but_enforces_its_own_token() {
    // --- Boot a real tiny-auth and create a session ---
    let auth_db = std::env::temp_dir().join(format!("tiny-orders-ingest-auth-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&auth_db);
    let auth_pool = tiny_core::db::init_pool(&format!("sqlite:{}", auth_db.display()), tiny_auth::migrator()).await.expect("auth pool");
    let auth_config = AuthConfig {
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
    let auth_state = AuthState {
        pool: auth_pool.clone(),
        mailer: Mailer::dev(),
        config: auth_config.clone(),
        dev_toolbar: tiny_ui::DevToolbar::disabled(),
    };
    service::bootstrap_admin(&auth_state).await.expect("bootstrap");
    let mail = service::request_link(&auth_state, "admin@example.com", None, "login", "", tiny_core::i18n::Locale::En)
        .await
        .expect("request link")
        .expect("mail");
    let token = mail.body.split("token=").nth(1).and_then(|rest| rest.split('&').next()).expect("token in mail").to_string();
    let redeemed = service::redeem(&auth_state, &RedeemInput { token: Some(token), email: None, code: None }).await.expect("redeem");
    let (auth_addr, _auth_server) =
        tiny_auth::spawn_ephemeral(auth_pool, Mailer::dev(), auth_config, tiny_ui::DevToolbar::disabled()).await.expect("auth server");

    // --- Boot tiny-orders with a push source ---
    let orders_db = std::env::temp_dir().join(format!("tiny-orders-ingest-auth-orders-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&orders_db);
    let orders_pool =
        tiny_core::db::init_pool(&format!("sqlite:{}", orders_db.display()), tiny_orders::migrator()).await.expect("orders pool");
    let (source, ingest_token) = tiny_orders::db::create_source(&orders_pool, "Shop", "", "", "push", true).await.expect("create source");
    let auth_url = format!("http://{auth_addr}");
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret("ingest-test-secret");
    let (orders_addr, _orders_server) =
        tiny_orders::spawn_ephemeral_with_auth(orders_pool, CrmLink::new("http://127.0.0.1:1"), auth).await.expect("orders server");

    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let order = ExternalOrder {
        external_id: "ext-1".to_string(),
        customer_email: "a@example.com".to_string(),
        status: "completed".to_string(),
        total_cents: 1000,
        currency: "USD".to_string(),
        ordered_at: "2026-01-15T10:30:00Z".to_string(),
        lines: vec![],
    };
    let ingest_url = format!("http://{orders_addr}/api/v1/sources/{}/ingest", source.id);

    // 1. The normal API is protected: no session -> 401.
    let resp = http.get(format!("http://{orders_addr}/api/v1/orders")).send().await.unwrap();
    assert_eq!(resp.status(), 401, "orders API requires a session");

    // 2. The ingest endpoint is reachable WITHOUT a session, with the
    //    source's ingest token.
    let resp = http.post(&ingest_url).bearer_auth(&ingest_token).json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 200, "ingest must bypass session auth: {:?}", resp.text().await);

    // 3. ...but still enforces its own token.
    let resp = http.post(&ingest_url).bearer_auth("wrong-token").json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 401, "ingest token is enforced");

    // 3b. A source that doesn't exist answers like a wrong token, so the
    //     endpoint doesn't tell which ids are in use. What the database
    //     holds (the hash) is no token either.
    let wrong = http.post(&ingest_url).bearer_auth("wrong-token").json(&order).send().await.unwrap();
    let unknown_url = format!("http://{orders_addr}/api/v1/sources/{}/ingest", source.id + 1000);
    let unknown = http.post(&unknown_url).bearer_auth(&ingest_token).json(&order).send().await.unwrap();
    assert_eq!((unknown.status(), wrong.status()), (reqwest::StatusCode::UNAUTHORIZED, reqwest::StatusCode::UNAUTHORIZED));
    assert_eq!(unknown.text().await.unwrap(), wrong.text().await.unwrap(), "the same answer for both");
    let resp = http.post(&unknown_url).json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 401, "no token, unknown source");
    assert_ne!(source.ingest_token, ingest_token);
    let resp = http.post(&ingest_url).bearer_auth(&source.ingest_token).json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 401, "the stored hash is not a credential");

    // 4. With a valid session, the normal API works (sanity).
    let resp = http.get(format!("http://{orders_addr}/api/v1/orders")).bearer_auth(&redeemed.token).send().await.unwrap();
    assert_eq!(resp.status(), 200, "session bearer works");

    // 5. The pushed order is visible via the session-authed API.
    let client = TinyOrdersClient::new(format!("http://{orders_addr}"));
    let authed = reqwest::Client::new();
    let resp = authed.get(format!("http://{orders_addr}/api/v1/orders")).bearer_auth(&redeemed.token).send().await.unwrap();
    let orders: Vec<OrderWithCustomer> = resp.json().await.unwrap();
    let _ = client;
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].external_id, "ext-1");

    // 6. Roles reach the app (ADR 24): managing sources is admin-only.
    let invite = service::request_link(&auth_state, "member@example.com", None, "invite", "", tiny_core::i18n::Locale::En)
        .await
        .expect("invite")
        .expect("mail");
    let invite_token = invite.body.split("token=").nth(1).and_then(|rest| rest.split('&').next()).unwrap().to_string();
    let member =
        service::redeem(&auth_state, &RedeemInput { token: Some(invite_token), email: None, code: None }).await.expect("member redeem");
    let new_source = serde_json::json!({ "name": "Shop2", "mode": "push", "base_url": "" });
    let create = |token: String| {
        let http = http.clone();
        let url = format!("http://{orders_addr}/api/v1/sources");
        let body = new_source.clone();
        async move { http.post(url).bearer_auth(token).json(&body).send().await.unwrap().status() }
    };
    assert_eq!(create(member.token.clone()).await, 403, "members can't manage sources");
    assert_eq!(create("ingest-test-secret".to_string()).await, 403, "the stack secret isn't an admin");
    assert_eq!(create(redeemed.token.clone()).await, 201, "admins can");
    // Members can still read orders, and the sources page is admin-only.
    let resp = http.get(format!("http://{orders_addr}/sources")).bearer_auth(&member.token).send().await.unwrap();
    assert_eq!(resp.status(), 403);
}
