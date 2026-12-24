//! Fields for sorting and deciding (plan crm-fields.md): ticket category,
//! priority and history, company and contact tags, the primary contact,
//! and the settings page — over REST and the web forms.

use serde_json::{json, Value};
use tiny_crm::orders::OrdersLink;
use tiny_crm::projects::ProjectsLink;

struct Env {
    url: String,
    http: reqwest::Client,
    pool: sqlx::SqlitePool,
    db: std::path::PathBuf,
}

async fn env(tag: &str) -> Env {
    let db = std::env::temp_dir().join(format!("tiny-crm-fields-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _h) =
        tiny_crm::spawn_ephemeral(pool.clone(), ProjectsLink::new("http://127.0.0.1:1"), OrdersLink::new("http://127.0.0.1:1"))
            .await
            .unwrap();
    // No redirects: the web forms answer 303, which the tests check.
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    Env { url: format!("http://{addr}"), http, pool, db }
}

impl Env {
    async fn send(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = self.http.request(method, format!("{}/api/v1{path}", self.url));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.unwrap();
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.send(reqwest::Method::GET, path, None).await;
        assert_eq!(status, 200, "GET {path}: {body}");
        body
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    async fn put(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::PUT, path, Some(body)).await
    }

    async fn page(&self, path: &str) -> String {
        let resp = self.http.get(format!("{}{path}", self.url)).header("accept-language", "en").send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 200, "GET {path}");
        resp.text().await.unwrap()
    }

    async fn form(&self, path: &str, fields: &[(&str, &str)]) -> u16 {
        let resp = form_post(&self.http, format!("{}{path}", self.url), fields).send().await.unwrap();
        resp.status().as_u16()
    }

    async fn search_kinds(&self, q: &str) -> Vec<(String, i64)> {
        let r = self.get(&format!("/search?q={q}")).await;
        r["hits"].as_array().unwrap().iter().map(|h| (h["kind"].as_str().unwrap().to_string(), h["id"].as_i64().unwrap())).collect()
    }
}

/// `application/x-www-form-urlencoded` without the reqwest feature.
fn encode(fields: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                b' ' => "+".to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    fields.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

fn form_post(http: &reqwest::Client, url: String, fields: &[(&str, &str)]) -> reqwest::RequestBuilder {
    http.post(url).header("content-type", "application/x-www-form-urlencoded").header("accept-language", "en").body(encode(fields))
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.db);
    }
}

#[tokio::test]
async fn ticket_category_priority_and_history() {
    let e = env("tickets").await;
    let (s, billing) = e.post("/ticket-categories", json!({"name": "Billing"})).await;
    assert_eq!(s, 200, "{billing}");
    let (_, tech) = e.post("/ticket-categories", json!({"name": "Technical"})).await;
    let (s, _) = e.post("/ticket-categories", json!({"name": "billing"})).await;
    assert_eq!(s, 409, "names are unique ignoring case");

    // Set at creation: both go into the history.
    let (s, t) = e.post("/tickets", json!({"subject": "Invoice wrong", "priority": "high", "category_id": billing["id"]})).await;
    assert_eq!(s, 200, "{t}");
    let id = t["id"].as_i64().unwrap();
    assert_eq!(t["priority"], "high");

    // A plain ticket is normal, without history.
    let (_, plain) = e.post("/tickets", json!({"subject": "Hello"})).await;
    assert_eq!(plain["priority"], "normal");
    assert!(e.get(&format!("/tickets/{}/events", plain["id"])).await.as_array().unwrap().is_empty());

    let (s, body) = e.post(&format!("/tickets/{id}/priority"), json!({"priority": "asap"})).await;
    assert_eq!(s, 400, "{body}");
    let (s, t) = e.post(&format!("/tickets/{id}/priority"), json!({"priority": "urgent"})).await;
    assert_eq!((s, t["priority"].as_str()), (200, Some("urgent")));
    // The same value again records nothing.
    e.post(&format!("/tickets/{id}/priority"), json!({"priority": "urgent"})).await;
    let (_, t) = e.post(&format!("/tickets/{id}/category"), json!({"category_id": tech["id"]})).await;
    assert_eq!(t["category_name"], "Technical");
    e.post(&format!("/tickets/{id}/status"), json!({"status": "closed"})).await;
    let (_, t) = e.post(&format!("/tickets/{id}/category"), json!({"category_id": null})).await;
    assert!(t["category_id"].is_null());

    let events = e.get(&format!("/tickets/{id}/events")).await;
    let seen: Vec<(String, String, String)> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["field"].as_str().unwrap().into(), e["old_value"].as_str().unwrap().into(), e["new_value"].as_str().unwrap().into()))
        .collect();
    let (b, t) = (billing["id"].to_string(), tech["id"].to_string());
    let want: Vec<(String, String, String)> = [
        ("priority", "normal", "high"),
        ("category", "", b.as_str()),
        ("priority", "high", "urgent"),
        ("category", b.as_str(), t.as_str()),
        ("status", "open", "closed"),
        ("category", t.as_str(), ""),
    ]
    .iter()
    .map(|(f, o, n)| (f.to_string(), o.to_string(), n.to_string()))
    .collect();
    assert_eq!(seen, want);

    // Filters.
    let urgent = e.get("/tickets?priority=urgent").await;
    assert_eq!(urgent.as_array().unwrap().len(), 1);
    e.post(&format!("/tickets/{}/category", plain["id"]), json!({"category_id": billing["id"]})).await;
    let in_billing = e.get(&format!("/tickets?category_id={}", billing["id"])).await;
    assert_eq!(in_billing[0]["id"], plain["id"]);

    // An archived category stays on its tickets but can't be picked.
    let (s, _) = e.put(&format!("/ticket-categories/{}", billing["id"]), json!({"name": "Billing", "archived": true})).await;
    assert_eq!(s, 200);
    let (s, body) = e.post("/tickets", json!({"subject": "x", "category_id": billing["id"]})).await;
    assert_eq!(s, 400, "{body}");
    assert_eq!(e.get("/ticket-categories").await.as_array().unwrap().len(), 1);
    assert_eq!(e.get("/ticket-categories?archived=true").await.as_array().unwrap().len(), 2);

    // The pages show it.
    let detail = e.page(&format!("/tickets/{id}")).await;
    assert!(detail.contains("History") && detail.contains("Urgent") && detail.contains("Technical"), "{detail}");
    let list = e.page("/tickets?priority=urgent").await;
    assert!(list.contains("Invoice wrong") && !list.contains("Hello"));
}

#[tokio::test]
async fn ticket_web_form_sets_priority_and_category() {
    let e = env("ticket-form").await;
    let (_, cat) = e.post("/ticket-categories", json!({"name": "Order"})).await;
    let cat_id = cat["id"].to_string();
    assert_eq!(
        e.form("/tickets/new", &[("subject", "Where is my parcel"), ("priority", "high"), ("category_id", &cat_id), ("next", "/tickets")])
            .await,
        303
    );
    let tickets = e.get("/tickets").await;
    let t = &tickets[0];
    assert_eq!((t["priority"].as_str(), t["category_name"].as_str()), (Some("high"), Some("Order")));
    let id = t["id"].as_i64().unwrap();

    // Editing keeps the subject flow and logs the changes.
    assert_eq!(
        e.form(
            &format!("/tickets/{id}/edit"),
            &[("subject", "Where is my parcel"), ("priority", "low"), ("category_id", ""), ("next", "/tickets")]
        )
        .await,
        303
    );
    let t = e.get(&format!("/tickets/{id}")).await;
    assert_eq!((t["priority"].as_str(), t["category_id"].is_null()), (Some("low"), true));
    assert_eq!(e.get(&format!("/tickets/{id}/events")).await.as_array().unwrap().len(), 4);

    // A bad priority shows the form again.
    let resp = form_post(&e.http, format!("{}/tickets/new", e.url), &[("subject", "x"), ("priority", "soon")]).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert!(resp.text().await.unwrap().contains("Priority must be one of"));
}

#[tokio::test]
async fn company_and_contact_tags() {
    let e = env("tags").await;
    let (_, school) = e.post("/companies", json!({"name": "Grundschule Am Park"})).await;
    let (_, office) = e.post("/companies", json!({"name": "Bezirksamt Mitte"})).await;
    let (s, c) = e.put(&format!("/companies/{}/tags", school["id"]), json!({"tags": ["Schule", " öffentliche  Stelle ", "schule"]})).await;
    assert_eq!(s, 200, "{c}");
    assert_eq!(c["tags"], json!(["öffentliche Stelle", "Schule"]), "trimmed, de-duplicated, sorted");
    // The second company reuses the tag whatever the case.
    let (_, c) = e.put(&format!("/companies/{}/tags", office["id"]), json!({"tags": ["ÖFFENTLICHE STELLE"]})).await;
    assert_eq!(c["tags"], json!(["öffentliche Stelle"]));
    let tags = e.get("/tags?scope=company").await;
    assert_eq!(tags.as_array().unwrap().len(), 2);
    let public = tags.as_array().unwrap().iter().find(|t| t["name"] == "öffentliche Stelle").unwrap().clone();
    assert_eq!(public["uses"], 2);

    let (s, body) = e.put(&format!("/companies/{}/tags", school["id"]), json!({"tags": ["a,b"]})).await;
    assert_eq!(s, 400, "{body}");

    // Filter and search by tag.
    let only = e.get("/companies?tag=schule").await;
    assert_eq!(only.as_array().unwrap().len(), 1);
    assert_eq!(e.search_kinds("Schule").await.iter().filter(|(k, _)| k == "company").count(), 1);

    // Contact tags are their own set.
    let (_, anna) = e.post("/contacts", json!({"name": "Anna", "email": "anna@example.org", "company_id": school["id"]})).await;
    let (_, c) = e.put(&format!("/contacts/{}/tags", anna["id"]), json!({"tags": ["Elternbeirat"]})).await;
    assert_eq!(c["tags"], json!(["Elternbeirat"]));
    assert_eq!(e.get("/tags?scope=contact").await.as_array().unwrap().len(), 1);
    assert_eq!(e.get("/contacts?tag=elternbeirat").await[0]["name"], "Anna");
    assert!(e.search_kinds("Elternbeirat").await.contains(&("contact".into(), anna["id"].as_i64().unwrap())));

    // Rename follows into search; merge moves the records; delete drops it.
    let school_tag = tags.as_array().unwrap().iter().find(|t| t["name"] == "Schule").unwrap().clone();
    let (s, _) = e.put(&format!("/tags/{}", school_tag["id"]), json!({"name": "Öffentliche Stelle"})).await;
    assert_eq!(s, 409, "a taken name asks for a merge");
    let (s, _) = e.put(&format!("/tags/{}", school_tag["id"]), json!({"name": "Grundschule"})).await;
    assert_eq!(s, 200);
    assert!(e.search_kinds("Grundschule").await.iter().any(|(k, id)| k == "company" && *id == school["id"].as_i64().unwrap()));
    let (s, _) = e.post(&format!("/tags/{}/merge", school_tag["id"]), json!({"into": public["id"]})).await;
    assert_eq!(s, 204);
    assert_eq!(e.get("/tags?scope=company").await.as_array().unwrap().len(), 1);
    assert_eq!(e.get(&format!("/companies/{}", school["id"])).await["tags"], json!(["öffentliche Stelle"]));
    let (s, _) = e.send(reqwest::Method::DELETE, &format!("/tags/{}", public["id"]), None).await;
    assert_eq!(s, 204);
    assert_eq!(e.get(&format!("/companies/{}", office["id"])).await["tags"], json!([]));
    let body: String = sqlx::query_scalar("SELECT body FROM search_index WHERE kind = 'company' AND record_id = ?")
        .bind(office["id"].as_i64().unwrap())
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert!(!body.contains("Stelle"), "search body after delete: {body:?}");

    // Deleting a company takes its links along.
    sqlx::query("DELETE FROM companies WHERE id = ?").bind(school["id"].as_i64().unwrap()).execute(&e.pool).await.unwrap();
    let links: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM company_tags").fetch_one(&e.pool).await.unwrap();
    assert_eq!(links, 0);
}

#[tokio::test]
async fn tags_through_the_web_forms() {
    let e = env("tag-forms").await;
    assert_eq!(
        e.form("/companies/new", &[("name", "Kita Sonnenschein"), ("tags", "Kita, Träger: Verein"), ("next", "/companies")]).await,
        303
    );
    let companies = e.get("/companies").await;
    assert_eq!(companies[0]["tags"], json!(["Kita", "Träger: Verein"]));
    let page = e.page("/companies").await;
    assert!(page.contains("Kita Sonnenschein") && page.contains("/companies?tag=Kita"));
    let filtered = e.page("/companies?tag=kita").await;
    assert!(filtered.contains("Only entries tagged"));

    assert_eq!(e.form("/contacts/new", &[("name", "Ben"), ("tags", "Leitung"), ("next", "/contacts")]).await, 303);
    let contact_id = e.get("/contacts").await[0]["id"].as_i64().unwrap();
    // Editing with an empty field clears the tags.
    assert_eq!(e.form(&format!("/contacts/{contact_id}/edit"), &[("name", "Ben"), ("tags", ""), ("next", "/contacts")]).await, 303);
    assert_eq!(e.get(&format!("/contacts/{contact_id}")).await["tags"], json!([]));

    // Too many tags: the form comes back with the message.
    let many = (0..21).map(|i| format!("t{i}")).collect::<Vec<_>>().join(",");
    let resp = form_post(&e.http, format!("{}/companies/new", e.url), &[("name", "X"), ("tags", many.as_str())]).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    assert!(resp.text().await.unwrap().contains("At most 20 tags"));
}

#[tokio::test]
async fn ticket_and_deal_tags() {
    let e = env("work-tags").await;
    let ids = |v: &Value| v.as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect::<Vec<_>>();
    // A company tag, to see that the ids of the two tag tables never meet.
    let (_, acme) = e.post("/companies", json!({"name": "Acme"})).await;
    e.put(&format!("/companies/{}/tags", acme["id"]), json!({"tags": ["Hardware"]})).await;
    let company_tag = e.get("/tags?scope=company").await[0].clone();

    let (_, printer) = e.post("/tickets", json!({"subject": "Printer"})).await;
    let (_, invoice) = e.post("/tickets", json!({"subject": "Invoice"})).await;
    assert_eq!(printer["tags"], json!([]));
    let (s, t) = e.put(&format!("/tickets/{}/tags", printer["id"]), json!({"tags": ["Vor Ort", " hardware ", "HARDWARE"]})).await;
    assert_eq!(s, 200, "{t}");
    assert_eq!(t["tags"], json!(["hardware", "Vor Ort"]), "trimmed, de-duplicated, sorted");
    let (_, t) = e.put(&format!("/tickets/{}/tags", invoice["id"]), json!({"tags": ["Hardware"]})).await;
    assert_eq!(t["tags"], json!(["hardware"]), "reuses the ticket tag, not the company's");
    let (s, body) = e.put(&format!("/tickets/{}/tags", invoice["id"]), json!({"tags": ["a,b"]})).await;
    assert_eq!(s, 400, "{body}");
    assert_eq!(e.put("/tickets/999/tags", json!({"tags": ["x"]})).await.0, 404);
    // Not part of the ticket's history.
    assert_eq!(e.get(&format!("/tickets/{}/events", printer["id"])).await, json!([]));

    let (_, renewal) = e.post("/deals", json!({"title": "Renewal"})).await;
    let (_, other) = e.post("/deals", json!({"title": "Other"})).await;
    let (s, d) = e.put(&format!("/deals/{}/tags", renewal["id"]), json!({"tags": ["Rahmenvertrag"]})).await;
    assert_eq!((s, d["tags"].clone()), (200, json!(["Rahmenvertrag"])));
    assert_eq!(e.put("/deals/999/tags", json!({"tags": ["x"]})).await.0, 404);

    // Lists carry and filter by tags, together with the other filters.
    assert_eq!(e.get("/tickets?tag=Hardware").await.as_array().unwrap().len(), 2);
    let on_site = e.get("/tickets?tag=vor%20ort&status=open&mailbox=none").await;
    assert_eq!((ids(&on_site), on_site[0]["tags"].clone()), (vec![printer["id"].as_i64().unwrap()], json!(["hardware", "Vor Ort"])));
    assert_eq!(e.get("/tickets?tag=vor%20ort&status=closed").await, json!([]));
    assert_eq!(e.get("/tickets?tag=unknown").await, json!([]));
    assert_eq!(e.get("/tickets?tag=").await.as_array().unwrap().len(), 2, "an empty tag filters nothing");
    assert_eq!(ids(&e.get("/deals?tag=rahmenvertrag").await), vec![renewal["id"].as_i64().unwrap()]);
    assert_eq!(e.get(&format!("/deals?tag=rahmenvertrag&ids={}", other["id"])).await, json!([]));
    assert_eq!(e.get(&format!("/deals?ids={}", renewal["id"])).await[0]["tags"], json!(["Rahmenvertrag"]));

    // Search finds both by tag, also after the ticket's subject changed.
    let ticket_hit = ("ticket".to_string(), printer["id"].as_i64().unwrap());
    let (s, _) = e.put(&format!("/tickets/{}", printer["id"]), json!({"subject": "Printer, 2nd floor", "contact_id": null})).await;
    assert_eq!(s, 200);
    assert!(e.search_kinds("Ort").await.contains(&ticket_hit));
    assert!(e.search_kinds("Rahmenvertrag").await.contains(&("deal".into(), renewal["id"].as_i64().unwrap())));

    // Rename, merge and delete reach the right table.
    let tags = e.get("/tags?scope=ticket").await;
    let tag = |name: &str| tags.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap().clone();
    let (hardware, on_site) = (tag("hardware"), tag("Vor Ort"));
    assert_eq!((hardware["uses"].as_i64(), on_site["uses"].as_i64()), (Some(2), Some(1)));
    assert_ne!(hardware["id"], company_tag["id"]);
    let deal_tag = e.get("/tags?scope=deal").await[0].clone();
    let (s, _) = e.put(&format!("/tags/{}", deal_tag["id"]), json!({"name": "Framework"})).await;
    assert_eq!(s, 200);
    assert!(e.search_kinds("Framework").await.iter().any(|(k, _)| k == "deal"));
    assert_eq!(e.put(&format!("/tags/{}", on_site["id"]), json!({"name": "Hardware"})).await.0, 409);
    for into in [&deal_tag, &company_tag] {
        assert_eq!(e.post(&format!("/tags/{}/merge", hardware["id"]), json!({"into": into["id"]})).await.0, 400, "another kind");
    }
    assert_eq!(e.post(&format!("/tags/{}/merge", on_site["id"]), json!({"into": hardware["id"]})).await.0, 204);
    assert_eq!(e.get(&format!("/tickets/{}", printer["id"])).await["tags"], json!(["hardware"]));
    assert!(!e.search_kinds("Ort").await.contains(&ticket_hit));
    assert_eq!(e.send(reqwest::Method::DELETE, &format!("/tags/{}", hardware["id"]), None).await.0, 204);
    assert_eq!(e.get(&format!("/tickets/{}", invoice["id"])).await["tags"], json!([]));
    assert_eq!(e.get(&format!("/companies/{}", acme["id"])).await["tags"], json!(["Hardware"]), "the company's stays");

    // Deleting the records takes the links along.
    e.put(&format!("/tickets/{}/tags", printer["id"]), json!({"tags": ["Last"]})).await;
    assert_eq!(e.form(&format!("/web/tickets/{}/delete", printer["id"]), &[]).await, 303);
    assert_eq!(e.form(&format!("/web/deals/{}/delete", renewal["id"]), &[]).await, 303);
    let links: i64 = sqlx::query_scalar("SELECT (SELECT COUNT(*) FROM ticket_tags) + (SELECT COUNT(*) FROM deal_tags)")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(links, 0);
    assert!(e.search_kinds("Last").await.is_empty() && e.search_kinds("Framework").await.is_empty());
}

#[tokio::test]
async fn ticket_and_deal_tags_through_the_web_forms() {
    let e = env("work-tag-forms").await;
    // No picker while there is nothing to pick.
    assert!(!e.page("/tickets").await.contains("filter-tag"));
    assert_eq!(e.form("/tickets/new", &[("subject", "Printer"), ("tags", "Vor Ort, Drucker"), ("next", "/tickets")]).await, 303);
    assert_eq!(e.form("/tickets/new", &[("subject", "Invoice"), ("next", "/tickets")]).await, 303);
    let tickets = e.get("/tickets").await;
    let printer = tickets.as_array().unwrap().iter().find(|t| t["subject"] == "Printer").unwrap();
    assert_eq!(printer["tags"], json!(["Drucker", "Vor Ort"]));
    let list = e.page("/tickets?tag=vor+ort&priority=normal").await;
    assert!(list.contains("Printer") && !list.contains("Invoice"));
    assert!(list.contains(r#"<option value="Vor Ort" selected>"#) && list.contains(r#"href="/tickets?tag=Vor%20Ort""#), "{list}");
    assert!(e.page("/tickets?tag=gone").await.contains("No ticket matches this filter"));
    let detail = e.page(&format!("/tickets/{}", printer["id"])).await;
    assert!(detail.contains(r#"href="/tickets?tag=Drucker""#));
    let edit = format!("/tickets/{}/edit", printer["id"]);
    let form = e.page(&edit).await;
    assert!(form.contains(r#"value="Drucker, Vor Ort""#) && form.contains("In use: Drucker, Vor Ort"));

    // A bad tag: the form comes back with what was typed, nothing saved.
    let long = "x".repeat(41);
    let resp = form_post(&e.http, format!("{}{edit}", e.url), &[("subject", "New subject"), ("tags", &long)]).send().await.unwrap();
    let text = resp.text().await.unwrap();
    assert!(text.contains(&long) && text.contains("New subject"));
    let t = e.get(&format!("/tickets/{}", printer["id"])).await;
    assert_eq!((t["subject"].as_str(), t["tags"].clone()), (Some("Printer"), json!(["Drucker", "Vor Ort"])));
    assert_eq!(e.form(&edit, &[("subject", "Printer"), ("tags", "")]).await, 303);
    assert_eq!(e.get(&format!("/tickets/{}", printer["id"])).await["tags"], json!([]));

    let (_, acme) = e.post("/companies", json!({"name": "Acme"})).await;
    let (_, anna) = e.post("/contacts", json!({"name": "Anna", "company_id": acme["id"]})).await;
    let contact = anna["id"].to_string();
    let deal = [("title", "Renewal"), ("contact_id", &contact), ("stage", "lead"), ("tags", "Vertrag"), ("next", "/deals")];
    assert_eq!(e.form("/deals/new", &deal).await, 303);
    assert_eq!(e.form("/deals/new", &[("title", "Other"), ("stage", "lead")]).await, 303);
    let page = e.page("/deals?tag=vertrag").await;
    assert!(page.contains("Renewal") && !page.contains("Other") && page.contains("Only entries tagged"));
    assert!(e.page("/deals?tag=gone").await.contains("No deal matches this filter"));
    assert!(e.page(&format!("/companies/{}", acme["id"])).await.contains(r#"href="/deals?tag=Vertrag""#));
    let id = e.get("/deals?tag=vertrag").await[0]["id"].as_i64().unwrap();
    let edit = format!("/deals/{id}/edit");
    assert!(e.page(&edit).await.contains(r#"value="Vertrag""#));
    let resp = form_post(&e.http, format!("{}{edit}", e.url), &[("title", "R"), ("stage", "won"), ("tags", &long)]).send().await.unwrap();
    let text = resp.text().await.unwrap();
    assert!(text.contains(&long) && text.contains(r#"<option value="won" selected>"#));
    assert_eq!(e.form(&edit, &[("title", "Renewal"), ("stage", "won"), ("tags", "Vertrag, 2027")]).await, 303);
    assert_eq!(e.get(&format!("/deals?ids={id}")).await[0]["tags"], json!(["2027", "Vertrag"]));

    let settings = e.page("/settings").await;
    assert!(settings.contains("Ticket tags") && settings.contains("Deal tags"));
    let tag = e.get("/tags?scope=deal").await[0]["id"].as_i64().unwrap();
    assert!(e.page(&format!("/settings/tags/{tag}/edit")).await.contains(">Vertrag<"), "merges into a deal tag");
    assert_eq!(e.form(&format!("/settings/tags/{tag}/edit"), &[("name", "Jahr 2027")]).await, 303);
    assert_eq!(e.form(&format!("/web/settings/tags/{tag}/delete"), &[]).await, 303);
    assert_eq!(e.get(&format!("/deals?ids={id}")).await[0]["tags"], json!(["Vertrag"]));
}

#[tokio::test]
async fn primary_contact_belongs_to_the_company() {
    let e = env("primary").await;
    let (_, acme) = e.post("/companies", json!({"name": "Acme"})).await;
    let (_, other) = e.post("/companies", json!({"name": "Other"})).await;
    let (_, anna) = e.post("/contacts", json!({"name": "Anna", "company_id": acme["id"]})).await;
    let (_, bob) = e.post("/contacts", json!({"name": "Bob", "company_id": other["id"]})).await;

    let (s, body) = e.put(&format!("/companies/{}", acme["id"]), json!({"name": "Acme", "primary_contact_id": bob["id"]})).await;
    assert_eq!(s, 400, "{body}");
    let (s, c) = e.put(&format!("/companies/{}", acme["id"]), json!({"name": "Acme", "primary_contact_id": anna["id"]})).await;
    assert_eq!((s, c["primary_contact_id"].clone()), (200, anna["id"].clone()));

    // The edit form offers only the company's own contacts.
    let form = e.page(&format!("/companies/{}/edit", acme["id"])).await;
    assert!(form.contains("Primary contact") && form.contains(">Anna<") && !form.contains(">Bob<"));

    // Anna moves on: she is no longer Acme's primary contact.
    let (s, _) = e
        .put(
            &format!("/contacts/{}", anna["id"]),
            json!({"name": "Anna", "company_id": other["id"], "email": "", "phone": "", "notes": ""}),
        )
        .await;
    assert_eq!(s, 200);
    assert!(e.get(&format!("/companies/{}", acme["id"])).await["primary_contact_id"].is_null());
}

#[tokio::test]
async fn settings_page_manages_categories_and_tags() {
    let e = env("settings").await;
    assert_eq!(e.form("/settings/categories/new", &[("name", "Billing")]).await, 303);
    assert_eq!(e.form("/settings/categories/new", &[("name", "Technical")]).await, 303);
    let cats = e.get("/ticket-categories").await;
    let (billing, tech) = (cats[0]["id"].as_i64().unwrap(), cats[1]["id"].as_i64().unwrap());
    // Move "Technical" up: it comes first in the picker.
    assert_eq!(e.form(&format!("/web/settings/categories/{tech}/move"), &[("step", "-1")]).await, 303);
    assert_eq!(e.get("/ticket-categories").await[0]["name"], "Technical");
    // Archive "Billing".
    assert_eq!(e.form(&format!("/settings/categories/{billing}/edit"), &[("name", "Billing"), ("archived", "1")]).await, 303);
    assert_eq!(e.get("/ticket-categories").await.as_array().unwrap().len(), 1);

    let (_, co) = e.post("/companies", json!({"name": "Acme"})).await;
    e.put(&format!("/companies/{}/tags", co["id"]), json!({"tags": ["Firma", "Kunde"]})).await;
    let page = e.page("/settings").await;
    assert!(page.contains("Ticket categories") && page.contains("Company tags") && page.contains("Kunde") && page.contains("archived"));

    let tags = e.get("/tags?scope=company").await;
    let id_of = |name: &str| tags.as_array().unwrap().iter().find(|t| t["name"] == name).unwrap()["id"].as_i64().unwrap();
    let (firma, kunde) = (id_of("Firma"), id_of("Kunde"));
    let edit = e.page(&format!("/settings/tags/{firma}/edit")).await;
    assert!(edit.contains("Merge into") && edit.contains(">Kunde<"));
    assert_eq!(e.form(&format!("/settings/tags/{firma}/edit"), &[("name", "Unternehmen")]).await, 303);
    assert_eq!(e.form(&format!("/web/settings/tags/{firma}/merge"), &[("into", &kunde.to_string())]).await, 303);
    assert_eq!(e.get(&format!("/companies/{}", co["id"])).await["tags"], json!(["Kunde"]));
    assert_eq!(e.form(&format!("/web/settings/tags/{kunde}/delete"), &[]).await, 303);
    assert!(e.get("/tags?scope=company").await.as_array().unwrap().is_empty());
}

// ---- Follow-ups (backlog, ADR 49) ----

#[tokio::test]
async fn tickets_sort_by_priority() {
    let e = env("sort").await;
    let (_, anna) = e.post("/contacts", json!({"name": "Anna"})).await;
    let mut ids = Vec::new();
    for (subject, priority) in [("Low one", "low"), ("Urgent one", "urgent"), ("Normal one", "normal"), ("High one", "high")] {
        let (s, t) = e.post("/tickets", json!({"subject": subject, "contact_id": anna["id"], "priority": priority})).await;
        assert_eq!(s, 200, "{t}");
        ids.push(t["id"].as_i64().unwrap());
    }
    let order = |v: Value| v.as_array().unwrap().iter().map(|t| t["id"].as_i64().unwrap()).collect::<Vec<_>>();
    // Newest first by default; urgent first, then high, normal, low on request.
    assert_eq!(order(e.get("/tickets").await), vec![ids[3], ids[2], ids[1], ids[0]]);
    assert_eq!(order(e.get("/tickets?sort=priority").await), vec![ids[1], ids[3], ids[2], ids[0]]);
    let (s, body) = e.send(reqwest::Method::GET, "/tickets?sort=oldest", None).await;
    assert_eq!(s, 400, "{body}");

    // The list page: the picker keeps the choice, the rows follow it.
    let page = e.page("/tickets?sort=priority").await;
    assert!(page.contains(r#"<option value="priority" selected>"#), "sort picker");
    let at = |s: &str| page.find(s).unwrap();
    assert!(at("Urgent one") < at("High one") && at("High one") < at("Normal one") && at("Normal one") < at("Low one"));
}

#[tokio::test]
async fn status_click_refreshes_the_history() {
    let e = env("history-oob").await;
    let (_, t) = e.post("/tickets", json!({"subject": "Printer"})).await;
    let resp = form_post(&e.http, format!("{}/web/tickets/{}/status", e.url, t["id"]), &[("status", "closed")])
        .header("HX-Request", "true")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
    let html = resp.text().await.unwrap();
    // The badge for the target, and the history swapped in out of band
    // with the change just made.
    assert!(html.contains(r#"id="status-badge""#) && html.contains("Closed"), "{html}");
    assert!(html.contains(r#"<div id="ticket-history" hx-swap-oob="true">"#), "{html}");
    assert!(html.contains("History") && html.contains("Open → Closed"), "{html}");
    // The page itself always has the slot, even before any change.
    let (_, fresh) = e.post("/tickets", json!({"subject": "Fresh"})).await;
    let page = e.page(&format!("/tickets/{}", fresh["id"])).await;
    assert!(page.contains(r#"<div id="ticket-history">"#) && !page.contains("hx-swap-oob"));
}

#[tokio::test]
async fn company_page_marks_the_primary_contact() {
    let e = env("company-page").await;
    let (_, acme) = e.post("/companies", json!({"name": "Acme"})).await;
    let (_, other) = e.post("/companies", json!({"name": "Other"})).await;
    let (_, anna) = e.post("/contacts", json!({"name": "Anna", "company_id": acme["id"]})).await;
    let (_, zoe) = e.post("/contacts", json!({"name": "Zoe", "company_id": acme["id"]})).await;
    let (_, bob) = e.post("/contacts", json!({"name": "Bob", "company_id": other["id"]})).await;
    let (s, _) = e.put(&format!("/companies/{}", acme["id"]), json!({"name": "Acme", "primary_contact_id": zoe["id"]})).await;
    assert_eq!(s, 200);
    e.post("/tickets", json!({"subject": "Anna's printer", "contact_id": anna["id"]})).await;
    e.post("/tickets", json!({"subject": "Bob's printer", "contact_id": bob["id"]})).await;
    e.post("/deals", json!({"title": "Acme renewal", "contact_id": zoe["id"], "value_cents": 120000})).await;
    e.post("/deals", json!({"title": "Other deal", "contact_id": bob["id"]})).await;

    let page = e.page(&format!("/companies/{}", acme["id"])).await;
    // Zoe is primary: marked and listed before Anna.
    let zoe_at = page.find(">Zoe</a>").expect("Zoe listed");
    let anna_at = page.find(">Anna</a>").expect("Anna listed");
    assert!(zoe_at < anna_at, "primary first");
    let marked = &page[zoe_at..anna_at];
    assert!(marked.contains("Primary contact"), "primary marked");
    // Only Acme's contacts, tickets and deals; its hours panel loads.
    assert!(page.contains("Anna&#x27;s printer") || page.contains("Anna's printer"));
    assert!(page.contains("Acme renewal") && !page.contains("Bob") && !page.contains("Other deal"));
    assert!(page.contains(&format!("/web/time-hours?company={}", acme["id"])));
    // The list links to the page; search hits open it.
    assert!(e.page("/companies").await.contains(&format!(r#"href="/companies/{}">Acme<"#, acme["id"])));
    let r = e.get("/search?q=Acme").await;
    assert!(r["hits"].as_array().unwrap().iter().any(|h| h["path"] == format!("/companies/{}", acme["id"])));

    let resp = e.http.get(format!("{}/companies/9999", e.url)).send().await.unwrap();
    assert_eq!(resp.status().as_u16(), 404);
}
