//! Order sources tests (ADR 18): sources CRUD via the REST API,
//! fetch sync (with optional bearer token), and the push ingest
//! endpoint (per-source ingest token auth, single + batch payloads).

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::{Arc, Mutex};

use axum::http::HeaderMap;
use axum::{routing::get, Json, Router};
use tiny_orders::crm::CrmLink;
use tiny_orders_client::api::*;
use tiny_orders_client::TinyOrdersClient;

/// A unique temporary database per test.
fn temp_db_url(tag: &str) -> (String, std::path::PathBuf) {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-orders-sources-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

fn external_order(external_id: &str, email: &str, total_cents: i64) -> ExternalOrder {
    ExternalOrder {
        external_id: external_id.to_string(),
        customer_email: email.to_string(),
        status: "completed".to_string(),
        total_cents,
        currency: "USD".to_string(),
        ordered_at: "2026-01-15T10:30:00Z".to_string(),
        lines: vec![],
    }
}

/// Boot tiny-orders with the CRM deliberately down (orders stay
/// unlinked — degradation is covered in interop.rs).
async fn boot_orders(tag: &str) -> (std::net::SocketAddr, sqlx::SqlitePool) {
    let (db_url, _path) = temp_db_url(tag);
    let pool = tiny_core::db::init_pool(&db_url, tiny_orders::migrator()).await.expect("orders pool");
    // The fake shops of these tests listen on loopback.
    let (addr, _handle) = tiny_orders::spawn_ephemeral_with(
        pool.clone(),
        CrmLink::new("http://127.0.0.1:1"),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Allow,
    )
    .await
    .expect("orders server");
    (addr, pool)
}

/// Mock external orders API that records the Authorization header of
/// each request.
async fn spawn_mock_external(orders: Vec<ExternalOrder>) -> (std::net::SocketAddr, Arc<Mutex<Vec<Option<String>>>>) {
    let seen: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    let app = Router::new().route(
        "/orders",
        get(move |headers: HeaderMap| {
            let orders = orders.clone();
            let seen = seen_clone.clone();
            async move {
                seen.lock().unwrap().push(headers.get("authorization").and_then(|v| v.to_str().ok()).map(|s| s.to_string()));
                Json(orders)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, seen)
}

fn source_input(name: &str, base_url: &str, mode: &str) -> OrderSourceInput {
    OrderSourceInput { name: name.to_string(), base_url: base_url.to_string(), fetch_token: None, mode: mode.to_string(), enabled: true }
}

#[tokio::test]
async fn sources_crud_and_validation() {
    let (addr, _pool) = boot_orders("crud").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));

    // Invalid input is rejected (contract validation, ADR 4).
    let bad = OrderSourceInput {
        name: "".to_string(),
        base_url: "not-a-url".to_string(),
        fetch_token: None,
        mode: "fetch".to_string(),
        enabled: true,
    };
    let err = client.create_source(&bad).await.expect_err("invalid rejected");
    assert_eq!(err.status(), Some(400));

    // Create: ingest token is generated; fetch token is write-only.
    let mut input = source_input("Shop", "http://example.com/api", "both");
    input.fetch_token = Some("secret123".to_string());
    let source = client.create_source(&input).await.expect("create");
    assert!(!source.ingest_token.as_deref().unwrap_or("").is_empty());
    // The ingest token is returned once, at creation; reads omit it.
    let fetched = client.get_source(source.id).await.expect("get");
    assert!(fetched.ingest_token.is_none(), "get must not return the ingest token");
    let listed = client.list_sources().await.expect("list");
    assert!(listed.iter().all(|s| s.ingest_token.is_none()), "list must not return ingest tokens");
    assert!(source.has_fetch_token);
    assert!(source.can_fetch() && source.can_push());
    // The raw fetch token must not appear in the response JSON.
    let raw = reqwest::get(format!("http://{addr}/api/v1/sources")).await.unwrap().text().await.unwrap();
    assert!(!raw.contains("secret123"), "fetch token leaked: {raw}");

    // Update with fetch_token None keeps the stored token.
    let mut update = source_input("Shop v2", "http://example.com/v2", "fetch");
    update.fetch_token = None;
    let updated = client.update_source(source.id, &update).await.expect("update");
    assert_eq!(updated.name, "Shop v2");
    assert!(updated.has_fetch_token, "token kept on blank update");
    assert!(!updated.can_push(), "mode changed to fetch");

    // Update with Some("") clears the token.
    let mut clear = source_input("Shop v2", "http://example.com/v2", "fetch");
    clear.fetch_token = Some(String::new());
    let cleared = client.update_source(source.id, &clear).await.expect("clear");
    assert!(!cleared.has_fetch_token);

    // Delete.
    client.delete_source(source.id).await.expect("delete");
    let err = client.get_source(source.id).await.expect_err("gone");
    assert_eq!(err.status(), Some(404));
}

#[tokio::test]
async fn fetch_sync_sends_optional_bearer_token() {
    let (ext_addr, seen) = spawn_mock_external(vec![external_order("ext-1", "a@example.com", 1000)]).await;
    let (addr, _pool) = boot_orders("fetch-bearer").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));

    let mut input = source_input("Shop", &format!("http://{ext_addr}"), "fetch");
    input.fetch_token = Some("secret123".to_string());
    let source = client.create_source(&input).await.expect("create");

    let report = client.sync_source(source.id).await.expect("sync");
    assert_eq!(report.created, 1);
    assert_eq!(seen.lock().unwrap().as_slice(), &[Some("Bearer secret123".to_string())]);

    // Without a token, no Authorization header is sent.
    let (ext_addr2, seen2) = spawn_mock_external(vec![external_order("ext-2", "b@example.com", 2000)]).await;
    let source2 = client.create_source(&source_input("Shop2", &format!("http://{ext_addr2}"), "fetch")).await.expect("create 2");
    let report = client.sync_source(source2.id).await.expect("sync 2");
    assert_eq!(report.created, 1);
    assert_eq!(seen2.lock().unwrap().as_slice(), &[None]);
}

#[tokio::test]
async fn push_ingest_requires_the_source_token() {
    let (addr, _pool) = boot_orders("push-auth").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let source = client.create_source(&source_input("Shop", "", "push")).await.expect("create");
    let url = format!("http://{addr}/api/v1/sources/{}/ingest", source.id);
    let order = external_order("ext-1", "a@example.com", 1000);
    let http = reqwest::Client::new();

    // No token / wrong token: 401.
    let resp = http.post(&url).json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 401);
    let resp = http.post(&url).bearer_auth("wrong").json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 401);

    // Correct token, single order object.
    let resp = http.post(&url).bearer_auth(source.ingest_token.as_deref().unwrap()).json(&order).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let report: SyncReport = resp.json().await.unwrap();
    assert_eq!(report.created, 1);

    // Batch payload; re-pushing an existing external_id updates.
    let batch = vec![external_order("ext-1", "a@example.com", 1500), external_order("ext-2", "b@example.com", 2000)];
    let resp = http.post(&url).bearer_auth(source.ingest_token.as_deref().unwrap()).json(&batch).send().await.unwrap();
    let report: SyncReport = resp.json().await.unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(report.created, 1);

    let orders = client.list_orders(&ListOrdersParams::default()).await.expect("list");
    assert_eq!(orders.len(), 2);
    let updated = orders.iter().find(|o| o.external_id == "ext-1").unwrap();
    assert_eq!(updated.total_cents, 1500);
}

#[tokio::test]
async fn push_ingest_reports_invalid_orders() {
    let (addr, _pool) = boot_orders("push-invalid").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let source = client.create_source(&source_input("Shop", "", "push")).await.expect("create");
    let url = format!("http://{addr}/api/v1/sources/{}/ingest", source.id);

    let mut bad = external_order("ext-bad", "not-an-email", 1000);
    bad.status = "bogus".to_string();
    let good = external_order("ext-good", "a@example.com", 1000);
    let resp =
        reqwest::Client::new().post(&url).bearer_auth(source.ingest_token.as_deref().unwrap()).json(&vec![bad, good]).send().await.unwrap();
    assert_eq!(resp.status(), 200);
    let report: SyncReport = resp.json().await.unwrap();
    assert_eq!(report.created, 1);
    assert_eq!(report.errors.len(), 1);
    assert!(report.errors[0].contains("ext-bad"));
}

#[tokio::test]
async fn source_mode_and_enabled_are_enforced() {
    let (ext_addr, _seen) = spawn_mock_external(vec![external_order("ext-1", "a@example.com", 1000)]).await;
    let (addr, _pool) = boot_orders("modes").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let http = reqwest::Client::new();

    // Fetch-only source: push is rejected.
    let fetch_only = client.create_source(&source_input("F", &format!("http://{ext_addr}"), "fetch")).await.expect("create");
    let resp = http
        .post(format!("http://{addr}/api/v1/sources/{}/ingest", fetch_only.id))
        .bearer_auth(fetch_only.ingest_token.as_deref().unwrap())
        .json(&external_order("ext-9", "a@example.com", 1))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400);

    // Push-only source: fetch sync is rejected.
    let push_only = client.create_source(&source_input("P", "", "push")).await.expect("create");
    let err = client.sync_source(push_only.id).await.expect_err("push-only cannot fetch");
    assert_eq!(err.status(), Some(400));

    // Disabled source: both are rejected.
    let mut disabled = source_input("D", &format!("http://{ext_addr}"), "both");
    disabled.enabled = false;
    let disabled = client.create_source(&disabled).await.expect("create");
    let err = client.sync_source(disabled.id).await.expect_err("disabled cannot fetch");
    assert_eq!(err.status(), Some(400));
    let resp = http
        .post(format!("http://{addr}/api/v1/sources/{}/ingest", disabled.id))
        .bearer_auth(disabled.ingest_token.as_deref().unwrap())
        .json(&external_order("ext-9", "a@example.com", 1))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 400);
}

#[tokio::test]
async fn sync_all_aggregates_and_isolates_source_failures() {
    let (ext_addr, _seen) = spawn_mock_external(vec![external_order("ext-1", "a@example.com", 1000)]).await;
    let (addr, _pool) = boot_orders("sync-all").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));

    client.create_source(&source_input("Up", &format!("http://{ext_addr}"), "fetch")).await.expect("create up");
    client.create_source(&source_input("Down", "http://127.0.0.1:1", "fetch")).await.expect("create down");

    let report = client.sync().await.expect("sync all");
    assert_eq!(report.created, 1, "the up source synced");
    assert_eq!(report.errors.len(), 1, "the down source is reported");
    assert!(report.errors[0].contains("Down"), "error names the source: {:?}", report.errors);
}

#[tokio::test]
async fn push_ingest_matches_crm_contacts_by_email() {
    // Real CRM with a matching contact; push an order; it links.
    let (crm_db, _crm_path) = temp_db_url("crm");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, _crm_server) = tiny_crm::spawn_ephemeral(
        crm_pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("crm server");
    let crm = tiny_crm_client::TinyCrmClient::new(format!("http://{crm_addr}"));
    let contact = crm
        .create_contact(&tiny_crm_client::api::CreateContact {
            name: "Jane Doe".to_string(),
            company_id: None,
            email: "jane@acme.example".to_string(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .expect("contact");

    let (db_url, _path) = temp_db_url("orders-crm");
    let pool = tiny_core::db::init_pool(&db_url, tiny_orders::migrator()).await.expect("orders pool");
    let (addr, _handle) =
        tiny_orders::spawn_ephemeral(pool.clone(), CrmLink::new(format!("http://{crm_addr}"))).await.expect("orders server");
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let source = client.create_source(&source_input("Shop", "", "push")).await.expect("create");

    let resp = reqwest::Client::new()
        .post(format!("http://{addr}/api/v1/sources/{}/ingest", source.id))
        .bearer_auth(source.ingest_token.as_deref().unwrap())
        .json(&external_order("ext-1", "jane@acme.example", 1000))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    let orders = client.list_orders(&ListOrdersParams::default()).await.expect("list");
    assert_eq!(orders[0].crm_contact_id, Some(contact.id));
    assert_eq!(orders[0].customer_name.as_deref(), Some("Jane Doe"));
}

#[tokio::test]
async fn sync_errors_never_echo_the_source_response() {
    // A source aimed at an internal endpoint must not turn sync into a
    // way to read that endpoint (ADR 22): bodies are logged, not
    // returned, and redirects are not followed.
    let app = Router::new()
        .route("/orders", get(|| async { (axum::http::StatusCode::FORBIDDEN, "INTERNAL-SECRET-BODY") }))
        .route("/r/orders", get(|| async { (axum::http::StatusCode::FOUND, [(axum::http::header::LOCATION, "/orders")], "") }))
        .route("/bad/orders", get(|| async { "INTERNAL-SECRET-NOT-JSON" }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ext = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (addr, _pool) = boot_orders("no-echo").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    for base in [format!("http://{ext}"), format!("http://{ext}/r"), format!("http://{ext}/bad")] {
        client.create_source(&source_input("Internal", &base, "fetch")).await.expect("create");
    }
    let report = client.sync().await.expect("sync all");
    assert_eq!(report.errors.len(), 3, "{:?}", report.errors);
    for e in &report.errors {
        assert!(!e.contains("INTERNAL-SECRET"), "response echoed: {e}");
    }
}

/// Mock source with two pages linked by `Link: rel="next"`; `next` is
/// the link page 1 sends.
async fn spawn_paginated(next: &'static str) -> std::net::SocketAddr {
    use axum::extract::Query;
    use axum::response::IntoResponse;
    let app = Router::new().route(
        "/orders",
        get(move |Query(q): Query<std::collections::HashMap<String, String>>| async move {
            match q.get("page").map(String::as_str) {
                None | Some("1") => (
                    [(axum::http::header::LINK, format!("<{next}>; rel=\"next\""))],
                    Json(vec![external_order("p-1", "a@example.com", 100)]),
                )
                    .into_response(),
                _ => Json(vec![external_order("p-2", "b@example.com", 200)]).into_response(),
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

#[tokio::test]
async fn fetch_sync_follows_pagination_on_the_same_origin_only() {
    let (addr, _pool) = boot_orders("paginate").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));

    let shop = spawn_paginated("/orders?page=2").await;
    let source = client.create_source(&source_input("Paged", &format!("http://{shop}"), "fetch")).await.unwrap();
    let report = client.sync_source(source.id).await.expect("sync");
    assert_eq!(report.created, 2, "both pages are ingested");

    // A next link to another origin stops the sync instead of sending
    // the source's token elsewhere.
    let evil = spawn_paginated("http://127.0.0.1:1/orders?page=2").await;
    let source = client.create_source(&source_input("Evil", &format!("http://{evil}"), "fetch")).await.unwrap();
    let err = client.sync_source(source.id).await.expect_err("off-origin pagination");
    assert!(format!("{err:?}").contains("origin"), "{err:?}");
}

#[tokio::test]
async fn the_stored_token_stays_with_its_server() {
    let (addr, _pool) = boot_orders("token-origin").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let (elsewhere, seen) = spawn_mock_external(vec![]).await;

    let mut input = source_input("Shop", "https://shop.example.com/api", "fetch");
    input.fetch_token = Some("secret123".to_string());
    let source = client.create_source(&input).await.expect("create");

    // Another path on the same server keeps the token.
    let moved = client.update_source(source.id, &source_input("Shop", "https://shop.example.com/v2", "fetch")).await.expect("same origin");
    assert!(moved.has_fetch_token);

    // Another server, port or scheme would get a token that isn't its.
    for other in [format!("http://{elsewhere}"), "https://shop.example.com:8443/api".to_string(), "http://shop.example.com/api".to_string()]
    {
        let res = reqwest::Client::new()
            .put(format!("http://{addr}/api/v1/sources/{}", source.id))
            .json(&source_input("Shop", &other, "fetch"))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 400, "{other}");
        assert_eq!(res.json::<serde_json::Value>().await.unwrap()["code"], "fetch-token-other-server");
    }
    assert_eq!(client.get_source(source.id).await.unwrap().base_url, "https://shop.example.com/v2");
    let page = reqwest::Client::new()
        .post(format!("http://{addr}/sources/{}/edit", source.id))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("name=Shop&base_url=http://{elsewhere}&mode=fetch&enabled=on"))
        .send()
        .await
        .unwrap();
    assert!(page.text().await.unwrap().contains("another server"), "the form says why");
    assert_eq!(client.get_source(source.id).await.unwrap().base_url, "https://shop.example.com/v2");

    // Clearing or entering the token again is a decision: allowed.
    let mut again = source_input("Shop", &format!("http://{elsewhere}"), "fetch");
    again.fetch_token = Some("for-the-new-one".to_string());
    client.update_source(source.id, &again).await.expect("new token");
    client.sync_source(source.id).await.expect("sync");
    assert_eq!(seen.lock().unwrap().as_slice(), &[Some("Bearer for-the-new-one".to_string())]);
}

#[tokio::test]
async fn a_rotated_ingest_token_replaces_the_old_one() {
    let (addr, _pool) = boot_orders("rotate").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let source = client.create_source(&source_input("Webhook", "", "push")).await.expect("create");
    let old = source.ingest_token.expect("shown at creation");
    let rotated = client.rotate_source_token(source.id).await.expect("rotate");
    let new = rotated.ingest_token.expect("shown at rotation");
    assert_ne!(old, new);

    let push = |token: String| {
        let order = external_order("ext-1", "a@example.com", 1000);
        reqwest::Client::new().post(format!("http://{addr}/api/v1/sources/{}/ingest", source.id)).bearer_auth(token).json(&order).send()
    };
    assert_eq!(push(old).await.unwrap().status().as_u16(), 401);
    assert_eq!(push(new).await.unwrap().status().as_u16(), 200);
    let err = client.rotate_source_token(9999).await.expect_err("unknown source");
    assert_eq!(err.status(), Some(404));
}

/// Tokens an earlier release stored as they are: hashed at startup,
/// and the external system goes on pushing with the token it has.
#[tokio::test]
async fn plain_ingest_tokens_from_before_are_hashed_and_keep_working() {
    let (addr, pool) = boot_orders("rehash").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let hashed_already = client.create_source(&source_input("New", "", "push")).await.expect("create");
    let legacy = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let id: i64 = sqlx::query_scalar("INSERT INTO order_sources (name, mode, ingest_token) VALUES ('Old', 'push', ?) RETURNING id")
        .bind(legacy)
        .fetch_one(&pool)
        .await
        .unwrap();
    let push = |source: i64, token: String| {
        let order = external_order(&format!("ext-{source}"), "a@example.com", 1000);
        let req = reqwest::Client::new().post(format!("http://{addr}/api/v1/sources/{source}/ingest")).bearer_auth(token);
        async move { req.json(&order).send().await.unwrap().status().as_u16() }
    };
    // A row that was never rehashed opens for nobody (the binary
    // rehashes before it listens).
    assert_eq!(push(id, legacy.to_string()).await, 401);

    assert_eq!(tiny_orders::db::hash_plain_ingest_tokens(&pool).await.unwrap(), 1);
    assert_eq!(tiny_orders::db::hash_plain_ingest_tokens(&pool).await.unwrap(), 0, "hashes are left alone");
    let stored: String = sqlx::query_scalar("SELECT ingest_token FROM order_sources WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(stored, tiny_orders::db::stored_ingest_token(legacy));
    assert!(stored.starts_with("sha256:") && !stored.contains(legacy));
    assert_eq!(push(id, legacy.to_string()).await, 200);
    assert_eq!(push(id, stored).await, 401, "the hash is no token");
    assert_eq!(push(hashed_already.id, hashed_already.ingest_token.unwrap()).await, 200);
}

/// tiny-orders as it runs without `TINY_ALLOW_INTERNAL_HOSTS`.
async fn boot_orders_refusing(tag: &str) -> (std::net::SocketAddr, sqlx::SqlitePool) {
    let (db_url, _path) = temp_db_url(tag);
    let pool = tiny_core::db::init_pool(&db_url, tiny_orders::migrator()).await.expect("orders pool");
    let (addr, _handle) = tiny_orders::spawn_ephemeral_with(
        pool.clone(),
        CrmLink::new("http://127.0.0.1:1"),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Refuse,
    )
    .await
    .expect("orders server");
    (addr, pool)
}

/// A source's address is entered by people: one inside the server's
/// own network is refused when saving, with a message, unless the
/// operator allows such addresses (`TINY_ALLOW_INTERNAL_HOSTS`).
#[tokio::test]
async fn addresses_inside_the_own_network_are_refused_unless_allowed() {
    let (addr, _pool) = boot_orders_refusing("internal-refuse").await;
    let (allowing, _pool) = boot_orders("internal-allow").await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));
    let http = reqwest::Client::new();

    // `localhost` is a name that resolves to loopback; the last three
    // are other spellings of 127.0.0.1.
    let internal = [
        "http://127.0.0.1:9000",
        "http://10.0.0.5/api",
        "http://[::1]:9000",
        "http://169.254.169.254/latest",
        "http://localhost:9000",
        "http://2130706433/",
        "http://127.1/",
        "http://[::ffff:127.0.0.1]/",
    ];
    for url in internal {
        for mode in ["fetch", "push"] {
            let res = http.post(format!("http://{addr}/api/v1/sources")).json(&source_input("Shop", url, mode)).send().await.unwrap();
            assert_eq!(res.status().as_u16(), 400, "{url}");
            let err: serde_json::Value = res.json().await.unwrap();
            assert_eq!(err["code"], "base-url-internal", "{url}");
            assert!(err["error"].as_str().unwrap_or_default().contains("inside the server's own network"), "{err}");
        }
        TinyOrdersClient::new(format!("http://{allowing}")).create_source(&source_input("Shop", url, "fetch")).await.expect(url);
    }
    assert!(client.list_sources().await.unwrap().is_empty());

    // An existing source can't be moved there either, and the form says why (here in German).
    let source = client.create_source(&source_input("Shop", "https://203.0.113.7/api", "fetch")).await.expect("a public address");
    let res = http
        .put(format!("http://{addr}/api/v1/sources/{}", source.id))
        .json(&source_input("Shop", "http://10.0.0.5", "fetch"))
        .send()
        .await
        .unwrap();
    assert_eq!(res.json::<serde_json::Value>().await.unwrap()["code"], "base-url-internal");
    for path in ["/sources/new".to_string(), format!("/sources/{}/edit", source.id)] {
        let page = http
            .post(format!("http://{addr}{path}"))
            .header("accept-language", "de")
            .header("content-type", "application/x-www-form-urlencoded")
            .body("name=Intern&base_url=http://169.254.169.254/&mode=fetch&enabled=on")
            .send()
            .await
            .unwrap();
        assert!(page.text().await.unwrap().contains("169.254.169.254 ist eine Adresse im eigenen Netz des Servers"), "{path}");
    }
    let sources = client.list_sources().await.unwrap();
    assert_eq!(sources.iter().map(|s| s.base_url.as_str()).collect::<Vec<_>>(), ["https://203.0.113.7/api"]);
}

/// The rule holds when fetching, whatever is stored: a source saved
/// before the rule (or with the switch on) that points into the
/// server's own network is not fetched, and the answer says why.
#[tokio::test]
async fn a_stored_internal_address_is_not_fetched() {
    let (addr, pool) = boot_orders_refusing("internal-fetch").await;
    let (shop, seen) = spawn_mock_external(vec![external_order("ext-1", "a@b.example", 100)]).await;
    let client = TinyOrdersClient::new(format!("http://{addr}"));

    // As stored by an earlier release: straight into the database.
    for (name, url) in [("Literal", format!("http://{shop}")), ("Name", format!("http://localhost:{}", shop.port()))] {
        let (source, _token) = tiny_orders::db::create_source(&pool, name, &url, "secret123", "fetch", true).await.expect("stored");
        let err = client.sync_source(source.id).await.expect_err("refused");
        assert!(err.to_string().contains("inside the server's own network"), "{name}: {err}");
        assert!(err.to_string().contains("TINY_ALLOW_INTERNAL_HOSTS"), "{name}: {err}");
    }
    // Syncing everything reports each source and goes on.
    let report = client.sync().await.expect("sync all");
    assert_eq!((report.created, report.errors.len()), (0, 2), "{:?}", report.errors);
    assert!(report.errors.iter().all(|e| e.contains("own network")), "{:?}", report.errors);
    assert!(seen.lock().unwrap().is_empty(), "no request reached the internal address, and no token");
}
