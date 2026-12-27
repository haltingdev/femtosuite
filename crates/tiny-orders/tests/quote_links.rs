//! Quotes and the other apps (plan quotes.md, step 3): the deal they
//! come from and move on, the project made from them, the warning about
//! hours billed twice, search, command bar and MCP. tiny-crm is real;
//! tiny-auth, tiny-projects and tiny-time are small fakes.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use reqwest::Method;
use serde_json::{json, Value};
use tiny_crm_client::api::{CreateCompany, CreateContact, CreateDeal};
use tiny_crm_client::TinyCrmClient;

/// Writes quotes and invoices.
const OWNER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const MEMBER: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

fn bearer(headers: &HeaderMap) -> String {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string()
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let (id, caps) = match bearer(&headers).as_str() {
            OWNER => (2, vec!["orders.quotes.manage", "orders.invoices.issue"]),
            MEMBER => (4, vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": "member", "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    serve(axum::Router::new().route("/api/v1/session", get(session))).await
}

/// tiny-projects and tiny-time in one: what they answer, and what
/// tiny-projects was asked to create, by whom.
#[derive(Clone, Default)]
struct Apps {
    refuse: Arc<Mutex<Option<u16>>>,
    created: Arc<Mutex<Vec<(String, Value)>>>,
    /// Billable minutes on every project; `None`: tiny-time is down.
    minutes: Arc<Mutex<Option<i64>>>,
}

async fn fake_apps(apps: Apps) -> String {
    fn project(id: i64, input: &Value) -> Value {
        json!({"id": id, "name": input["name"], "description": input["description"], "status": "active", "created_at": ""})
    }
    async fn create(
        State(a): State<Apps>,
        headers: HeaderMap,
        axum::Json(input): axum::Json<Value>,
    ) -> Result<axum::Json<Value>, StatusCode> {
        if let Some(status) = *a.refuse.lock().unwrap() {
            return Err(StatusCode::from_u16(status).unwrap());
        }
        // Slow enough for a second click to arrive meanwhile.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let mut created = a.created.lock().unwrap();
        created.push((bearer(&headers), input.clone()));
        Ok(axum::Json(project(created.len() as i64, &input)))
    }
    async fn read(State(a): State<Apps>, axum::extract::Path(id): axum::extract::Path<i64>) -> axum::Json<Value> {
        axum::Json(project(id, &a.created.lock().unwrap()[id as usize - 1].1))
    }
    async fn hours(State(a): State<Apps>) -> Result<axum::Json<Value>, StatusCode> {
        let minutes = a.minutes.lock().unwrap().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
        Ok(axum::Json(json!({"minutes": minutes, "billable_minutes": minutes, "month_minutes": 0, "budget_minutes": null, "lines": []})))
    }
    let app = axum::Router::new()
        .route("/api/v1/projects", post(create))
        .route("/api/v1/projects/{id}", get(read))
        .route("/api/v1/hours", get(hours))
        .with_state(apps);
    serve(app).await
}

struct World {
    base: String,
    http: reqwest::Client,
    pool: sqlx::SqlitePool,
}

impl World {
    async fn call(&self, token: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}/api/v1{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn page(&self, path: &str) -> String {
        self.http.get(format!("{}{path}", self.base)).bearer_auth(OWNER).send().await.unwrap().text().await.unwrap()
    }

    /// Post a form; where it redirects to, or the page.
    async fn form(&self, path: &str, body: &str) -> String {
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(OWNER)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        match r.headers().get("location").map(|l| l.to_str().unwrap().to_string()) {
            Some(l) => l,
            None => r.text().await.unwrap(),
        }
    }

    /// A finalised quote for this deal: ten hours and a flat line.
    async fn open_quote(&self, company: i64, deal: i64) -> i64 {
        let (status, q) = self.call(OWNER, Method::POST, "/quotes", json!({"crm_company_id": company, "crm_deal_id": deal})).await;
        assert_eq!((status, q["crm_deal_id"].as_i64()), (200, Some(deal)), "{q}");
        let id = q["id"].as_i64().unwrap();
        let body = json!({"crm_company_id": company, "title": "Website relaunch", "currency": "EUR", "tax_case": "standard",
            "lines": [{"text": "Design", "quantity_milli": 10000, "unit": "h", "unit_price_cents": 9500, "tax": "19"},
                      {"text": "Hosting", "quantity_milli": 1000, "unit": "flat", "unit_price_cents": 1999, "tax": "19"}]});
        assert_eq!(self.call(OWNER, Method::PUT, &format!("/quotes/{id}"), body).await.0, 200);
        let (status, q) = self.call(OWNER, Method::POST, &format!("/quotes/{id}/finalise"), json!({})).await;
        assert_eq!(status, 200, "{q}");
        id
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
        let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "quotes-test", "version": "1"}}});
        let init = post(init, None).await.unwrap();
        assert!(init.status().is_success(), "initialize: {}", init.status());
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}});
        post(call, session).await.unwrap().text().await.unwrap()
    }
}

// One test: the apps' addresses are environment variables of the process.
#[tokio::test]
async fn quotes_reach_the_other_apps() {
    let dir = std::env::temp_dir().join(format!("tiny-orders-quote-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let settings = tiny_crm::mail::MailSettings::for_tests(dir.join("mail"));
    let (crm_addr, crm_server) =
        tiny_crm::spawn_ephemeral_with_auth(crm_pool, settings, tiny_auth_client::AuthClient::disabled()).await.unwrap();
    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let apps = Apps::default();
    let apps_url = fake_apps(apps.clone()).await;
    std::env::set_var("TINY_PROJECTS_URL", &apps_url);
    std::env::set_var("TINY_TIME_URL", &apps_url);

    let company = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap().id;
    let contact = crm
        .create_contact(&CreateContact {
            name: "Erika Kern".into(),
            company_id: Some(company),
            email: "erika@acme.test".into(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap()
        .id;
    let new_deal = |title: &str| CreateDeal {
        title: title.into(),
        contact_id: Some(contact),
        value_cents: 480_000,
        currency: "CHF".into(),
        stage: "lead".into(),
    };
    let deal = crm.create_deal(&new_deal("Relaunch Acme")).await.unwrap().id;
    let other_deal = crm.create_deal(&new_deal("Logo")).await.unwrap().id;

    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("orders.db").display()), tiny_orders::migrator()).await.unwrap();
    let seller = tiny_orders_api::Seller { name: "Tiny GmbH".into(), ..Default::default() };
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();
    let auth = fake_auth().await;
    let (addr, _orders) = tiny_orders::spawn_ephemeral_with_auth(
        pool.clone(),
        tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}")),
        tiny_auth_client::AuthClient::new(auth.clone(), auth),
    )
    .await
    .unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let w = World { base: format!("http://{addr}"), http, pool };

    // --- From a deal: title, currency, contact and company are filled in ---
    let page = w.page(&format!("/quotes/new?deal_id={deal}")).await;
    assert!(page.contains("value=\"Relaunch Acme\"") && page.contains("value=\"CHF\""), "{page}");
    assert!(page.contains(&format!("name=\"crm_deal_id\" value=\"{deal}\"")));
    assert!(page.contains(&format!("<option value=\"{company}\" selected>Acme GmbH")), "{page}");
    assert!(page.contains(&format!("<option value=\"{contact}\" selected>Erika Kern")), "{page}");
    let to = w.form("/quotes/new", &format!("crm_deal_id={deal}&crm_company_id={company}&crm_contact_id=&title=X&currency=EUR")).await;
    let from_form = to.trim_start_matches("/quotes/").to_string();
    let (_, q) = w.call(OWNER, Method::GET, &format!("/quotes/{from_form}"), json!({})).await;
    assert_eq!(q["crm_deal_id"], deal);
    w.call(OWNER, Method::DELETE, &format!("/quotes/{from_form}"), json!({})).await;
    assert!(w.page("/quotes/new?title=From%20the%20bar").await.contains("value=\"From the bar\""));

    // --- The deal follows the answer, only if asked to ---
    let stage = |id: i64| {
        let crm = crm.clone();
        async move { crm.list_deals_by_ids(&[id]).await.unwrap()[0].stage.clone() }
    };
    let quote = w.open_quote(company, deal).await;
    let (_, list) = w.call(OWNER, Method::GET, &format!("/quotes?crm_deal_id={deal}"), json!({})).await;
    assert_eq!(list.as_array().unwrap().iter().map(|q| q["id"].as_i64().unwrap()).collect::<Vec<_>>(), [quote]);
    let page = w.page(&format!("/quotes/{quote}")).await;
    assert!(page.contains(">Relaunch Acme</a>") && page.contains("name=\"update_deal\" value=\"1\" checked"), "{page}");
    assert!(page.contains(&format!("hx-get=\"/web/attachments?target=orders:quote:{quote}\"")));

    let answer = format!("/quotes/{quote}/answer");
    let (_, q) = w.call(OWNER, Method::POST, &answer, json!({"answer": "accepted"})).await;
    assert!(q["status"] == "accepted" && q.get("deal_updated").is_none(), "{q}");
    assert_eq!(stage(deal).await, "lead");
    w.call(OWNER, Method::DELETE, &answer, json!({})).await;
    let (_, q) = w.call(OWNER, Method::POST, &answer, json!({"answer": "declined", "update_deal": true})).await;
    assert!(q["status"] == "declined" && q.get("deal_updated").is_none(), "{q}");
    assert_eq!(stage(deal).await, "lead", "a declined quote leaves the deal as it is");
    w.call(OWNER, Method::DELETE, &answer, json!({})).await;
    let (_, q) = w.call(OWNER, Method::POST, &answer, json!({"answer": "accepted", "update_deal": true})).await;
    assert_eq!((q["deal_updated"].as_bool(), stage(deal).await.as_str()), (Some(true), "won"));

    // --- The project: once, as the person, with the hours as budget ---
    let project = format!("/quotes/{quote}/project");
    assert_eq!(w.call(MEMBER, Method::POST, &project, json!({})).await.0, 403);
    let open = w.open_quote(company, other_deal).await;
    let (status, e) = w.call(OWNER, Method::POST, &format!("/quotes/{open}/project"), json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-project-not-accepted")));
    for (refused, code) in [(403, "quote-project-forbidden"), (500, "quote-project-failed")] {
        *apps.refuse.lock().unwrap() = Some(refused);
        let (status, e) = w.call(OWNER, Method::POST, &project, json!({})).await;
        assert_eq!((status, e["code"].as_str()), (400, Some(code)));
    }
    *apps.refuse.lock().unwrap() = None;
    let (a, b) = tokio::join!(w.call(OWNER, Method::POST, &project, json!({})), w.call(OWNER, Method::POST, &project, json!({})));
    let (made, second) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!((made.0, made.1["project_id"].as_i64()), (200, Some(1)), "{}", made.1);
    assert_eq!((second.0, second.1["code"].as_str()), (400, Some("quote-has-project")));
    {
        let created = apps.created.lock().unwrap();
        assert_eq!(created.len(), 1, "two clicks, one project");
        let (token, input) = &created[0];
        assert_eq!(token, OWNER, "created as the person");
        assert_eq!((input["name"].as_str(), input["crm_company_id"].as_i64()), (Some("Website relaunch"), Some(company)));
        assert_eq!(input["budget_minutes"], 600);
    }

    // --- Hours on that project: warned before the invoice ---
    let shown = format!("/quotes/{quote}");
    *apps.minutes.lock().unwrap() = Some(90);
    let page = w.page(&shown).await;
    assert!(page.contains("1.5 billable hours are booked"), "{page}");
    assert!(page.contains("/projects/1\"><strong>Website relaunch</strong></a>"), "{page}");
    *apps.minutes.lock().unwrap() = None;
    assert!(
        w.page(&shown).await.contains("tiny-time can&#x27;t be reached") || w.page(&shown).await.contains("tiny-time can't be reached")
    );
    *apps.minutes.lock().unwrap() = Some(0);
    let page = w.page(&shown).await;
    assert!(!page.contains("billable hours are booked") && !page.contains("tiny-time can"), "nothing booked, nothing said");
    assert!(page.contains(&format!("/web/quotes/{quote}/invoice")));

    // A new version keeps the deal and the project.
    w.call(OWNER, Method::DELETE, &answer, json!({})).await;
    let (_, next) = w.call(OWNER, Method::POST, &format!("/quotes/{quote}/new-version"), json!({})).await;
    assert_eq!((next["crm_deal_id"].as_i64(), next["project_id"].as_i64()), (Some(deal), Some(1)), "{next}");

    // --- Search and command bar ---
    let hits = |q: &'static str| {
        let w = &w;
        async move {
            let (_, r) = w.call(MEMBER, Method::GET, &format!("/search?q={q}"), json!({})).await;
            r["hits"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|h| h["kind"] == "quote")
                .map(|h| h["path"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        }
    };
    let next_id = next["id"].as_i64().unwrap();
    let mut found = hits("relaunch").await;
    found.sort();
    let mut expected = vec![format!("/quotes/{quote}"), format!("/quotes/{open}"), format!("/quotes/{next_id}")];
    expected.sort();
    assert_eq!(found, expected);
    let (_, q) = w.call(OWNER, Method::GET, &format!("/quotes/{open}"), json!({})).await;
    assert!(q["number"].as_str().unwrap().ends_with("-0002"));
    assert_eq!(hits("0002").await, [format!("/quotes/{open}")]);
    w.call(OWNER, Method::DELETE, &format!("/quotes/{next_id}"), json!({})).await;
    assert_eq!(hits("relaunch").await.len(), 2, "a deleted draft is gone from the search");
    for (token, may_write) in [(OWNER, true), (MEMBER, false)] {
        let commands = w.call(token, Method::GET, "/commands", json!({})).await.1.to_string();
        assert!(commands.contains("\"go.quotes\"") && commands.contains("\"quote.new\"") == may_write, "{commands}");
    }

    // --- MCP: read and prepare; all or nothing ---
    let count = || async { sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM quotes").fetch_one(&w.pool).await.unwrap() };
    let before = count().await;
    let line = |unit: &str| json!([{"text": "Concept", "quantity_milli": 2000, "unit": unit, "unit_price_cents": 10000, "tax": "19"}]);
    let input = |unit: &str| json!({"crm_company_id": company, "crm_deal_id": deal, "title": "By assistant", "lines": line(unit)});
    assert!(w.mcp(MEMBER, "create_quote_draft", input("h")).await.contains("orders.quotes.manage"));
    assert!(w.mcp(OWNER, "create_quote_draft", input("parsec")).await.contains("error"));
    assert_eq!(count().await, before, "a refused draft leaves nothing behind");
    let made = w.mcp(OWNER, "create_quote_draft", input("h")).await;
    assert!(made.contains("23800") && made.contains("draft"), "{made}");
    assert_eq!(count().await, before + 1);
    assert!(w.mcp(MEMBER, "list_quotes", json!({"status": "draft"})).await.contains("By assistant"));
    assert!(w.mcp(MEMBER, "get_quote", json!({"quote_id": quote})).await.contains("Hosting"));

    // --- The org doesn't use deals (ADR 97): the link rests, unmentioned ---
    let areas = |off: &[&str]| tiny_core::org::OrgDefaults::default().with_switched_off(off.iter().map(|a| a.to_string()).collect());
    tiny_core::org::set(Some(areas(&["crm.deals"])));
    let page = w.page(&format!("/quotes/{open}")).await;
    assert!(page.contains("Acme GmbH") && !page.contains("update_deal") && !page.contains("/deals/"), "{page}");
    let to = w.form(&format!("/web/quotes/{open}/answer"), "answer=accepted&answered_on=&note=&update_deal=1").await;
    assert_eq!(to, format!("/quotes/{open}?notice=accepted"), "not a failure");
    w.call(OWNER, Method::DELETE, &format!("/quotes/{open}/answer"), json!({})).await;
    tiny_core::org::set(Some(areas(&[])));
    assert!(w.page(&format!("/quotes/{open}")).await.contains("/deals/"));

    // --- tiny-crm down: the answer counts, and the page says so ---
    crm_server.abort();
    let _ = crm_server.await;
    let to = w.form(&format!("/web/quotes/{open}/answer"), "answer=accepted&answered_on=&note=&update_deal=1").await;
    assert_eq!(to, format!("/quotes/{open}?notice=accepted&deal=failed"));
    let page = w.page(&to).await;
    assert!(page.contains("Recorded as accepted.") && page.contains("The deal was not changed"), "{page}");
    let _ = std::fs::remove_dir_all(&dir);
}
