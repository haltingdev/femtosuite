//! Quotes (plan quotes.md, ADR 64): writing, finalising, versions, the
//! lock, the PDF and who may do what. tiny-crm is real, for the
//! recipient; tiny-auth is a local fake with four callers.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use axum::http::{HeaderMap, StatusCode};
use reqwest::Method;
use serde_json::{json, Value};
use tiny_crm_client::api::CreateCompany;
use tiny_crm_client::TinyCrmClient;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Holds `orders.quotes.manage`, nothing else.
const SALES: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Holds `orders.invoices.issue`, nothing else.
const BILLING: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const MEMBER: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, caps) = match token {
            ADMIN => (1, "admin", vec![]),
            SALES => (2, "member", vec!["orders.quotes.manage"]),
            BILLING => (3, "member", vec!["orders.invoices.issue"]),
            MEMBER => (4, "member", vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps},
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
    pool: sqlx::SqlitePool,
    company: i64,
    crm: tokio::task::JoinHandle<()>,
    dir: std::path::PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    async fn start(tag: &str) -> World {
        let dir = std::env::temp_dir().join(format!("tiny-orders-quotes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
        let settings = tiny_crm::mail::MailSettings::for_tests(dir.join("mail"));
        let (crm_addr, crm) =
            tiny_crm::spawn_ephemeral_with_auth(crm_pool, settings, tiny_auth_client::AuthClient::disabled()).await.unwrap();
        // No billing details: a quote doesn't need the buyer's address.
        let company =
            TinyCrmClient::new(format!("http://{crm_addr}")).create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap().id;
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("orders.db").display()), tiny_orders::migrator()).await.unwrap();
        let auth = fake_auth().await;
        let (addr, _) = tiny_orders::spawn_ephemeral_with_auth(
            pool.clone(),
            tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}")),
            tiny_auth_client::AuthClient::new(auth.clone(), auth),
        )
        .await
        .unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let w = World { base: format!("http://{addr}"), http, pool, company, crm, dir };
        w.seller(false).await;
        w
    }

    async fn seller(&self, small_business: bool) {
        let seller = tiny_orders_api::Seller { name: "Tiny GmbH".into(), city: "Berlin".into(), small_business, ..Default::default() };
        tiny_orders::db::save_seller(&self.pool, &seller).await.unwrap();
    }

    async fn call(&self, token: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}/api/v1{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn page(&self, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", "de").send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Post a form; the status and the redirect's target or the page.
    async fn form(&self, token: &str, path: &str, pairs: &[(&str, &str)]) -> (u16, String) {
        let body =
            pairs.iter().map(|(k, v)| format!("{}={}", tiny_core::web::urlencode(k), tiny_core::web::urlencode(v))).collect::<Vec<_>>();
        let r = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("accept-language", "de")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.join("&"))
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        match r.headers().get("location").map(|l| l.to_str().unwrap().to_string()) {
            Some(l) => (status, l),
            None => (status, r.text().await.unwrap()),
        }
    }

    fn content(&self) -> Value {
        json!({"crm_company_id": self.company, "title": "Website relaunch", "currency": "EUR", "tax_case": "standard",
               "text_before": "Thank you for your request.", "text_after": "We start in March.",
               "lines": [{"text": "Design", "quantity_milli": 2500, "unit": "h", "unit_price_cents": 9500, "tax": "19"},
                         {"text": "Hosting", "quantity_milli": 1000, "unit": "flat", "unit_price_cents": 1999, "tax": "19"}]})
    }

    /// A draft with two lines.
    async fn draft(&self) -> i64 {
        let (status, q) = self.call(SALES, Method::POST, "/quotes", json!({"crm_company_id": self.company})).await;
        assert_eq!(status, 200, "{q}");
        let id = q["id"].as_i64().unwrap();
        let (status, q) = self.call(SALES, Method::PUT, &format!("/quotes/{id}"), self.content()).await;
        assert_eq!(status, 200, "{q}");
        id
    }

    async fn finalised(&self) -> i64 {
        let id = self.draft().await;
        let (status, q) = self.call(SALES, Method::POST, &format!("/quotes/{id}/finalise"), json!({})).await;
        assert_eq!(status, 200, "{q}");
        id
    }

    async fn accepted(&self) -> i64 {
        let id = self.finalised().await;
        let (status, q) = self.call(SALES, Method::POST, &format!("/quotes/{id}/answer"), json!({"answer": "accepted"})).await;
        assert_eq!(status, 200, "{q}");
        id
    }

    async fn status(&self, id: i64) -> String {
        sqlx::query_scalar("SELECT status FROM quotes WHERE id = ?1").bind(id).fetch_one(&self.pool).await.unwrap()
    }
}

#[tokio::test]
async fn a_quote_is_finalised_with_number_date_and_snapshot() {
    let w = World::start("finalise").await;
    let year = tiny_orders::clock::today().year();
    let id = w.draft().await;
    let (_, draft) = w.call(MEMBER, Method::GET, &format!("/quotes/{id}"), json!({})).await;
    assert_eq!((draft["number"].clone(), draft["status"].as_str()), (Value::Null, Some("draft")));
    assert_eq!(draft["company_name"], "Acme GmbH", "a draft's name comes from tiny-crm");
    // 2.5 h × 95.00 + 19.99 = 257.49; 19 % = 48.92.
    assert_eq!((draft["net_cents"].as_i64(), draft["amount_cents"].as_i64()), (Some(25749), Some(30641)));

    let (_, q) = w.call(SALES, Method::POST, &format!("/quotes/{id}/finalise"), json!({})).await;
    assert_eq!((q["number"].as_str(), q["status"].as_str()), (Some(format!("AN-{year}-0001").as_str()), Some("open")));
    let in_30 = tiny_orders::clock::plus_days(tiny_orders::clock::today(), 30);
    assert_eq!(q["valid_until"].as_str(), Some(in_30.as_str()), "30 days when nothing is set");
    assert_eq!(q["expired"], false);
    assert!(q.get("snapshot").is_none(), "the snapshot stays in tiny-orders");

    // The next one counts on; invoices are not touched.
    let second = w.finalised().await;
    let (_, q) = w.call(SALES, Method::GET, &format!("/quotes/{second}"), json!({})).await;
    assert_eq!(q["number"].as_str(), Some(format!("AN-{year}-0002").as_str()));
    let (_, invoices) = w.call(ADMIN, Method::GET, "/invoices", json!({})).await;
    assert_eq!(invoices, json!([]));
    let (_, overdue) = w.call(ADMIN, Method::GET, "/invoices/overdue", json!({})).await;
    assert_eq!(overdue, json!([]));
    let (_, stats) = w.call(ADMIN, Method::GET, "/stats", json!({})).await;
    assert_eq!((stats["outstanding"].clone(), stats["revenue"].clone()), (json!([]), json!([])), "a quote is no money yet");

    // Twice at once: one wins, the other is told.
    let id = w.draft().await;
    let path = format!("/quotes/{id}/finalise");
    let (a, b) = tokio::join!(w.call(SALES, Method::POST, &path, json!({})), w.call(ADMIN, Method::POST, &path, json!({})));
    let mut codes = [a.0, b.0];
    codes.sort_unstable();
    assert_eq!(codes, [200, 400]);
    let last: i64 = sqlx::query_scalar("SELECT last_number FROM quote_counters").fetch_one(&w.pool).await.unwrap();
    assert_eq!(last, 3, "no number is lost");
}

#[tokio::test]
async fn finalising_says_what_is_missing_and_keeps_the_draft() {
    let w = World::start("missing").await;
    let code = |id: i64| {
        let w = &w;
        async move { w.call(SALES, Method::POST, &format!("/quotes/{id}/finalise"), json!({})).await.1["code"].clone() }
    };
    let (_, q) = w.call(SALES, Method::POST, "/quotes", json!({})).await;
    let id = q["id"].as_i64().unwrap();
    assert_eq!(code(id).await, "quote-recipient-required");
    let with = |key: &str, value: Value| {
        let mut c = w.content();
        c[key] = value;
        c
    };
    w.call(SALES, Method::PUT, &format!("/quotes/{id}"), with("lines", json!([]))).await;
    assert_eq!(code(id).await, "quote-lines-required");
    w.call(SALES, Method::PUT, &format!("/quotes/{id}"), with("valid_until", json!("2020-01-01"))).await;
    assert_eq!(code(id).await, "quote-valid-until-past");
    w.call(SALES, Method::PUT, &format!("/quotes/{id}"), with("tax_case", json!("exempt"))).await;
    assert_eq!(code(id).await, "line-exemption-reason-required");
    w.call(SALES, Method::PUT, &format!("/quotes/{id}"), with("crm_company_id", json!(999))).await;
    assert_eq!(code(id).await, "quote-recipient-unresolved", "tiny-crm doesn't know this company");
    w.call(SALES, Method::PUT, &format!("/quotes/{id}"), w.content()).await;
    w.seller(true).await;
    assert_eq!(code(id).await, "seller-small-business");
    w.seller(false).await;

    // tiny-crm down: drafts still work, finalising stops and says so.
    w.crm.abort();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let id = w.draft().await;
    assert_eq!(code(id).await, "quote-recipient-unresolved");
    assert_eq!(w.status(id).await, "draft");
    assert_eq!(w.page(SALES, &format!("/quotes/{id}")).await.0, 200);
    let numbers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quote_counters").fetch_one(&w.pool).await.unwrap();
    assert_eq!(numbers, 0, "a failed try takes no number");
}

#[tokio::test]
async fn a_finalised_quote_is_locked_everywhere() {
    let w = World::start("locked").await;
    let id = w.finalised().await;
    let (status, e) = w.call(ADMIN, Method::PUT, &format!("/quotes/{id}"), w.content()).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-locked")));
    let (status, e) = w.call(ADMIN, Method::DELETE, &format!("/quotes/{id}"), json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-locked")));
    let (status, page) = w.form(ADMIN, &format!("/quotes/{id}"), &[("title", "Changed"), ("currency", "EUR")]).await;
    assert!(status == 200 && page.contains("fertiggestellt und lässt sich nicht mehr ändern"), "{status}");

    // The database refuses too, whatever the code does.
    let draft = w.draft().await;
    for sql in [
        format!("UPDATE quotes SET title = 'x' WHERE id = {id}"),
        format!("UPDATE quotes SET amount_cents = 1 WHERE id = {id}"),
        format!("UPDATE quotes SET valid_until = '2099-01-01' WHERE id = {id}"),
        format!("UPDATE quotes SET snapshot = '{{}}' WHERE id = {id}"),
        format!("UPDATE quotes SET status = 'draft' WHERE id = {id}"),
        format!("DELETE FROM quotes WHERE id = {id}"),
        format!("UPDATE quote_lines SET net_cents = 1 WHERE quote_id = {id}"),
        format!("DELETE FROM quote_lines WHERE quote_id = {id}"),
        format!("UPDATE quote_lines SET quote_id = {id} WHERE quote_id = {draft}"),
        format!(
            "INSERT INTO quote_lines (quote_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, net_cents)
                 VALUES ({id}, 9, 'x', 1000, 'flat', 1, 'S', 1)"
        ),
        // Open without number, date and snapshot.
        format!("UPDATE quotes SET status = 'open' WHERE id = {draft}"),
        // Accepted without having been open.
        format!("UPDATE quotes SET status = 'accepted' WHERE id = {draft}"),
    ] {
        assert!(sqlx::query(sqlx::AssertSqlSafe(sql.clone())).execute(&w.pool).await.is_err(), "{sql}");
    }
    let (status, _) = w.call(SALES, Method::DELETE, &format!("/quotes/{draft}"), json!({})).await;
    assert_eq!(status, 204, "a draft can go, with its lines");
}

#[tokio::test]
async fn a_new_version_replaces_the_old_one_only_when_finalised() {
    let w = World::start("versions").await;
    let first = w.finalised().await;
    let path = format!("/quotes/{first}/new-version");
    let (status, second) = w.call(SALES, Method::POST, &path, json!({})).await;
    assert_eq!(status, 200, "{second}");
    let id = second["id"].as_i64().unwrap();
    let number = second["display_number"].as_str().unwrap().to_string();
    assert!(number.ends_with("-0001-2"), "{number}");
    assert_eq!((second["status"].as_str(), second["valid_until"].clone()), (Some("draft"), Value::Null), "a new date on finalising");
    assert_eq!((second["amount_cents"].as_i64(), second["lines"].as_array().unwrap().len()), (Some(30641), 2));
    assert_eq!(w.status(first).await, "open", "while the new one is a draft, the old one counts");
    let (_, again) = w.call(SALES, Method::POST, &path, json!({})).await;
    assert_eq!(again["id"].as_i64(), Some(id), "a second click finds the same draft");

    // A version thrown away can be started again.
    assert_eq!(w.call(SALES, Method::DELETE, &format!("/quotes/{id}"), json!({})).await.0, 204);
    let (_, second) = w.call(SALES, Method::POST, &path, json!({})).await;
    let id = second["id"].as_i64().unwrap();
    assert_eq!(second["display_number"].as_str(), Some(number.as_str()));

    let (status, done) = w.call(SALES, Method::POST, &format!("/quotes/{id}/finalise"), json!({})).await;
    assert_eq!((status, done["display_number"].as_str()), (200, Some(number.as_str())), "{done}");
    assert_eq!(
        done["versions"].as_array().unwrap().iter().map(|v| v["status"].as_str().unwrap()).collect::<Vec<_>>(),
        ["replaced", "open"]
    );
    let (status, e) = w.call(SALES, Method::POST, &path, json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-no-new-version")), "an old version has its successor");
    assert!(sqlx::query("UPDATE quotes SET status = 'accepted' WHERE id = ?1").bind(first).execute(&w.pool).await.is_err());

    // Accepted while the next version was being written: the draft can't
    // take its place any more.
    let (_, third) = w.call(SALES, Method::POST, &format!("/quotes/{id}/new-version"), json!({})).await;
    let third = third["id"].as_i64().unwrap();
    let page = w.page(SALES, &format!("/quotes/{third}")).await.1;
    assert!(page.contains("ersetzt sie") && page.contains("value=\"finalise\""), "{page}");
    sqlx::query("UPDATE quotes SET status = 'accepted' WHERE id = ?1").bind(id).execute(&w.pool).await.unwrap();
    let (status, e) = w.call(SALES, Method::POST, &format!("/quotes/{third}/finalise"), json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-replaces-accepted")));
    assert_eq!((w.status(id).await.as_str(), w.status(third).await.as_str()), ("accepted", "draft"));
    let page = w.page(SALES, &format!("/quotes/{third}")).await.1;
    assert!(page.contains("nicht mehr ersetzen") && !page.contains("ersetzt sie"), "the page says so before anyone tries");
    assert!(!page.contains("value=\"finalise\"") && page.contains("value=\"save\""));
    let (status, page) = w.page(MEMBER, "/quotes").await;
    assert!(status == 200 && page.contains(&number) && page.contains("Angenommen"));
    assert!(!page.contains(&format!("/quotes/{first}\"")), "replaced versions have their own view");
    assert!(w.page(MEMBER, "/quotes?view=replaced").await.1.contains(&format!("/quotes/{first}\"")));
}

#[tokio::test]
async fn the_editor_saves_finalises_and_shows_the_document() {
    let w = World::start("web").await;
    let company = w.company.to_string();
    let (status, page) = w.page(SALES, "/quotes/new").await;
    assert!(status == 200 && page.contains("Acme GmbH"), "the picker has the CRM's companies");

    // The settings give every new quote its texts and validity.
    let defaults = json!({"quote_valid_days": 14, "quote_text_before": "Guten Tag,", "quote_text_after": "Bis bald!"});
    assert_eq!(w.call(ADMIN, Method::PUT, "/quote-defaults", defaults).await.0, 200);
    let (status, location) =
        w.form(SALES, "/quotes/new", &[("title", "Relaunch"), ("crm_company_id", &company), ("currency", "eur")]).await;
    assert_eq!(status, 303, "{location}");
    let (_, page) = w.page(SALES, &location).await;
    assert!(page.contains("Guten Tag,") && page.contains("Bis bald!") && page.contains("Leer heißt: 14 Tage"));

    let fields = |price: &'static str, intent: &'static str| {
        [
            ("crm_company_id", company.as_str()),
            ("crm_contact_id", ""),
            ("title", "Relaunch"),
            ("currency", "EUR"),
            ("tax_case", "standard"),
            ("valid_until", ""),
            ("text_before", "Guten Tag,"),
            ("text_after", ""),
            ("l0_text", "Konzept <b>"),
            ("l0_quantity", "1,5"),
            ("l0_unit", "day"),
            ("l0_price", price),
            ("l0_tax", "19"),
            ("intent", intent),
        ]
    };
    // A typo keeps what was typed.
    let (status, page) = w.form(SALES, &location, &fields("viel", "save")).await;
    assert!(status == 200 && page.contains("role=\"alert\"") && page.contains("Konzept") && page.contains("value=\"viel\""));
    let (status, page) = w.form(SALES, &location, &fields("800", "more")).await;
    assert!(status == 200 && page.contains("name=\"l5_text\"") && page.contains("1.428,00"), "more rows, saved total");
    let (status, target) = w.form(SALES, &location, &fields("800", "finalise")).await;
    assert_eq!((status, target.as_str()), (303, format!("{location}?notice=finalised").as_str()));

    let (_, page) = w.page(MEMBER, &location).await;
    assert!(page.contains("Tiny GmbH") && page.contains("Acme GmbH") && page.contains("1,5 ") && page.contains("quote.pdf"));
    assert!(!page.contains("Steuernummer"), "no label without a number");
    assert!(!page.contains("<b>\"") && !page.contains("Konzept <b>"), "typed text is escaped");
    assert!(!page.contains("new-version"), "members read");
    assert!(w.page(SALES, &location).await.1.contains("new-version"));
    let r = w.http.get(format!("{}{location}/quote.pdf", w.base)).bearer_auth(MEMBER).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "application/pdf"));
    let pdf = r.bytes().await.unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    let has = |needle: &[u8]| pdf.windows(needle.len()).any(|x| x == needle);
    assert!(!has(b"xrechnung.xml") && !has(b"factur-x"), "a quote is no e-invoice");
    let again = w.http.get(format!("{}{location}/quote.pdf", w.base)).bearer_auth(MEMBER).send().await.unwrap().bytes().await.unwrap();
    assert_eq!(pdf, again, "the same file every time");

    // The settings form saves the quote part too, and checks it.
    let settings = |days: &'static str| [("name", "Tiny GmbH"), ("quote_valid_days", days), ("quote_text_before", "Hallo,")];
    let (status, page) = w.form(ADMIN, "/settings", &settings("0")).await;
    assert!(status == 200 && page.contains("von 1 bis 365") && page.contains("Hallo,"));
    assert_eq!(w.form(ADMIN, "/settings", &settings("")).await.0, 303);
    let (_, d) = w.call(MEMBER, Method::GET, "/quote-defaults", json!({})).await;
    assert_eq!(d, json!({"quote_valid_days": null, "quote_text_before": "Hallo,", "quote_text_after": ""}));
}

#[tokio::test]
async fn who_may_write_quotes() {
    let w = World::start("caps").await;
    let (draft, open) = (w.draft().await, w.finalised().await);
    for token in [MEMBER, BILLING] {
        for (method, path) in [
            (Method::POST, "/quotes".to_string()),
            (Method::PUT, format!("/quotes/{draft}")),
            (Method::DELETE, format!("/quotes/{draft}")),
            (Method::POST, format!("/quotes/{draft}/finalise")),
            (Method::POST, format!("/quotes/{open}/new-version")),
            (Method::PUT, "/quote-defaults".to_string()),
            (Method::POST, format!("/quotes/{open}/send")),
            (Method::POST, format!("/quotes/{open}/answer")),
            (Method::DELETE, format!("/quotes/{open}/answer")),
        ] {
            let body = match path.rsplit('/').next().unwrap() {
                "quotes" | "quote-defaults" | "send" => json!({}),
                "answer" => json!({"answer": "accepted"}),
                _ => w.content(),
            };
            assert_eq!(w.call(token, method, &path, body).await.0, 403, "{path}");
        }
        for path in [
            "/quotes/new".to_string(),
            format!("/quotes/{draft}"),
            format!("/web/quotes/{draft}/delete"),
            format!("/web/quotes/{open}/new-version"),
            format!("/web/quotes/{open}/send"),
            format!("/web/quotes/{open}/answer"),
            format!("/web/quotes/{open}/answer/undo"),
        ] {
            assert_eq!(w.form(token, &path, &[("currency", "EUR")]).await.0, 403, "{path}");
        }
        assert_eq!(w.page(token, "/quotes/new").await.0, 403);
        let (status, page) = w.page(token, &format!("/quotes/{draft}")).await;
        assert!(status == 200 && !page.contains("<textarea") && page.contains("Design"), "drafts are read, not edited");
        assert!(!w.page(token, "/quotes").await.1.contains("/quotes/new"));
    }
    assert_eq!((w.status(draft).await.as_str(), w.status(open).await.as_str()), ("draft", "open"));
    // Whoever sells need not be the one who bills (Q11).
    let accepted = w.accepted().await;
    for token in [MEMBER, SALES] {
        assert_eq!(w.call(token, Method::POST, &format!("/quotes/{accepted}/invoice"), json!({})).await.0, 403);
        assert_eq!(w.form(token, &format!("/web/quotes/{accepted}/invoice"), &[]).await.0, 403);
        assert!(!w.page(token, &format!("/quotes/{accepted}")).await.1.contains("Rechnungsentwurf anlegen"));
    }
    assert!(w.page(BILLING, &format!("/quotes/{accepted}")).await.1.contains("Rechnungsentwurf anlegen"));
    assert_eq!(w.call(BILLING, Method::POST, &format!("/quotes/{accepted}/invoice"), json!({})).await.0, 200);
    // Selling doesn't include billing, but needs to see the prices.
    assert_eq!(w.call(SALES, Method::POST, "/invoices", json!({"crm_company_id": w.company})).await.0, 403);
    assert_eq!(w.call(SALES, Method::GET, "/rates", json!({})).await.0, 200);
    assert_eq!(w.call(MEMBER, Method::GET, "/rates", json!({})).await.0, 403);
}

#[tokio::test]
async fn expired_is_computed_and_left_out_of_the_open_sum() {
    let w = World::start("expired").await;
    let open = w.finalised().await;
    // An older quote, as finalising would have left it back then.
    let old: i64 = sqlx::query_scalar(
        "INSERT INTO quotes (number, status, currency, tax_case, valid_until, snapshot, finalised_on, amount_cents)
         VALUES ('AN-2020-0001', 'open', 'EUR', 'standard', '2020-02-01', '{}', '2020-01-01', 99900) RETURNING id",
    )
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let ids = |v: &Value| v.as_array().unwrap().iter().map(|q| q["id"].as_i64().unwrap()).collect::<Vec<_>>();
    assert_eq!(ids(&w.call(MEMBER, Method::GET, "/quotes?status=expired", json!({})).await.1), [old]);
    assert_eq!(ids(&w.call(MEMBER, Method::GET, "/quotes?status=open", json!({})).await.1), [open]);
    assert_eq!(ids(&w.call(MEMBER, Method::GET, "/quotes", json!({})).await.1), [open, old]);
    assert_eq!(w.call(MEMBER, Method::GET, "/quotes?status=lost", json!({})).await.0, 400);
    let (_, page) = w.page(MEMBER, "/quotes").await;
    assert!(page.contains("Abgelaufen") && page.contains("Offen, noch gültig:"));
    let sum = page.split("Offen, noch gültig:").nth(1).unwrap().split("</p>").next().unwrap();
    assert!(sum.contains("306,41") && !sum.contains("1.305,41"), "{sum}");
}

/// The invoice made from a quote (step 2) has to have the same total.
#[tokio::test]
async fn quote_and_invoice_add_up_the_same_in_every_tax_case() {
    use tiny_orders_api::{InvoiceDraft, LineInput, QuoteDraft, TAX_CASES};
    let w = World::start("totals").await;
    let line = |quantity_milli: i64, unit_price_cents: i64, tax: &str| -> LineInput {
        serde_json::from_value(json!({"text": "x", "quantity_milli": quantity_milli, "unit": "h",
            "unit_price_cents": unit_price_cents, "tax": tax, "exemption_reason": "§ 4"}))
        .unwrap()
    };
    let lines = vec![line(333, 9999, "19"), line(1255, 1333, "7"), line(1000, -501, "19"), line(777, 777, "exempt")];
    let (_, i) = w.call(ADMIN, Method::POST, "/invoices", json!({"crm_company_id": w.company})).await;
    let q = w.draft().await;
    for case in TAX_CASES {
        let invoice = InvoiceDraft {
            crm_company_id: Some(w.company),
            crm_contact_id: None,
            currency: "EUR".into(),
            tax_case: case.to_string(),
            service_from: None,
            service_to: None,
            due_date: "2027-01-01".into(),
            note: String::new(),
            lines: lines.clone(),
        };
        let quote = QuoteDraft {
            crm_company_id: Some(w.company),
            crm_contact_id: None,
            title: String::new(),
            currency: "EUR".into(),
            tax_case: case.to_string(),
            valid_until: None,
            text_before: String::new(),
            text_after: String::new(),
            lines: lines.clone(),
        };
        let (a, i) = w.call(ADMIN, Method::PUT, &format!("/invoices/{}", i["id"]), json!(invoice)).await;
        let (b, q) = w.call(ADMIN, Method::PUT, &format!("/quotes/{q}"), json!(quote)).await;
        assert_eq!((a, b), (200, 200), "{case}");
        for key in ["net_cents", "tax_cents", "amount_cents", "groups"] {
            assert_eq!(i[key], q[key], "{case} {key}");
        }
    }
}

// ---- Step 2: the answer and the invoice ----

#[tokio::test]
async fn an_answer_is_recorded_and_can_be_taken_back() {
    let w = World::start("answer").await;
    let today = tiny_orders::clock::today().to_string();
    let answer = |id: i64, body: Value| {
        let w = &w;
        async move { w.call(SALES, Method::POST, &format!("/quotes/{id}/answer"), body).await }
    };
    let id = w.draft().await;
    assert_eq!(answer(id, json!({"answer": "accepted"})).await.1["code"], "quote-not-open", "a draft has no answer");
    let id = w.finalised().await;
    for (body, code) in [
        (json!({"answer": "maybe"}), "status-invalid"),
        (json!({"answer": "accepted", "answered_on": "yesterday"}), "quote-answer-date-invalid"),
        (json!({"answer": "accepted", "answered_on": "2099-01-01"}), "quote-answer-date-range"),
        (json!({"answer": "declined", "answered_on": "2020-01-01"}), "quote-answer-date-range"),
        (json!({"answer": "declined", "note": "x".repeat(4001)}), "quote-text-too-long"),
    ] {
        let (status, e) = answer(id, body).await;
        assert_eq!((status, e["code"].as_str()), (400, Some(code)));
    }
    let undo = format!("/quotes/{id}/answer");
    assert_eq!(w.call(SALES, Method::DELETE, &undo, json!({})).await.1["code"], "quote-not-answered");

    let (status, q) = answer(id, json!({"answer": "declined", "note": " by phone "})).await;
    assert_eq!((status, q["status"].as_str(), q["answered_on"].as_str()), (200, Some("declined"), Some(today.as_str())));
    assert_eq!((q["answer_note"].as_str(), q["answered_by"].as_str().map(str::is_empty)), (Some("by phone"), Some(false)));
    assert_eq!(answer(id, json!({"answer": "accepted"})).await.1["code"], "quote-not-open", "the first answer stands until taken back");
    let (_, page) = w.page(MEMBER, &format!("/quotes/{id}")).await;
    assert!(page.contains("Abgelehnt am") && page.contains("by phone") && !page.contains("answer/undo"));
    let (status, q) = w.call(SALES, Method::DELETE, &undo, json!({})).await;
    assert_eq!(
        (status, q["status"].as_str(), q["answered_on"].clone(), q["answer_note"].as_str()),
        (200, Some("open"), Value::Null, Some(""))
    );

    // Two people at once: one answer is recorded.
    let (a, b) = tokio::join!(answer(id, json!({"answer": "accepted"})), answer(id, json!({"answer": "declined"})));
    let mut codes = [a.0, b.0];
    codes.sort_unstable();
    assert_eq!(codes, [200, 400]);

    // A replaced version can't be answered.
    let old = w.finalised().await;
    let (_, next) = w.call(SALES, Method::POST, &format!("/quotes/{old}/new-version"), json!({})).await;
    w.call(SALES, Method::POST, &format!("/quotes/{}/finalise", next["id"]), json!({})).await;
    assert_eq!(answer(old, json!({"answer": "accepted"})).await.1["code"], "quote-not-open");
}

#[tokio::test]
async fn a_late_yes_needs_a_tick() {
    let w = World::start("late").await;
    let old = |number: &'static str| {
        let pool = w.pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "INSERT INTO quotes (number, status, currency, tax_case, valid_until, snapshot, finalised_on)
                 VALUES (?1, 'open', 'EUR', 'standard', '2020-02-01', '{}', '2020-01-01') RETURNING id",
            )
            .bind(number)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    let id = old("AN-2020-0001").await;
    let path = format!("/web/quotes/{id}/answer");
    let form = |extra: &[(&'static str, &'static str)]| {
        let mut f = vec![("answered_on", "2020-03-01"), ("note", "am Telefon"), ("answer", "accepted")];
        f.extend_from_slice(extra);
        f
    };
    let (status, page) = w.form(SALES, &path, &form(&[])).await;
    assert!(status == 200 && page.contains("schon abgelaufen") && page.contains("Auch nach Ablauf annehmen"));
    assert!(page.contains("value=\"am Telefon\"") && page.contains("value=\"2020-03-01\""), "what was typed stays");
    let (status, to) = w.form(SALES, &path, &form(&[("accept_expired", "1")])).await;
    assert_eq!((status, to), (303, format!("/quotes/{id}?notice=accepted")));
    // Said in time, only recorded later: nothing to confirm.
    let id = old("AN-2020-0002").await;
    let body = json!({"answer": "accepted", "answered_on": "2020-02-01"});
    assert_eq!(w.call(SALES, Method::POST, &format!("/quotes/{id}/answer"), body).await.0, 200);
    // A no needs no tick.
    let id = old("AN-2020-0003").await;
    assert_eq!(w.call(SALES, Method::POST, &format!("/quotes/{id}/answer"), json!({"answer": "declined"})).await.0, 200);
}

#[tokio::test]
async fn an_accepted_quote_becomes_one_invoice() {
    let w = World::start("invoice").await;
    let id = w.finalised().await;
    let path = format!("/quotes/{id}/invoice");
    let (status, e) = w.call(BILLING, Method::POST, &path, json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-not-accepted")));
    w.call(SALES, Method::POST, &format!("/quotes/{id}/answer"), json!({"answer": "accepted"})).await;

    let (a, b) = tokio::join!(w.call(BILLING, Method::POST, &path, json!({})), w.call(ADMIN, Method::POST, &path, json!({})));
    let (won, lost) = if a.0 == 200 { (a, b) } else { (b, a) };
    assert_eq!((won.0, lost.0, lost.1["code"].as_str()), (200, 400, Some("quote-has-invoice")), "two clicks bill once");
    let i = won.1;
    let (_, q) = w.call(SALES, Method::GET, &format!("/quotes/{id}"), json!({})).await;
    assert_eq!((i["status"].as_str(), i["quote_id"].as_i64(), i["crm_company_id"].as_i64()), (Some("draft"), Some(id), Some(w.company)));
    for key in ["net_cents", "tax_cents", "amount_cents", "currency", "tax_case", "groups"] {
        assert_eq!(i[key], q[key], "{key}");
    }
    for (a, b) in i["lines"].as_array().unwrap().iter().zip(q["lines"].as_array().unwrap()) {
        for key in ["position", "text", "quantity_milli", "unit", "unit_price_cents", "tax_rate_bp", "net_cents", "rate_id"] {
            assert_eq!(a[key], b[key], "{key}");
        }
    }
    assert_eq!(i["lines"].as_array().unwrap().len(), 2);
    assert_eq!((i["service_from"].clone(), i["service_to"].clone()), (Value::Null, Value::Null), "nobody guesses the period");
    assert!(i["note"].as_str().unwrap().starts_with("Gemäß Angebot AN-"));
    let invoice = i["id"].as_i64().unwrap();
    assert_eq!(q["invoices"], json!([{"id": invoice, "number": null, "status": "draft"}]));
    let (_, page) = w.page(MEMBER, &format!("/invoices/{invoice}")).await;
    assert!(page.contains(&format!("href=\"/quotes/{id}\"")), "the invoice names its quote");

    // The answer stays while there is an invoice, in the database too.
    let (status, e) = w.call(SALES, Method::DELETE, &format!("/quotes/{id}/answer"), json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-has-invoice")));
    assert!(sqlx::query("UPDATE quotes SET status = 'open' WHERE id = ?1").bind(id).execute(&w.pool).await.is_err());
    let second = "INSERT INTO invoices (quote_id, currency, tax_case, due_date) VALUES (?1, 'EUR', 'standard', '2027-01-01')";
    assert!(sqlx::query(second).bind(id).execute(&w.pool).await.is_err());
    let open = w.finalised().await;
    assert!(sqlx::query(second).bind(open).execute(&w.pool).await.is_err(), "not from a quote nobody accepted");

    // Deleted or cancelled: the quote can be invoiced again.
    assert_eq!(w.call(BILLING, Method::DELETE, &format!("/invoices/{invoice}"), json!({})).await.0, 204);
    let (status, i) = w.call(BILLING, Method::POST, &path, json!({})).await;
    assert_eq!(status, 200, "{i}");
    let cancel = format!("/invoices/{}/status", i["id"]);
    assert_eq!(w.call(BILLING, Method::PUT, &cancel, json!({"status": "cancelled"})).await.0, 200);
    let (status, to) = w.form(ADMIN, &format!("/web{path}"), &[]).await;
    assert!(status == 303 && to.ends_with("?notice=from-quote"), "{status} {to}");
    let (_, page) = w.page(ADMIN, &to).await;
    assert!(page.contains("Es fehlt noch der Leistungszeitraum"));
    let (_, q) = w.call(SALES, Method::GET, &format!("/quotes/{id}"), json!({})).await;
    assert_eq!(q["invoices"].as_array().unwrap().len(), 2, "the cancelled one stays in the history");
}

#[tokio::test]
async fn a_fully_credited_invoice_frees_the_quote() {
    let w = World::start("credited").await;
    let id = w.accepted().await;
    let (_, i) = w.call(BILLING, Method::POST, &format!("/quotes/{id}/invoice"), json!({})).await;
    // Issued and fully credited, as `refresh_status` leaves it.
    let live = "SELECT COUNT(*) FROM invoices WHERE quote_id = ?1 AND status != 'cancelled'";
    sqlx::query(
        "UPDATE invoices SET status = 'sent', number = 'RE-2020-0001', issued_at = '2020-01-01',
                 service_from = '2020-01-01', service_to = '2020-01-01' WHERE id = ?1",
    )
    .bind(i["id"].as_i64())
    .execute(&w.pool)
    .await
    .unwrap();
    let (status, e) = w.call(BILLING, Method::POST, &format!("/quotes/{id}/invoice"), json!({})).await;
    assert!(status == 400 && e["error"].as_str().unwrap().contains("RE-2020-0001"), "{e}");
    let (status, e) = w.call(BILLING, Method::POST, &format!("/invoices/{}/credit-notes", i["id"]), json!({"full": true})).await;
    assert_eq!(status, 200, "{e}");
    assert_eq!(sqlx::query_scalar::<_, i64>(live).bind(id).fetch_one(&w.pool).await.unwrap(), 0);
    assert_eq!(w.call(BILLING, Method::POST, &format!("/quotes/{id}/invoice"), json!({})).await.0, 200);
}
