//! Switching apps on and off (ADR 97): admins only, apps that need each
//! other change together, and what groups may do in an app that is off
//! rests without being forgotten.

use serde_json::{json, Value};
use tiny_auth::mailer::Mailer;
use tiny_auth::{db, AuthConfig};

const STACK: &str = "test-stack-secret-0123456789";

async fn session(pool: &sqlx::SqlitePool, email: &str, role: &str) -> (i64, String) {
    let user = db::create_user(pool, email, "", role).await.unwrap();
    let token = tiny_core::web::random_token();
    db::create_session(pool, &tiny_auth::tokens::sha256_hex(&token), user.id, "+1 day").await.unwrap();
    (user.id, token)
}

#[tokio::test]
async fn admins_switch_apps_off_and_on() {
    let path = std::env::temp_dir().join(format!("tiny-auth-features-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let (_, admin) = session(&pool, "admin@x.test", "admin").await;
    let (member_id, member) = session(&pool, "member@x.test", "member").await;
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
    let mut own_origin = reqwest::header::HeaderMap::new();
    own_origin.insert(reqwest::header::ORIGIN, base.parse().unwrap());
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(own_origin).build().unwrap();
    let get = |path: &str, token: &str| {
        let r = http.get(format!("{base}{path}")).header("cookie", format!("tiny_session={token}")).header("accept-language", "en");
        async move { r.send().await.unwrap() }
    };
    let html = |path: &'static str, token: &str| {
        let r = get(path, token);
        async move { r.await.text().await.unwrap() }
    };
    let post = |path: &str, token: &str, form: &[(&str, &str)]| {
        let r = http
            .post(format!("{base}{path}"))
            .header("cookie", format!("tiny_session={token}"))
            .form(&form.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>());
        async move { r.send().await.unwrap() }
    };
    let put = |id: &str, token: &str, body: Value| {
        let r = http.put(format!("{base}/api/v1/org/features/{id}")).bearer_auth(token).json(&body);
        async move { r.send().await.unwrap() }
    };
    let off = || {
        let r = http.get(format!("{base}/api/v1/org"));
        async move { r.send().await.unwrap().json::<Value>().await.unwrap().get("switched_off").cloned().unwrap_or(json!([])) }
    };
    let capabilities = || {
        let r = http.get(format!("{base}/api/v1/session")).bearer_auth(&member);
        async move { r.send().await.unwrap().json::<Value>().await.unwrap()["user"]["capabilities"].to_string() }
    };

    // Everything is on at first, and an older app reads the same as ever.
    let org: Value = http.get(format!("{base}/api/v1/org")).send().await.unwrap().json().await.unwrap();
    assert!(org.get("switched_off").is_none(), "{org}");
    assert!(html("/admin/apps", &admin).await.contains("Collect receipts"));
    assert!(!get("/admin/apps", &member).await.status().is_success(), "admins only");

    // Only an admin session, only what is an app, and not the sign-in.
    assert_eq!(put("wiki", &member, json!({"enabled": false})).await.status(), 403);
    assert_eq!(put("wiki", STACK, json!({"enabled": false})).await.status(), 401);
    assert_eq!(put("pigeons", &admin, json!({"enabled": false})).await.status(), 404);
    assert_eq!(put("auth", &admin, json!({"enabled": false})).await.status(), 404);
    post("/admin/apps/wiki", &member, &[("enabled", "false")]).await;
    assert_eq!(off().await, json!([]));

    // What needs the app is named first, and switched off along on request.
    let r = put("crm", &admin, json!({"enabled": false})).await;
    assert_eq!(r.status(), 409);
    let refusal: Value = r.json().await.unwrap();
    assert_eq!(refusal["code"], "app-needed-by-others");
    assert!(refusal.to_string().contains("Orders"), "{refusal}");
    assert_eq!(off().await, json!([]), "nothing changed");
    let page = html("/admin/apps/crm", &admin).await;
    assert!(page.contains("name=\"along\" value=\"orders\"") && page.contains("Switch off together"), "{page}");
    // The page may be out of date by the time it is sent.
    let r = post("/admin/apps/crm", &admin, &[("enabled", "false"), ("along", "")]).await;
    assert_eq!(r.headers()["location"], "/admin/apps/crm");
    let r = post("/admin/apps/crm", &admin, &[("enabled", "false"), ("along", "orders")]).await;
    assert_eq!(r.headers()["location"], "/admin/apps?done=off");
    assert_eq!(off().await, json!(["crm", "orders"]));
    let by: String = sqlx::query_scalar("SELECT off_by FROM switched_off WHERE id = 'orders'").fetch_one(&pool).await.unwrap();
    assert_eq!(by, "admin@x.test");

    // An integration that is set up in the CRM goes with it.
    assert!(!html("/admin/integrations", &admin).await.contains("/admin/integrations/brevo"));

    // Saving other org settings changes nothing about it.
    let body = json!({"display_name": "Kollektiv", "default_locale": "en", "time_zone": "UTC", "default_currency": "EUR"});
    http.put(format!("{base}/api/v1/org")).bearer_auth(&admin).json(&body).send().await.unwrap();
    assert_eq!(off().await, json!(["crm", "orders"]));

    // Back on: orders needs the CRM.
    assert_eq!(put("orders", &admin, json!({"enabled": true})).await.status(), 409);
    assert_eq!(put("orders", &admin, json!({"enabled": true, "with_related": true})).await.status(), 200);
    assert_eq!(off().await, json!([]));
    assert!(html("/admin/integrations", &admin).await.contains("/admin/integrations/brevo"));

    // What a group may do rests while the app is off.
    let group = sqlx::query("INSERT INTO groups (name) VALUES ('Office')").execute(&pool).await.unwrap().last_insert_rowid();
    sqlx::query("INSERT INTO group_members (group_id, user_id) VALUES (?1, ?2)").bind(group).bind(member_id).execute(&pool).await.unwrap();
    for capability in ["orders.invoices.issue", "time.entries.approve"] {
        sqlx::query("INSERT INTO group_capabilities (group_id, capability) VALUES (?1, ?2)")
            .bind(group)
            .bind(capability)
            .execute(&pool)
            .await
            .unwrap();
    }
    assert!(capabilities().await.contains("orders.invoices.issue"));
    assert_eq!(put("orders", &admin, json!({"enabled": false})).await.status(), 200);
    let now = capabilities().await;
    assert!(!now.contains("orders.invoices.issue") && now.contains("time.entries.approve"), "{now}");
    let page = get(&format!("/admin/groups/{group}"), &admin).await.text().await.unwrap();
    let kept = page.split("cap_orders.invoices.issue\" value=\"1\"").nth(1).unwrap();
    assert!(kept.starts_with(" checked"), "saving the group keeps what rests");
    put("orders", &admin, json!({"enabled": true})).await;
    assert!(capabilities().await.contains("orders.invoices.issue"));

    // An area has a switch of its own, below its app on the page.
    let page = html("/admin/apps", &admin).await;
    let at = |what: &str| page.find(what).unwrap_or_else(|| panic!("{what}: {page}"));
    assert!(at("/admin/apps/crm\"") < at("/admin/apps/crm.deals\"") && at("/admin/apps/crm.tickets\"") < at("/admin/apps/projects\""));
    assert!(page.contains("suite-toggle is-on\" href=\"/admin/apps/crm.tickets\" aria-label=\"Switch off Tickets\""), "{page}");
    let page = html("/admin/apps/crm.tickets", &admin).await;
    assert!(page.contains("Switch off Tickets?") && page.contains("no mail is fetched") && page.contains("value=\"\""), "{page}");
    let r = post("/admin/apps/crm.tickets", &admin, &[("enabled", "false"), ("along", "")]).await;
    assert_eq!(r.headers()["location"], "/admin/apps?done=area-off");
    assert_eq!(put("crm.deals", &member, json!({"enabled": false})).await.status(), 403);
    assert_eq!(put("crm.pigeons", &admin, json!({"enabled": false})).await.status(), 404);
    assert_eq!(put("crm.deals", &admin, json!({"enabled": false})).await.status(), 200);
    assert_eq!(off().await, json!(["crm.deals", "crm.tickets"]));
    assert!(html("/admin/integrations", &admin).await.contains("/admin/integrations/brevo"), "the app itself is on");
    // While the app is off its areas aren't listed, and they keep their switch.
    put("crm", &admin, json!({"enabled": false, "with_related": true})).await;
    assert!(!html("/admin/apps", &admin).await.contains("/admin/apps/crm.deals"));
    put("orders", &admin, json!({"enabled": true, "with_related": true})).await;
    assert_eq!(off().await, json!(["crm.deals", "crm.tickets"]));
    for area in ["crm.deals", "crm.tickets"] {
        put(area, &admin, json!({"enabled": true})).await;
    }

    // An id this release doesn't know is left out.
    sqlx::query("INSERT INTO switched_off (id, off_by) VALUES ('gone', 'x')").execute(&pool).await.unwrap();
    assert_eq!(off().await, json!([]));

    let _ = std::fs::remove_file(&path);
}
