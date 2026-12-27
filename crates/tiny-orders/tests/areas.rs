//! tiny-orders while the org doesn't use orders, quotes, recurring invoices
//! or bank statements (ADR 97): their paths are gone, nothing else mentions
//! them, and everything is back with the switch.
//!
//! The switches are one value per process, so one test does all of it.

// Typst (ADR 42) in the test binary: macOS's linker notes that the
// unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use reqwest::Client;
use serde_json::{json, Value};
use tiny_core::features;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

struct Orders {
    base: String,
    http: Client,
}

impl Orders {
    async fn get(&self, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).header("accept-language", "en").send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn json(&self, path: &str) -> Value {
        serde_json::from_str(&self.get(path).await.1).unwrap()
    }

    async fn create(&self, path: &str, body: Value) -> i64 {
        let r = self.http.post(format!("{}/api/v1{path}", self.base)).json(&body).send().await.unwrap();
        let (status, made) = (r.status().as_u16(), r.json::<Value>().await.unwrap());
        assert_eq!(status, 200, "{path}: {made}");
        made["id"].as_i64().unwrap()
    }

    /// The answers to `initialize` and to one more call.
    async fn mcp(&self, method: &str, params: Value) -> (String, String) {
        let post = |body: Value, session: Option<String>| {
            let mut req = self.http.post(format!("{}/mcp", self.base)).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            async move { req.send().await.unwrap() }
        };
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "areas-test", "version": "1"}}});
        let init = post(hello, None).await;
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let init = init.text().await.unwrap();
        post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await;
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params});
        (init, post(call, session).await.text().await.unwrap())
    }
}

/// What a person sees of a page: hidden parts keep their values, and the
/// names of fields aren't read by anyone.
fn shown(html: &str) -> String {
    let mut text = String::new();
    let (mut rest, mut hidden) = (html, 0usize);
    while let Some(open) = rest.find('<') {
        if hidden == 0 {
            text.push_str(&rest[..open]);
        }
        let end = open + rest[open..].find('>').unwrap();
        let tag = &rest[open + 1..end];
        let name = tag.trim_start_matches('/').split_whitespace().next().unwrap_or_default();
        // Only containers of these kinds are hidden, and they nest.
        if name == "div" || name == "fieldset" {
            match (tag.starts_with('/'), hidden) {
                (true, 1..) => hidden -= 1,
                (false, 1..) => hidden += 1,
                (false, 0) if tag.ends_with(" hidden") => hidden = 1,
                _ => {}
            }
        } else if hidden == 0 && name == "a" {
            text.push_str(tag);
        }
        rest = &rest[end + 1..];
    }
    text.to_lowercase()
}

/// Area, its pages, and words that only belong to it.
const AREAS: &[(&str, &str, &[&str], &[&str])] = &[
    ("orders.sources", "Orders", &["/orders", "/orders/1", "/sources", "/api/v1/orders", "/api/v1/sources"], &["order", "revenue"]),
    ("orders.quotes", "Quotes", &["/quotes", "/quotes/1", "/api/v1/quotes"], &["quote"]),
    ("orders.recurring", "Recurring invoices", &["/recurring", "/api/v1/recurring"], &["recurring", "maintenance"]),
    ("orders.bank", "Bank matching", &["/bank"], &["bank statement", "import bank", "/bank"]),
];
const SHARED_PAGES: &[&str] = &["/", "/invoices", "/invoices/1", "/invoices/new", "/reminders", "/settings"];

#[tokio::test]
async fn an_area_that_is_off_leaves_nothing_behind() {
    let path = std::env::temp_dir().join(format!("tiny-orders-areas-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_orders::migrator()).await.unwrap();
    let (addr, _server) = tiny_orders::spawn_ephemeral(pool.clone(), tiny_orders::crm::CrmLink::new("http://127.0.0.1:1")).await.unwrap();
    let app =
        Orders { base: format!("http://{addr}"), http: Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap() };

    let invoice = app.create("/invoices", json!({"crm_company_id": 7})).await;
    let quote = app.create("/quotes", json!({"crm_company_id": 7})).await;
    assert_eq!((invoice, quote), (1, 1));
    for sql in [
        "INSERT INTO orders (id, external_id, customer_email, crm_contact_id, status, total_cents, currency, ordered_at)
         VALUES (1, 'SHOP-77', 'rita@x.test', 3, 'completed', 9900, 'EUR', '2026-11-02T10:00:00Z')",
        "INSERT INTO recurring_invoices (id, name, template_json, interval, start_date, paused) VALUES (1, 'Maintenance', '{}', 'month', '2026-01-01', 1)",
        "UPDATE invoices SET order_id = 1, quote_id = 1, recurring_id = 1 WHERE id = 1",
        "UPDATE seller_settings SET quote_text_before = 'Dear customer' WHERE id = 1",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }

    let all: Vec<&str> = AREAS.iter().map(|(id, ..)| *id).collect();
    let single = all.chunks(1);
    for off in [&[][..], &all[..]].into_iter().chain(single) {
        switch_off(off);
        let on = |id: &str| !off.contains(&id);

        for (id, name, pages, _) in AREAS {
            for path in *pages {
                let (status, body) = app.get(path).await;
                assert_eq!(status, if on(id) { 200 } else { 404 }, "{path} with {off:?} off");
                if !on(id) && path.starts_with("/api/") {
                    assert!(body.contains("area-switched-off"), "{path}: {body}");
                } else if !on(id) {
                    assert!(body.contains(&format!("“{name}” is switched off")), "{path}: {body}");
                }
            }
        }

        for path in SHARED_PAGES {
            let (status, html) = app.get(path).await;
            assert_eq!(status, 200, "{path} with {off:?} off");
            // The app is called that, whatever it is used for.
            let text = shown(&html).replace("tiny orders", "").replace("tiny&nbsp;orders", "").replace("tiny-orders", "");
            for (id, _, _, words) in AREAS.iter().filter(|(id, ..)| !on(id)) {
                for word in *words {
                    assert!(!text.contains(word), "{path} mentions {word:?} with {id} off: {text}");
                }
            }
        }
        // Shown where they are in use, so that the check above means something.
        let page = app.get("/invoices/1").await.1;
        for (id, link) in [("orders.sources", "SHOP-77"), ("orders.quotes", "/quotes/1"), ("orders.recurring", "Maintenance")] {
            assert_eq!(page.contains(link), on(id), "{link} with {off:?} off");
        }
        assert!(app.get("/settings").await.1.contains("Dear customer"), "saving the form keeps the texts");

        let hits = app.json("/api/v1/search?q=SHOP").await["hits"].to_string();
        assert_eq!(hits.contains("\"kind\":\"order\""), on("orders.sources"), "{hits}");
        let commands = app.json("/api/v1/commands?lang=en").await.to_string();
        for (id, link) in [("orders.sources", "\"/orders"), ("orders.sources", "\"/sources"), ("orders.quotes", "\"/quotes")] {
            assert_eq!(commands.contains(link), on(id), "{link}: {commands}");
        }
        assert!(commands.contains("\"/invoices"), "{commands}");
        let stats = app.json("/api/v1/stats").await;
        assert_eq!(stats["orders_total"] == 1, on("orders.sources"), "{stats}");
        // What tiny-crm asks for a contact.
        assert_eq!(app.json("/api/v1/contacts/3/orders").await.as_array().unwrap().len(), usize::from(on("orders.sources")));
        assert_eq!(app.get("/api/v1/contacts/3/invoices").await.0, 200);
        // Shops are told to come back.
        if !on("orders.sources") {
            let r = app.http.post(format!("{}/api/v1/sources/1/ingest", app.base)).send().await.unwrap();
            assert_eq!(r.status(), 503);
        }

        let (hello, tools) = app.mcp("tools/list", json!({})).await;
        assert_eq!((hello.contains("sync_orders"), hello.contains("quote")), (on("orders.sources"), on("orders.quotes")), "{hello}");
        let names: Vec<&str> = tools.split("\"name\":\"").skip(1).filter_map(|t| t.split('"').next()).collect();
        for (word, id) in [("order", "orders.sources"), ("source", "orders.sources"), ("quote", "orders.quotes")] {
            assert_eq!(names.iter().any(|t| t.contains(word)), on(id), "{word} in {names:?}");
        }
        assert!(names.contains(&"list_invoices"));
        let (_, call) = app.mcp("tools/call", json!({"name": "list_orders", "arguments": {}})).await;
        assert_eq!(call.contains("SHOP-77"), on("orders.sources"), "{call}");
    }

    switch_off(&[]);
    assert!(app.get("/orders/1").await.1.contains("SHOP-77"), "back again, with its data");
    let _ = std::fs::remove_file(&path);
}

/// The registry names paths as text, so nothing but this notices when a
/// route is renamed or a new one is forgotten.
#[test]
fn the_registry_matches_the_routes() {
    let routes = |source: &'static str, base: &'static str| {
        source.split(".route(\"").skip(1).map(move |r| format!("{base}{}", r.split('"').next().unwrap()))
    };
    let all: Vec<String> = routes(include_str!("../src/web/mod.rs"), "").chain(routes(include_str!("../src/api.rs"), "/api/v1")).collect();
    assert!(all.len() > 60, "found {}", all.len());
    let area = |route: &str| features::area_of_path("orders", route).map(|a| a.id);
    for a in features::areas_of("orders") {
        for prefix in a.paths {
            let own = |r: &&String| r.split(prefix).nth(1).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            assert!(all.iter().filter(own).any(|r| area(r) == Some(a.id)), "no route for {prefix}");
        }
    }
    for route in &all {
        // It answers with an empty list instead.
        if route == "/api/v1/contacts/{id}/orders" {
            continue;
        }
        for (word, id) in [
            ("order", "orders.sources"),
            ("source", "orders.sources"),
            ("quote", "orders.quotes"),
            ("recurring", "orders.recurring"),
            ("bank", "orders.bank"),
        ] {
            if route.contains(word) {
                assert_eq!(area(route), Some(id), "{route}");
            }
        }
    }
}
