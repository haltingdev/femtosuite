//! tiny-crm while the org doesn't use deals, tickets or both (ADR 97):
//! their paths are gone, nothing else mentions them, and everything is
//! back with the switch.
//!
//! The switches are one value per process, so one test does all of it.

use reqwest::Client;
use serde_json::{json, Value};
use tiny_core::features;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

struct Crm {
    base: String,
    http: Client,
}

impl Crm {
    async fn get(&self, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).header("accept-language", "en").send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    async fn json(&self, path: &str) -> Value {
        serde_json::from_str(&self.get(path).await.1).unwrap()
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

const DEAL_PAGES: &[&str] = &["/deals", "/deals/new", "/deals/1/edit", "/api/v1/deals", "/api/v1/deals/1"];
const TICKET_PAGES: &[&str] =
    &["/tickets", "/tickets/1", "/inbox", "/settings/categories/new", "/api/v1/tickets", "/api/v1/ticket-categories"];
/// Pages that stay and speak of deals and tickets while they are in use.
const SHARED_PAGES: &[&str] = &["/", "/contacts", "/contacts/1", "/companies/1", "/settings", "/mailboxes", "/mailboxes/new"];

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

#[tokio::test]
async fn an_area_that_is_off_leaves_nothing_behind() {
    let path = std::env::temp_dir().join(format!("tiny-crm-areas-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    for sql in [
        "INSERT INTO companies (id, name) VALUES (1, 'Relaunch GmbH')",
        "INSERT INTO contacts (id, name, company_id) VALUES (1, 'Relaunch Rita', 1)",
        "INSERT INTO deals (id, title, contact_id, value_cents, currency, stage) VALUES (1, 'Relaunch offer', 1, 500000, 'EUR', 'lead')",
        "INSERT INTO tickets (id, subject, contact_id) VALUES (1, 'Relaunch question', 1)",
        "INSERT INTO mailboxes (id, name, address, imap_host, smtp_host) VALUES (1, 'Office', 'office@x.test', 'imap.invalid', 'smtp.invalid')",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool.clone(),
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let crm = Crm { base: format!("http://{addr}"), http: Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap() };

    for off in [&[][..], &["crm.deals"], &["crm.tickets"], &["crm.deals", "crm.tickets"]] {
        switch_off(off);
        let (deals, tickets) = (!off.contains(&"crm.deals"), !off.contains(&"crm.tickets"));

        // The paths themselves.
        for (pages, on, name) in [(DEAL_PAGES, deals, "Deals"), (TICKET_PAGES, tickets, "Tickets")] {
            for path in pages {
                let (status, body) = crm.get(path).await;
                assert_eq!(status, if on { 200 } else { 404 }, "{path} with {off:?} off");
                if !on && path.starts_with("/api/") {
                    assert!(body.contains("area-switched-off"), "{path}: {body}");
                } else if !on {
                    assert!(body.contains(&format!("“{name}” is switched off")) && body.contains("/admin/apps"), "{path}: {body}");
                }
            }
        }

        // The pages around them.
        for path in SHARED_PAGES {
            let (status, html) = crm.get(path).await;
            assert_eq!(status, 200, "{path} with {off:?} off");
            let text = shown(&html);
            if !deals {
                assert!(!text.contains("deal") && !text.contains("pipeline"), "{path} mentions deals: {text}");
            }
            if !tickets {
                // The sending mailboxes say why nothing is fetched.
                let text = text.replace("t use tickets", "");
                assert!(!text.contains("ticket") && !html.contains("/web/inbox"), "{path} mentions tickets: {text}");
            }
        }
        let home = crm.get("/").await.1;
        assert_eq!((home.contains("href=\"/deals\""), home.contains("href=\"/tickets\"")), (deals, tickets));

        // Search, commands and figures.
        let hits = crm.json("/api/v1/search?q=relaunch").await["hits"].to_string();
        assert_eq!((hits.contains("Relaunch offer"), hits.contains("Relaunch question")), (deals, tickets), "{hits}");
        assert!(hits.contains("Relaunch GmbH") && hits.contains("Relaunch Rita"));
        let commands = crm.json("/api/v1/commands?lang=en").await.to_string();
        assert_eq!((commands.contains("\"/deals"), commands.contains("\"/tickets")), (deals, tickets), "{commands}");
        assert!(commands.contains("\"/contacts/new\""));
        let stats = crm.json("/api/v1/stats").await;
        assert_eq!((stats["deals"] == 1, stats["tickets_open"] == 1, stats["contacts"] == 1), (deals, tickets, true), "{stats}");
        assert_eq!(crm.get("/api/v1/tags?scope=deal").await.0, if deals { 200 } else { 400 });
        assert_eq!(crm.get("/api/v1/tags?scope=ticket").await.0, if tickets { 200 } else { 400 });
        assert_eq!(crm.get("/api/v1/tags?scope=contact").await.0, 200);

        // Assistants aren't offered the tools and can't call them.
        let (hello, tools) = crm.mcp("tools/list", json!({})).await;
        assert_eq!((hello.contains("deals"), hello.contains("tickets")), (deals, tickets), "{hello}");
        for (name, on) in [("list_deals", deals), ("set_deal_tags", deals), ("list_tickets", tickets), ("list_contacts", true)] {
            assert_eq!(tools.contains(&format!("\"name\":\"{name}\"")), on, "{name} with {off:?} off");
        }
        for (words, on) in [(&["deal"][..], deals), (&["ticket", "inbox", "sender", "message"], tickets)] {
            let left =
                tools.split("\"name\":\"").skip(1).filter_map(|t| t.split('"').next()).filter(|t| words.iter().any(|w| t.contains(w)));
            assert!(on || left.clone().next().is_none(), "left over: {:?}", left.collect::<Vec<_>>());
        }
        let (_, call) = crm.mcp("tools/call", json!({"name": "list_deals", "arguments": {}})).await;
        assert_eq!(call.contains("Relaunch offer"), deals, "{call}");
        let (_, call) = crm.mcp("tools/call", json!({"name": "read_ticket", "arguments": {"ticket_id": 1}})).await;
        assert_eq!(call.contains("Relaunch question"), tickets, "{call}");

        // Nothing is fetched, by nobody.
        if !tickets {
            let r = crm.http.post(format!("{}/api/v1/mailboxes/1/fetch", crm.base)).send().await.unwrap();
            assert_eq!(r.status(), 400);
            assert!(r.text().await.unwrap().contains("mailbox-tickets-off"));
            let polled: Option<String> =
                sqlx::query_scalar("SELECT last_polled_at FROM mailboxes WHERE id = 1").fetch_one(&pool).await.unwrap();
            assert!(polled.is_none(), "the provider wasn't even asked");
        }
    }

    // An area goes with its app, whatever its own switch says.
    switch_off(&["crm"]);
    assert!(crm.get("/api/v1/deals").await.1.contains("app-switched-off"));

    switch_off(&[]);
    assert!(crm.get("/deals").await.1.contains("Relaunch offer"), "back again, with its data");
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
    assert!(all.len() > 80, "found {}", all.len());

    for area in features::areas_of("crm") {
        for prefix in area.paths {
            let own = |r: &&String| r.split(prefix).nth(1).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            assert!(
                all.iter().filter(own).any(|r| features::area_of_path("crm", r).is_some_and(|a| a.id == area.id)),
                "no route for {prefix}"
            );
        }
    }
    for route in &all {
        let area = features::area_of_path("crm", route).map(|a| a.id);
        if route.contains("deal") {
            assert_eq!(area, Some("crm.deals"), "{route}");
        } else if ["ticket", "inbox", "message", "categor"].iter().any(|w| route.contains(w)) {
            assert_eq!(area, Some("crm.tickets"), "{route}");
        }
    }
}
