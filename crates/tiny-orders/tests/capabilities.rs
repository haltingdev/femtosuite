//! Permissions in tiny-orders (plan permissions.md step 5, ADR 37):
//! invoices are created, changed and deleted only with
//! `orders.invoices.issue` (REST, web, MCP), and the buttons hide
//! without it; reading stays open to members. Guests don't get in.
//! tiny-auth is faked by a local server.

use axum::http::HeaderMap;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of a group holding `orders.invoices.issue`.
const BILLING: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Member without capabilities.
const MEMBER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
/// A member who may manage the order sources, nothing else.
const SOURCES: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
/// A member who may change the settings, nothing else.
const SETTINGS: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            BILLING => (2, "member", vec!["orders.invoices.issue"]),
            MEMBER => (3, "member", vec![]),
            GUEST => (4, "guest", vec![]),
            SETTINGS => (5, "member", vec!["orders.settings.manage"]),
            SOURCES => (6, "member", vec!["orders.sources.manage"]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [10], "capabilities": caps},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let app = axum::Router::new().route("/api/v1/session", get(session));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

struct World {
    base: String,
    http: reqwest::Client,
}

impl World {
    async fn get(&self, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
    async fn send(&self, token: &str, method: reqwest::Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn post_form(&self, token: &str, path: &str) -> u16 {
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("content-type", "application/x-www-form-urlencoded")
            .body("next=/invoices")
            .send()
            .await
            .unwrap();
        r.status().as_u16()
    }
    async fn mcp(&self, token: &str, tool: &str, args: Value) -> String {
        let url = format!("{}/mcp", self.base);
        let post = |body: Value, session: Option<String>| {
            let mut req = self.http.post(&url).bearer_auth(token).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            req.send()
        };
        let init = post(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "caps-test", "version": "1"}}}),
            None,
        )
        .await
        .unwrap();
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let res = post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}}), session)
            .await
            .unwrap();
        res.text().await.unwrap()
    }
}

#[tokio::test]
async fn invoices_need_the_capability_and_guests_stay_out() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-caps-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    for (ext, total) in [("A-1", 1000), ("A-2", 2000), ("A-3", 3000)] {
        sqlx::query("INSERT INTO orders (external_id, customer_email, status, total_cents, ordered_at) VALUES (?, 'c@example.com', 'completed', ?, '2026-12-01T10:00:00Z')")
            .bind(ext)
            .bind(total)
            .execute(&pool)
            .await
            .unwrap();
    }
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with(pool, crm, auth, tiny_core::net::InternalHosts::Allow).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    use reqwest::Method;

    // Guests don't get into tiny-orders at all.
    assert_eq!(w.get(GUEST, "/api/v1/orders").await.0, 403);
    let browser = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let r = browser.get(format!("{}/invoices", w.base)).bearer_auth(GUEST).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 303, "browsers go to their account page");
    assert!(r.headers()["location"].to_str().unwrap().ends_with("/settings?no_access=1"));

    // Without the capability: reading yes, writing no.
    assert_eq!(w.get(MEMBER, "/api/v1/invoices").await.0, 200);
    assert_eq!(w.send(MEMBER, Method::POST, "/api/v1/invoices", json!({"order_id": 1})).await.0, 403);
    assert_eq!(w.post_form(MEMBER, "/web/orders/1/invoice").await, 403);
    assert!(!w.mcp(MEMBER, "create_invoice_draft", json!({"order_id": 1})).await.contains("\"lines\""));

    // With it (and as admin): create, change, delete a draft.
    let (s, inv) = w.send(BILLING, Method::POST, "/api/v1/invoices", json!({"order_id": 1})).await;
    assert_eq!(s, 200, "{inv}");
    let inv_id = inv["id"].as_i64().unwrap();
    assert_eq!(w.post_form(ADMIN, "/web/orders/2/invoice").await, 200, "redirect to the order, followed");
    assert!(w.mcp(BILLING, "create_invoice_draft", json!({"order_id": 3})).await.contains("\"lines\""));

    let change = json!({"currency": "EUR", "tax_case": "standard", "due_date": "2027-01-15", "lines": []});
    assert_eq!(w.send(MEMBER, Method::PUT, &format!("/api/v1/invoices/{inv_id}"), change.clone()).await.0, 403);
    assert_eq!(w.send(MEMBER, Method::POST, &format!("/api/v1/invoices/{inv_id}/issue"), json!({})).await.0, 403);
    assert_eq!(w.send(MEMBER, Method::PUT, &format!("/api/v1/invoices/{inv_id}/status"), json!({"status": "cancelled"})).await.0, 403);
    assert_eq!(w.post_form(MEMBER, &format!("/invoices/{inv_id}")).await, 403);
    assert_eq!(w.post_form(MEMBER, &format!("/web/invoices/{inv_id}/status")).await, 403);
    let (s, page) = w.get(MEMBER, &format!("/invoices/{inv_id}")).await;
    assert_eq!(s, 200, "reading the invoice page is fine");
    assert!(!page.contains("name=\"intent\""), "no editor without the capability");
    assert_eq!(w.post_form(MEMBER, &format!("/web/invoices/{inv_id}/delete")).await, 403);
    assert_eq!(w.send(MEMBER, Method::DELETE, &format!("/api/v1/invoices/{inv_id}"), json!({})).await.0, 403);
    let (s, page) = w.get(BILLING, &format!("/invoices/{inv_id}")).await;
    assert_eq!(s, 200);
    assert!(page.contains("name=\"intent\""), "the draft editor");
    assert_eq!(w.send(BILLING, Method::PUT, &format!("/api/v1/invoices/{inv_id}"), change).await.0, 200);
    assert_eq!(w.send(BILLING, Method::DELETE, &format!("/api/v1/invoices/{inv_id}"), json!({})).await.0, 204);

    // The buttons follow the capability.
    let (_, list) = w.get(MEMBER, "/invoices").await;
    assert!(list.contains("A-2") && !list.contains("/web/invoices/"), "invoices listed, no draft buttons without the capability");
    assert!(!list.contains("/invoices/new"));
    let (_, list) = w.get(BILLING, "/invoices").await;
    assert!(list.contains("/web/invoices/") && list.contains("/invoices/new"));
    let (_, order) = w.get(MEMBER, "/orders/1").await;
    assert!(!order.contains("/web/orders/1/invoice"), "no 'create invoice' without the capability");
    let (_, order) = w.get(BILLING, "/orders/1").await;
    assert!(order.contains("/web/orders/1/invoice"));

    // Settings: seller details (ADR 40) and sending; everyone reads,
    // `orders.settings.manage` (and admins) change them, invoice rights
    // or not (plan settings.md, step 4).
    let seller = json!({"name": "Tiny GmbH", "country": "DE"});
    assert_eq!(w.get(MEMBER, "/api/v1/seller").await.0, 200);
    assert_eq!(w.send(MEMBER, Method::PUT, "/api/v1/seller", seller.clone()).await.0, 403);
    assert_eq!(w.send(BILLING, Method::PUT, "/api/v1/seller", seller.clone()).await.0, 403);
    assert_eq!(w.post_form(BILLING, "/settings").await, 403);
    let (s, saved) = w.send(SETTINGS, Method::PUT, "/api/v1/seller", json!({"name": "Tiny Settings", "country": "DE"})).await;
    assert_eq!((s, saved["name"].as_str()), (200, Some("Tiny Settings")));
    let (s, saved) = w.send(ADMIN, Method::PUT, "/api/v1/seller", seller).await;
    assert_eq!((s, saved["name"].as_str()), (200, Some("Tiny GmbH")));
    let (s, bad) = w.send(ADMIN, Method::PUT, "/api/v1/seller", json!({"iban": "DE00 1234"})).await;
    assert_eq!((s, bad["code"].as_str()), (400, Some("iban-invalid")));
    let (_, page) = w.get(MEMBER, "/settings").await;
    assert!(page.contains("Tiny GmbH") && !page.contains("name=\"iban\""), "read-only for members");
    assert!(page.contains("but not change them") && !page.contains("suite-settings-nav"), "read-only note, no jump links");
    let (_, page) = w.get(SETTINGS, "/settings").await;
    assert!(page.contains("name=\"iban\"") && page.contains("<a href=\"#sending\">"), "the form, with jump links");
    let (_, page) = w.get(ADMIN, "/settings").await;
    assert!(page.contains("name=\"iban\""), "the form for admins");
    // The old address leads there.
    let r = w.http.get(format!("{}/seller", w.base)).bearer_auth(MEMBER).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.url().path()), (200, "/settings"));
    let _ = std::fs::remove_file(&db);
}

/// Syncing sends the stored token out and writes orders, rotating locks
/// the pushing system out: both need `orders.sources.manage`, like
/// editing the source.
#[tokio::test]
async fn syncing_and_rotating_need_the_sources_capability() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-orders-caps-sources-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_orders::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url);
    let crm = tiny_orders::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_orders::spawn_ephemeral_with(pool.clone(), crm, auth, tiny_core::net::InternalHosts::Allow).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    use reqwest::Method;

    let input = json!({"name": "Webhook", "base_url": "", "mode": "push", "enabled": true});
    let (s, source) = w.send(SOURCES, Method::POST, "/api/v1/sources", input).await;
    assert_eq!(s, 201, "{source}");
    let id = source["id"].as_i64().unwrap();
    // One to fetch from, whose server is down: syncing runs and says so.
    let input = json!({"name": "Shop", "base_url": "http://127.0.0.1:1", "mode": "fetch", "enabled": true});
    assert_eq!(w.send(SOURCES, Method::POST, "/api/v1/sources", input).await.0, 201);
    let rotate = format!("/api/v1/sources/{id}/rotate-token");

    assert_eq!(w.send(MEMBER, Method::POST, "/api/v1/sync", json!({})).await.0, 403);
    assert_eq!(w.send(MEMBER, Method::POST, &format!("/api/v1/sources/{id}/sync"), json!({})).await.0, 403);
    assert_eq!(w.send(MEMBER, Method::POST, &rotate, json!({})).await.0, 403);
    assert_eq!(w.post_form(MEMBER, "/web/sync").await, 403);
    assert_eq!(w.post_form(MEMBER, &format!("/sources/{id}/rotate-token")).await, 403);
    let refused = w.mcp(MEMBER, "sync_orders", json!({})).await;
    assert!(refused.contains("orders.sources.manage"), "{refused}");
    assert!(!w.get(MEMBER, "/orders").await.1.contains("/web/sync"), "no button without the capability");

    assert_eq!(w.send(SOURCES, Method::POST, "/api/v1/sync", json!({})).await.0, 200);
    let (s, rotated) = w.send(SOURCES, Method::POST, &rotate, json!({})).await;
    assert_eq!(s, 200);
    assert_ne!(rotated["ingest_token"], source["ingest_token"]);
    let synced = w.mcp(SOURCES, "sync_orders", json!({})).await;
    assert!(synced.contains("created"), "{synced}");
    assert!(w.get(SOURCES, "/orders").await.1.contains("/web/sync"));

    // Reading the sources needs the capability too, like their page:
    // REST and MCP.
    for path in ["/api/v1/sources".to_string(), format!("/api/v1/sources/{id}")] {
        assert_eq!(w.send(MEMBER, Method::GET, &path, json!(null)).await.0, 403, "{path}");
        assert_eq!(w.send(BILLING, Method::GET, &path, json!(null)).await.0, 403, "{path}");
        assert_eq!(w.send(SOURCES, Method::GET, &path, json!(null)).await.0, 200, "{path}");
    }
    assert_eq!(w.get(MEMBER, "/sources").await.0, 403);
    let refused = w.mcp(MEMBER, "list_sources", json!({})).await;
    assert!(refused.contains("orders.sources.manage") && !refused.contains("Webhook"), "{refused}");
    let listed = w.mcp(SOURCES, "list_sources", json!({})).await;
    assert!(listed.contains("Webhook") && !listed.contains("ingest_token"), "{listed}");

    // Only the hash of an ingest token is stored, and the page shows a
    // token once: in the answer to making it.
    let token = rotated["ingest_token"].as_str().unwrap().to_string();
    let stored: String = sqlx::query_scalar("SELECT ingest_token FROM order_sources WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
    assert!(stored.starts_with("sha256:") && !stored.contains(&token), "{stored}");
    let (_, page) = w.get(SOURCES, "/sources").await;
    assert!(!page.contains(&token) && !page.contains(&stored), "{page}");
    assert!(page.contains("&lt;ingest token&gt;") && page.contains("make a new one"), "{page}");
    let (_, edit) = w.get(SOURCES, &format!("/sources/{id}/edit")).await;
    assert!(!edit.contains(&token) && !edit.contains(&stored), "{edit}");

    let form = |path: String, body: &'static str| {
        let req = w.http.post(format!("{}{path}", w.base)).bearer_auth(SOURCES).header("content-type", "application/x-www-form-urlencoded");
        async move {
            let r = req.body(body).send().await.unwrap();
            let no_store = r.headers().get("cache-control").is_some_and(|v| v.to_str().unwrap().contains("no-store"));
            (r.status().as_u16(), no_store, r.text().await.unwrap())
        }
    };
    let shown = |html: &str| {
        let at = html.find("id=\"new-ingest-token\" value=\"").map(|i| i + "id=\"new-ingest-token\" value=\"".len());
        at.map(|i| html[i..i + 64].to_string())
    };
    let push = |source: i64, token: String| {
        let req = w.http.post(format!("{}/api/v1/sources/{source}/ingest", w.base)).bearer_auth(token);
        async move { req.json(&json!([])).send().await.unwrap().status().as_u16() }
    };
    let (s, no_store, html) = form(format!("/sources/{id}/rotate-token"), "").await;
    let new = shown(&html).expect("the new token is on the page");
    assert!(s == 200 && no_store && html.contains("Webhook"), "{html}");
    assert_eq!((push(id, token).await, push(id, new.clone()).await), (401, 200), "the page's token is the one that works");
    assert!(!w.get(SOURCES, "/sources").await.1.contains(&new), "gone on the next look");

    // A new source: the same, on the page and in the modal (HTMX).
    let (s, no_store, html) = form("/sources/new".into(), "name=Shop+two&mode=push&enabled=1").await;
    let made = shown(&html).expect("the token of the new source");
    assert!(s == 200 && no_store && html.contains("Shop two"), "{html}");
    let two: i64 = sqlx::query_scalar("SELECT id FROM order_sources WHERE name = 'Shop two'").fetch_one(&pool).await.unwrap();
    assert_eq!(push(two, made).await, 200);
    let r = w
        .http
        .post(format!("{}/sources/new", w.base))
        .bearer_auth(SOURCES)
        .header("hx-request", "true")
        .header("content-type", "application/x-www-form-urlencoded")
        .body("name=Shop+three&mode=both&base_url=http%3A%2F%2F127.0.0.1%3A1&enabled=1")
        .send()
        .await
        .unwrap();
    assert!(r.headers().get("hx-redirect").is_none());
    let html = r.text().await.unwrap();
    let three: i64 = sqlx::query_scalar("SELECT id FROM order_sources WHERE name = 'Shop three'").fetch_one(&pool).await.unwrap();
    assert!(html.contains("modal is-active") && !html.contains("<html"), "{html}");
    assert_eq!(push(three, shown(&html).expect("the token in the modal")).await, 200);
    // A source nothing is pushed to shows no token.
    let r = w
        .http
        .post(format!("{}/sources/new", w.base))
        .bearer_auth(SOURCES)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("name=Pull+only&mode=fetch&base_url=http%3A%2F%2F127.0.0.1%3A1&enabled=1")
        .send()
        .await
        .unwrap();
    assert!(r.url().query().is_some_and(|q| q.starts_with("notice=")), "{}", r.url());
    assert!(shown(&r.text().await.unwrap()).is_none());
    let _ = std::fs::remove_file(&db);
}
