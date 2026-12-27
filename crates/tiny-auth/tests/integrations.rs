//! Integrations (plan integrations.md, step 1): off until an admin
//! switches one on, listed with the org settings; the personal meeting
//! link on the settings page, and only in the person's own session.

use serde_json::{json, Value};
use tiny_auth::mailer::Mailer;
use tiny_auth::{db, AuthConfig};

const STACK: &str = "test-stack-secret-0123456789";

async fn session(pool: &sqlx::SqlitePool, email: &str, role: &str) -> String {
    let user = db::create_user(pool, email, "", role).await.unwrap();
    let token = tiny_core::web::random_token();
    db::create_session(pool, &tiny_auth::tokens::sha256_hex(&token), user.id, "+1 day").await.unwrap();
    token
}

#[tokio::test]
async fn admins_switch_integrations_and_people_enter_their_link() {
    let path = std::env::temp_dir().join(format!("tiny-auth-integrations-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let admin = session(&pool, "admin@x.test", "admin").await;
    let member = session(&pool, "member@x.test", "member").await;
    let guest = session(&pool, "guest@x.test", "guest").await;
    let config = AuthConfig {
        admin_email: None,
        public_url: "http://auth.test".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(STACK.to_string()),
        stack_secret_previous: None,
    };
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config, tiny_ui::DevToolbar::disabled()).await.unwrap();
    let base = format!("http://{addr}");
    // Form posts carry the header a browser sends from the app's own pages (ADR 59).
    let mut own_origin = reqwest::header::HeaderMap::new();
    own_origin.insert(reqwest::header::ORIGIN, base.parse().unwrap());
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(own_origin).build().unwrap();
    let get = |path: &str, token: &str| {
        let r = http.get(format!("{base}{path}")).header("cookie", format!("tiny_session={token}")).header("accept-language", "en");
        async move { r.send().await.unwrap() }
    };
    let post = |path: &str, token: &str, form: &[(&str, &str)]| {
        let r = http
            .post(format!("{base}{path}"))
            .header("cookie", format!("tiny_session={token}"))
            .header("accept-language", "en")
            .form(&form.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>());
        async move { r.send().await.unwrap() }
    };
    let put = |id: &str, token: &str, enabled: bool| {
        let r = http.put(format!("{base}/api/v1/org/integrations/{id}")).bearer_auth(token).json(&json!({"enabled": enabled}));
        async move { r.send().await.unwrap() }
    };
    let link_of = |token: &str| {
        let r = http.get(format!("{base}/api/v1/session")).bearer_auth(token);
        async move { r.send().await.unwrap().json::<Value>().await.unwrap()["user"]["meeting_url"].clone() }
    };

    // Everything is off at first, and the settings don't ask for a link.
    let org: Value = http.get(format!("{base}/api/v1/org")).send().await.unwrap().json().await.unwrap();
    assert!(org.get("integrations").is_none(), "{org}");
    assert!(!get("/settings", &member).await.text().await.unwrap().contains("name=\"meeting_url\""));
    let html = get("/admin/integrations", &admin).await.text().await.unwrap();
    assert!(html.contains("Meeting links (Zoom, Teams, Google Meet)") && html.contains("aria-label=\"Switch on Meeting links"), "{html}");
    assert!(html.contains("suite-toggle\"") && !html.contains("suite-toggle is-on"), "{html}");
    assert!(!get("/admin/integrations", &member).await.status().is_success(), "admins only");

    // Only an admin session switches one, and only known ones.
    assert_eq!(put("meeting_links", &member, true).await.status(), 403);
    assert_eq!(put("meeting_links", STACK, true).await.status(), 401);
    assert_eq!(put("carrier_pigeon", &admin, true).await.status(), 404);
    let res = post("/admin/integrations/meeting_links", &member, &[("enabled", "true")]).await;
    assert!(res.status() != 303 || !res.headers()["location"].to_str().unwrap().contains("done="));
    let res = post("/admin/integrations/meeting_links", &admin, &[("enabled", "true")]).await;
    assert_eq!(res.headers()["location"], "/admin/integrations?done=on");
    let org: Value = http.get(format!("{base}/api/v1/org")).send().await.unwrap().json().await.unwrap();
    assert_eq!(org["integrations"], json!(["meeting_links"]));
    let html = get("/admin/integrations", &admin).await.text().await.unwrap();
    assert_eq!(html.matches("suite-toggle is-on").count(), 1, "{html}");

    // Brevo is set up in the CRM: the overview links there once it is on.
    let setup = "http://127.0.0.1:3000/settings/brevo";
    assert!(!get("/admin/integrations", &admin).await.text().await.unwrap().contains(setup));
    assert_eq!(put("brevo", &admin, true).await.status(), 200);
    assert!(get("/admin/integrations", &admin).await.text().await.unwrap().contains(setup));
    put("brevo", &admin, false).await;

    // Saving the other org settings keeps it on.
    let body = json!({"display_name": "Kollektiv", "default_locale": "en", "time_zone": "UTC", "default_currency": "EUR"});
    let org: Value = http.put(format!("{base}/api/v1/org")).bearer_auth(&admin).json(&body).send().await.unwrap().json().await.unwrap();
    assert_eq!(org["integrations"], json!(["meeting_links"]));

    // Now people enter their link; guests aren't asked.
    assert!(get("/settings", &member).await.text().await.unwrap().contains("name=\"meeting_url\""));
    assert!(!get("/settings", &guest).await.text().await.unwrap().contains("name=\"meeting_url\""));
    let prefs = |url: &'static str| [("locale", "en"), ("time_zone", ""), ("meeting_url", url)];
    let html = post("/settings", &member, &prefs("javascript:alert(1)")).await.text().await.unwrap();
    assert!(html.contains("That is not a complete link") && html.contains("value=\"javascript:alert(1)\""), "{html}");
    assert_eq!(link_of(&member).await, Value::Null, "nothing saved");
    assert_eq!(post("/settings", &member, &prefs(" https://zoom.us/j/1?pwd=x ")).await.status(), 303);
    assert_eq!(link_of(&member).await, "https://zoom.us/j/1?pwd=x");
    assert_eq!(link_of(&admin).await, Value::Null, "theirs alone");
    let users = http.get(format!("{base}/api/v1/users")).bearer_auth(STACK).send().await.unwrap().text().await.unwrap();
    assert!(!users.contains("zoom.us"), "not in the directory: {users}");

    // Switched off: the field goes, saving the rest keeps the link.
    assert_eq!(put("meeting_links", &admin, false).await.status(), 200);
    assert_eq!(post("/settings", &member, &[("locale", "en"), ("time_zone", "")]).await.status(), 303);
    assert_eq!(link_of(&member).await, "https://zoom.us/j/1?pwd=x");
    put("meeting_links", &admin, true).await;
    post("/settings", &member, &prefs("")).await;
    assert_eq!(link_of(&member).await, Value::Null, "emptied");

    let _ = std::fs::remove_file(&path);
}
