//! Device passwords (ADR 83), over real HTTP and through the client
//! other apps use.

use tiny_auth::devices;
use tiny_auth::mailer::Mailer;
use tiny_auth::{service, AppState, AuthConfig};
use tiny_auth_api::{ROLE_GUEST, ROLE_MEMBER};
use tiny_auth_client::{AuthClient, DeviceRefusal};

struct World {
    base: String,
    state: AppState,
}

const SECRET: &str = "test-stack-secret";

async fn boot(tag: &str) -> World {
    let path = std::env::temp_dir().join(format!("tiny-auth-devices-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let config = AuthConfig {
        admin_email: None,
        public_url: "https://auth.example.test".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(SECRET.to_string()),
        stack_secret_previous: None,
    };
    let toolbar = tiny_ui::DevToolbar::disabled();
    let state = AppState { pool: pool.clone(), mailer: Mailer::dev(), config: config.clone(), dev_toolbar: toolbar.clone() };
    let (addr, _server) = tiny_auth::spawn_ephemeral(pool, Mailer::dev(), config, toolbar).await.unwrap();
    World { base: format!("http://{addr}"), state }
}

impl World {
    /// As another app sees tiny-auth. A new client has an empty cache.
    fn app(&self) -> AuthClient {
        AuthClient::new(&self.base, &self.base).with_stack_secret(SECRET)
    }

    /// A signed-in person's browser.
    async fn person(&self, email: &str, role: &str) -> (i64, reqwest::Client) {
        let user = tiny_auth::db::create_user(&self.state.pool, email, "", role).await.unwrap();
        let mail = service::request_link(&self.state, email, None, "login", "", tiny_core::i18n::Locale::En).await.unwrap().unwrap();
        let token = mail.body.split("token=").nth(1).unwrap().split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap();
        let input = tiny_auth_api::RedeemInput { token: Some(token.to_string()), email: None, code: None };
        let session = service::redeem(&self.state, &input).await.unwrap().token;
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("origin", self.base.parse().unwrap());
        headers.insert("cookie", format!("tiny_session={session}").parse().unwrap());
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(headers).build().unwrap();
        (user.id, http)
    }

    async fn answer(&self, http: &reqwest::Client, request: &str, name: &str, answer: &str) -> reqwest::Response {
        let form = [("request", request), ("name", name), ("answer", answer)];
        http.post(format!("{}/devices/approve", self.base)).form(&form).send().await.unwrap()
    }

    /// A connected device: its password.
    async fn connect(&self, http: &reqwest::Client, name: &str) -> String {
        let request = self.app().request_device("files", "DriveCraft", "192.0.2.1").await.unwrap();
        assert_eq!(self.answer(http, &request.page_token, name, "allow").await.status(), 303);
        self.app().redeem_device(&request.poll_token).await.unwrap().password
    }

    async fn check(&self, password: &str) -> Result<tiny_auth_api::DeviceCheck, DeviceRefusal> {
        self.app().check_device("files", password, "192.0.2.1").await
    }
}

#[tokio::test]
async fn a_person_lets_a_program_in_and_removes_it() {
    let w = boot("flow").await;
    let (vera, http) = w.person("vera@example.test", ROLE_MEMBER).await;
    let app = w.app();
    let request = app.request_device("files", "DriveCraft", "192.0.2.1").await.unwrap();
    let token = request.page_token.as_str();

    // Opening the page approves nothing, and says what is asked for.
    let page = http.get(format!("{}/devices/approve?request={token}", w.base)).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Let DriveCraft connect?") || page.contains("DriveCraft"), "{page}");
    assert!(page.contains("vera@example.test") && page.contains("sent you a link"));
    assert_eq!(app.redeem_device(&request.poll_token).await.unwrap_err(), DeviceRefusal::Unknown);

    assert_eq!(w.answer(&http, token, "DriveCraft, laptop", "allow").await.status(), 303);
    // The page token is not the poll token, and works once.
    assert!(app.redeem_device(token).await.is_err());
    assert!(w.answer(&http, token, "again", "allow").await.text().await.unwrap().contains("expired or has already been answered"));
    let grant = app.redeem_device(&request.poll_token).await.unwrap();
    assert_eq!(grant.email, "vera@example.test");
    assert!(app.redeem_device(&request.poll_token).await.is_err(), "given out once");

    let device = w.check(&grant.password).await.unwrap();
    assert_eq!((device.user.id, device.device_name.as_str()), (vera, "DriveCraft, laptop"));
    assert_eq!(app.check_device("calendar", &grant.password, "192.0.2.1").await.unwrap_err(), DeviceRefusal::Unknown, "one purpose only");
    // It is no session, and nothing readable is stored.
    let session = reqwest::Client::new().get(format!("{}/api/v1/session", w.base)).bearer_auth(&grant.password).send().await.unwrap();
    assert_eq!(session.status(), 401);
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM device_passwords").fetch_one(&w.state.pool).await.unwrap();
    assert_ne!(stored, grant.password);

    let settings = http.get(format!("{}/settings", w.base)).send().await.unwrap().text().await.unwrap();
    assert!(settings.contains("DriveCraft, laptop") && settings.contains(&format!("/devices/{}/remove", device.device_id)));
    let removed = http.post(format!("{}/devices/{}/remove", w.base, device.device_id)).send().await.unwrap();
    assert_eq!(removed.headers()["location"], "/settings?device_removed=1#devices");
    assert_eq!(w.check(&grant.password).await.unwrap_err(), DeviceRefusal::Unknown);
}

#[tokio::test]
async fn nobody_else_answers_or_removes() {
    let w = boot("others").await;
    let (_, vera) = w.person("vera@example.test", ROLE_MEMBER).await;
    let (_, omar) = w.person("omar@example.test", ROLE_MEMBER).await;
    let (_, guest) = w.person("guest@example.test", ROLE_GUEST).await;
    let password = w.connect(&vera, "Laptop").await;
    let id = w.check(&password).await.unwrap().device_id;

    omar.post(format!("{}/devices/{id}/remove", w.base)).send().await.unwrap();
    assert!(w.check(&password).await.is_ok());

    let request = w.app().request_device("files", "DriveCraft", "192.0.2.1").await.unwrap();
    let token = request.page_token.as_str();
    // Not signed in: to the sign-in page, and back afterwards.
    let bare = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let away = bare.get(format!("{}/devices/approve?request={token}", w.base)).send().await.unwrap();
    let next = away.headers()["location"].to_str().unwrap().strip_prefix("/login?next=").unwrap().to_string();
    assert_eq!(next, tiny_core::web::urlencode(&format!("/devices/approve?request={token}")));
    assert_eq!(
        service::sanitize_next(&w.state, Some(&format!("/devices/approve?request={token}"))).unwrap(),
        format!("/devices/approve?request={token}")
    );
    // From another site: refused, whoever is signed in.
    let foreign = vera
        .post(format!("{}/devices/approve", w.base))
        .header("origin", "https://evil.example.test")
        .form(&[("request", token), ("name", "x"), ("answer", "allow")])
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 403);
    // A guest can't, and a declined request is gone.
    w.answer(&guest, token, "x", "allow").await;
    assert!(w.app().redeem_device(&request.poll_token).await.is_err());
    w.answer(&vera, token, "", "deny").await;
    assert!(w.answer(&vera, token, "x", "allow").await.text().await.unwrap().contains("expired or has already been answered"));
    // The calls for apps want the stack secret.
    for path in ["device-requests", "device-requests/poll", "device-check"] {
        let body = serde_json::json!({ "purpose": "files", "name": "x", "client": "x", "poll_token": "x", "password": "x" });
        let resp = vera.post(format!("{}/api/v1/{path}", w.base)).json(&body).send().await.unwrap();
        assert_eq!(resp.status(), 401, "{path}");
    }
}

#[tokio::test]
async fn devices_end_with_the_account_and_with_signing_out_everywhere() {
    let w = boot("ends").await;
    let (vera, vera_http) = w.person("vera@example.test", ROLE_MEMBER).await;
    let (omar, omar_http) = w.person("omar@example.test", ROLE_MEMBER).await;
    let (veras, omars) = (w.connect(&vera_http, "Laptop").await, w.connect(&omar_http, "Laptop").await);
    // Approved, not fetched yet.
    let request = w.app().request_device("files", "DriveCraft", "192.0.2.1").await.unwrap();
    w.answer(&vera_http, &request.page_token, "Second", "allow").await;

    service::revoke_sessions(&w.state, vera).await.unwrap();
    assert_eq!(w.check(&veras).await.unwrap_err(), DeviceRefusal::Unknown);
    assert!(w.app().redeem_device(&request.poll_token).await.is_err());
    assert!(w.check(&omars).await.is_ok());
    service::remove_user(&w.state, omar).await.unwrap();
    assert_eq!(w.check(&omars).await.unwrap_err(), DeviceRefusal::Unknown);
}

#[tokio::test]
async fn requests_expire_and_attempts_are_limited() {
    let w = boot("limits").await;
    let (_, http) = w.person("vera@example.test", ROLE_MEMBER).await;
    let password = w.connect(&http, "Laptop").await;
    let request = w.app().request_device("files", "DriveCraft", "192.0.2.1").await.unwrap();
    w.answer(&http, &request.page_token, "Late", "allow").await;
    sqlx::query("UPDATE device_requests SET expires_at = '2020-01-01T00:00:00.000Z'").execute(&w.state.pool).await.unwrap();
    assert!(w.app().redeem_device(&request.poll_token).await.is_err());

    let app = w.app();
    let mut last = Ok(());
    for _ in 0..=devices::MAX_REQUESTS_PER_CLIENT {
        last = app.request_device("files", "x", "198.51.100.9").await.map(|_| ());
    }
    assert_eq!(last, Err(DeviceRefusal::Throttled));
    assert!(app.request_device("files", "x", "198.51.100.10").await.is_ok(), "others are not affected");

    // The same wrong password again and again counts once: a removed
    // device that keeps asking is no guesser.
    let removed = "a".repeat(64);
    for _ in 0..devices::MAX_WRONG_PER_CLIENT + 5 {
        assert_eq!(app.check_device("files", &removed, "192.0.2.1").await.unwrap_err(), DeviceRefusal::Unknown);
    }
    for n in 0..devices::MAX_WRONG_PER_CLIENT {
        let _ = app.check_device("files", &format!("{n:064x}"), "192.0.2.1").await;
    }
    assert_eq!(app.check_device("files", &"b".repeat(64), "192.0.2.1").await.unwrap_err(), DeviceRefusal::Throttled);
    assert!(w.check(&password).await.is_ok(), "the right one still works from there");

    // tiny-auth away or misconfigured is not a wrong password.
    let gone = AuthClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").with_stack_secret(SECRET);
    assert_eq!(gone.check_device("files", &password, "x").await.unwrap_err(), DeviceRefusal::Unavailable);
    let mixed_up = AuthClient::new(&w.base, &w.base).with_stack_secret("another-secret");
    assert_eq!(mixed_up.check_device("files", &password, "x").await.unwrap_err(), DeviceRefusal::Unavailable);
}
