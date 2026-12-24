//! Permissions step 1 (plan permissions.md): the migration keeps every
//! user and session, groups and capability grants over REST and the web
//! UI, the session answer carries them, the group directory, the guest
//! role, and the gate in tiny-auth-client that turns guests away from
//! apps not open to them.

use axum::routing::get;
use axum::{Extension, Json, Router};
use serde_json::{json, Value};
use tiny_auth::mailer::Mailer;
use tiny_auth::{db, AppState, AuthConfig};
use tiny_auth_client::{AuthClient, Caller};

const STACK: &str = "test-stack-secret-0123456789";

fn temp_db(tag: &str) -> String {
    let path = std::env::temp_dir().join(format!("tiny-auth-groups-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    format!("sqlite:{}", path.display())
}

fn config() -> AuthConfig {
    AuthConfig {
        admin_email: None,
        public_url: "http://auth.test".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(STACK.to_string()),
        stack_secret_previous: None,
    }
}

/// The header a browser sends with a form posted from one of the
/// server's own pages; state-changing requests need it (ADR 59).
fn own_origin(addr: std::net::SocketAddr) -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::ORIGIN, format!("http://{addr}").parse().unwrap());
    headers
}

/// A user with a session; returns (user id, session token).
async fn user_with_session(pool: &sqlx::SqlitePool, email: &str, role: &str) -> (i64, String) {
    let user = db::create_user(pool, email, "", role).await.unwrap();
    let token = tiny_core::web::random_token();
    db::create_session(pool, &tiny_auth::tokens::sha256_hex(&token), user.id, "+1 day").await.unwrap();
    (user.id, token)
}

#[tokio::test]
async fn migration_keeps_users_and_sessions() {
    let url = temp_db("migrate");
    // The schema as it was before groups: migrations 1–3.
    let full = tiny_auth::migrator();
    let mut old = tiny_auth::migrator();
    old.migrations = std::borrow::Cow::Owned(full.migrations.iter().filter(|m| m.version < 4).cloned().collect());
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .connect_with(url.parse::<sqlx::sqlite::SqliteConnectOptions>().unwrap().create_if_missing(true).foreign_keys(true))
        .await
        .unwrap();
    old.run(&pool).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO users (id, email, name, role, locale) VALUES (7, 'a@x.test', 'A', 'admin', 'de'), (9, 'm@x.test', 'M', 'member', NULL);
         INSERT INTO sessions (token_hash, user_id, expires_at) VALUES ('h1', 7, '2999-01-01T00:00:00.000Z'), ('h2', 9, '2999-01-01T00:00:00.000Z');",
    )
    .execute(&pool)
    .await
    .unwrap();
    // The new release opens the database itself and migrates at start.
    pool.close().await;
    let pool = tiny_core::db::init_pool(&url, full).await.unwrap();

    let users = db::list_users(&pool).await.unwrap();
    assert_eq!(users.iter().map(|u| (u.id, u.role.as_str())).collect::<Vec<_>>(), [(7, "admin"), (9, "member")]);
    assert_eq!(users[0].locale.as_deref(), Some("de"));
    let sessions: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions").fetch_one(&pool).await.unwrap();
    assert_eq!(sessions, 2, "the rebuild must not cascade into sessions");
    // Guests are allowed now, the foreign key still works, and new ids
    // continue after the old ones.
    let g = db::create_user(&pool, "g@x.test", "", "guest").await.unwrap();
    assert!(g.id > 9);
    db::delete_user(&pool, 9).await.unwrap();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions WHERE user_id = 9").fetch_one(&pool).await.unwrap();
    assert_eq!(left, 0);
    let fk: bool = sqlx::query_scalar("PRAGMA foreign_keys").fetch_one(&pool).await.unwrap();
    assert!(fk, "foreign keys are on again");
}

/// Who could write invoices can write quotes after the update (plan
/// quotes.md, Q11); nobody else gets it.
#[tokio::test]
async fn groups_that_write_invoices_get_the_quotes_capability() {
    let url = temp_db("quotes");
    let full = tiny_auth::migrator();
    let mut old = tiny_auth::migrator();
    old.migrations = std::borrow::Cow::Owned(full.migrations.iter().filter(|m| m.version < 9).cloned().collect());
    let pool = tiny_core::db::init_pool(&url, old).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO groups (id, name) VALUES (1, 'Billing'), (2, 'Bookkeeping');
         INSERT INTO group_capabilities VALUES (1, 'orders.invoices.issue'), (2, 'orders.payments.record');",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;
    let pool = tiny_core::db::init_pool(&url, full).await.unwrap();
    assert_eq!(db::group_capabilities(&pool, 1).await.unwrap(), ["orders.invoices.issue", "orders.quotes.manage"]);
    assert_eq!(db::group_capabilities(&pool, 2).await.unwrap(), ["orders.payments.record"]);
}

#[tokio::test]
async fn groups_capabilities_and_guests() {
    let pool = tiny_core::db::init_pool(&temp_db("flow"), tiny_auth::migrator()).await.unwrap();
    let (_, admin) = user_with_session(&pool, "admin@x.test", "admin").await;
    let (member_id, member) = user_with_session(&pool, "member@x.test", "member").await;
    let (guest_id, guest) = user_with_session(&pool, "guest@x.test", "member").await;
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config(), tiny_ui::DevToolbar::disabled()).await.unwrap();
    let base = format!("http://{addr}/api/v1");
    let http = reqwest::Client::builder().default_headers(own_origin(addr)).build().unwrap();

    // Creating groups: admins only, names unique regardless of case.
    let r = http.post(format!("{base}/admin/groups")).bearer_auth(&member).json(&json!({"name": "Accounting"})).send().await.unwrap();
    assert_eq!(r.status(), 403);
    let r = http.post(format!("{base}/admin/groups")).bearer_auth(&admin).json(&json!({"name": " Accounting "})).send().await.unwrap();
    assert_eq!(r.status(), 201);
    let accounting: Value = r.json().await.unwrap();
    let gid = accounting["id"].as_i64().unwrap();
    assert_eq!(accounting["name"], "Accounting");
    let r = http.post(format!("{base}/admin/groups")).bearer_auth(&admin).json(&json!({"name": "accounting"})).send().await.unwrap();
    assert_eq!(r.status(), 400);
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "group-name-taken");
    let r = http.post(format!("{base}/admin/groups")).bearer_auth(&admin).json(&json!({"name": "Sales"})).send().await.unwrap();
    assert_eq!(r.status(), 201);

    // Members and capabilities; unknown ones are refused.
    let r = http
        .put(format!("{base}/admin/groups/{gid}/members"))
        .bearer_auth(&admin)
        .json(&json!({"user_ids": [member_id, guest_id]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let r =
        http.put(format!("{base}/admin/groups/{gid}/members")).bearer_auth(&admin).json(&json!({"user_ids": [4242]})).send().await.unwrap();
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "group-member-unknown");
    let r = http
        .put(format!("{base}/admin/groups/{gid}/capabilities"))
        .bearer_auth(&admin)
        .json(&json!({"capabilities": ["files.delete", "files.rule_the_world"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.json::<Value>().await.unwrap()["code"], "capability-unknown");
    let r = http
        .put(format!("{base}/admin/groups/{gid}/capabilities"))
        .bearer_auth(&admin)
        .json(&json!({"capabilities": ["files.delete"]}))
        .send()
        .await
        .unwrap();
    let detail: Value = r.json().await.unwrap();
    assert_eq!(detail["members"].as_array().unwrap().len(), 2);
    assert_eq!(detail["capabilities"], json!(["files.delete"]));

    // The session answer carries groups and capabilities.
    let s: Value = http.get(format!("{base}/session")).bearer_auth(&member).send().await.unwrap().json().await.unwrap();
    assert_eq!(s["user"]["groups"], json!([gid]));
    assert_eq!(s["user"]["capabilities"], json!(["files.delete"]));

    // Roles: guest is a role now, anything else is not.
    let r = http.put(format!("{base}/admin/users/{guest_id}")).bearer_auth(&admin).json(&json!({"role": "guest"})).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r = http.put(format!("{base}/admin/users/{guest_id}")).bearer_auth(&admin).json(&json!({"role": "owner"})).send().await.unwrap();
    assert_eq!(r.status(), 400);

    // The group directory: everything for members and the stack, only
    // their own groups for guests, nothing without a token.
    let names = |v: Value| v.as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let all = http.get(format!("{base}/groups")).bearer_auth(&member).send().await.unwrap().json::<Value>().await.unwrap();
    assert_eq!(names(all), ["Accounting", "Sales"]);
    let stack = http.get(format!("{base}/groups")).bearer_auth(STACK).send().await.unwrap().json::<Value>().await.unwrap();
    assert_eq!(names(stack), ["Accounting", "Sales"]);
    let own = http.get(format!("{base}/groups")).bearer_auth(&guest).send().await.unwrap().json::<Value>().await.unwrap();
    assert_eq!(names(own), ["Accounting"]);
    assert_eq!(http.get(format!("{base}/groups")).send().await.unwrap().status(), 401);

    // An app behind tiny-auth-client: what each caller is and may do.
    let auth = AuthClient::new(format!("http://{addr}"), "http://auth.test").with_stack_secret(STACK);
    async fn who(Extension(c): Extension<Caller>) -> Json<Value> {
        Json(
            json!({"files.delete": c.can("files.delete"), "wiki": c.can("wiki.pages.delete"), "guest": c.is_guest(), "viewer": format!("{:?}", c.viewer())}),
        )
    }
    let app_for = |auth: AuthClient| {
        Router::new()
            .route("/api/v1/who", get(who))
            .route("/page", get(|| async { "page" }))
            .layer(axum::middleware::from_fn_with_state(auth, tiny_auth_client::auth_mw))
    };
    let spawn = |router: Router| async move {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        format!("http://{addr}")
    };
    let closed = spawn(app_for(auth.clone())).await;
    let open = spawn(app_for(auth.clone().with_guests())).await;
    let no_redirect =
        reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).default_headers(own_origin(addr)).build().unwrap();

    let m: Value = http.get(format!("{closed}/api/v1/who")).bearer_auth(&member).send().await.unwrap().json().await.unwrap();
    assert_eq!(m, json!({"files.delete": true, "wiki": false, "guest": false, "viewer": format!("Member {{ groups: [{gid}] }}")}));
    let a: Value = http.get(format!("{closed}/api/v1/who")).bearer_auth(&admin).send().await.unwrap().json().await.unwrap();
    assert_eq!((a["files.delete"].as_bool(), a["wiki"].as_bool(), a["viewer"].as_str()), (Some(true), Some(true), Some("All")));
    let s: Value = http.get(format!("{closed}/api/v1/who")).bearer_auth(STACK).send().await.unwrap().json().await.unwrap();
    assert_eq!(s["files.delete"], false, "the stack secret has no capabilities");
    // Guests: turned away where the app isn't open to them…
    let r = http.get(format!("{closed}/api/v1/who")).bearer_auth(&guest).send().await.unwrap();
    assert_eq!(r.status(), 403);
    let r = no_redirect.get(format!("{closed}/page")).bearer_auth(&guest).send().await.unwrap();
    assert_eq!(r.status(), 303);
    assert_eq!(r.headers()["location"], "http://auth.test/settings?no_access=1");
    // …and let in, as guests, where it is.
    let g: Value = http.get(format!("{open}/api/v1/who")).bearer_auth(&guest).send().await.unwrap().json().await.unwrap();
    assert_eq!(g["guest"], true);
    assert_eq!(g["viewer"], format!("Guest {{ groups: [{gid}] }}"));
    assert_eq!(g["files.delete"], false, "a guest in a group with files.delete still can't delete");
    let gs = http.get(format!("{base}/session")).bearer_auth(&guest).send().await.unwrap().json::<Value>().await.unwrap();
    assert!(gs["user"].get("capabilities").is_none(), "{gs}");

    // Web: the groups pages and the checkbox form.
    let cookie = |t: &str| format!("{}={t}", tiny_auth_api::SESSION_COOKIE);
    let web = format!("http://{addr}");
    let html = http.get(format!("{web}/admin/groups")).header("cookie", cookie(&admin)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("Accounting") && html.contains("Sales"), "{html}");
    let r = no_redirect
        .post(format!("{web}/admin/groups/{gid}"))
        .header("cookie", cookie(&admin))
        .form(&[(format!("member_{member_id}"), "1"), ("cap_wiki.pages.delete".to_string(), "1")])
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 303);
    let d: Value = http.get(format!("{base}/admin/groups/{gid}")).bearer_auth(&admin).send().await.unwrap().json().await.unwrap();
    assert_eq!(d["members"].as_array().unwrap().len(), 1);
    assert_eq!(d["capabilities"], json!(["wiki.pages.delete"]));
    let html = http.get(format!("{web}/admin/groups/{gid}")).header("cookie", cookie(&admin)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(r#"name="cap_wiki.pages.delete" value="1" checked"#), "{html}");
    let html = http.get(format!("{web}/admin")).header("cookie", cookie(&admin)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(r#"<option value="guest" selected>"#), "the guest's role is shown: {html}");
    // A refused name comes back with the reason.
    let html = http
        .post(format!("{web}/admin/groups"))
        .header("cookie", cookie(&admin))
        .form(&[("name", "SALES")])
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("There is already a group"), "{html}");
    // The guest's account page explains why they were sent there.
    let html = http.get(format!("{web}/settings?no_access=1")).header("cookie", cookie(&guest)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("As a guest you only see"), "{html}");

    // Deleting a group takes its grants along.
    let r = http.delete(format!("{base}/admin/groups/{gid}")).bearer_auth(&admin).send().await.unwrap();
    assert_eq!(r.status(), 204);
    let s: Value = http.get(format!("{base}/session")).bearer_auth(&member).send().await.unwrap().json().await.unwrap();
    assert!(s["user"].get("groups").is_none() && s["user"].get("capabilities").is_none(), "{s}");
}

#[allow(dead_code, reason = "only checks that the type is used")]
fn _state_is_used(_: AppState) {}
