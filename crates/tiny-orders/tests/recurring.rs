//! Recurring invoices (plan reminders-recurring.md, R3–R5): a series made
//! from an invoice drafts each due period once, in advance or in
//! arrears, catches up on missed periods, never drafts a period twice
//! (not even from two runs at once), and takes a changed invoice as its
//! template.

// Typst (ADR 42) in the test binary: macOS's linker notes that the
// unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use jiff::civil::Date;
use serde_json::{json, Value};

fn first_of_month(months_back: i32) -> Date {
    let today = tiny_orders::clock::today().first_of_month();
    today.checked_sub(jiff::Span::new().months(months_back)).unwrap()
}

#[tokio::test]
async fn series_draft_each_period_once() {
    let path = std::env::temp_dir().join(format!("tiny-orders-recurring-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_orders::migrator()).await.unwrap();
    // No CRM: payment terms fall back to the seller's default.
    let (addr, _server) = tiny_orders::spawn_ephemeral(pool.clone(), tiny_orders::crm::CrmLink::new("http://127.0.0.1:1")).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let call = |method: reqwest::Method, path: &str, body: Value| {
        let req = http.request(method, format!("{base}/api/v1{path}")).json(&body);
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };

    // The invoice a series is made from, with a line from tiny-time
    // whose source must not be copied.
    let (s, draft) = call(reqwest::Method::POST, "/invoices", json!({"crm_company_id": 7})).await;
    assert_eq!(s, 200, "{draft}");
    let source = draft["id"].as_i64().unwrap();
    let (s, v) = call(
        reqwest::Method::PUT,
        &format!("/invoices/{source}"),
        json!({"crm_company_id": 7, "currency": "EUR", "tax_case": "standard", "due_date": "2027-01-31", "note": "Vertrag 12",
               "lines": [{"text": "Wartung", "quantity_milli": 1000, "unit": "flat", "unit_price_cents": 50000, "tax": "19"}]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    sqlx::query("UPDATE invoice_lines SET source_kind = 'time_entries', source_ids = '1,2' WHERE invoice_id = ?")
        .bind(source)
        .execute(&pool)
        .await
        .unwrap();

    // A credit note can't be a series; an invoice can.
    let start = first_of_month(2);
    let (s, series) = call(
        reqwest::Method::POST,
        "/recurring",
        json!({"from_invoice_id": source, "name": "Wartung Acme", "interval": "month", "timing": "advance", "start_date": start.to_string()}),
    )
    .await;
    assert_eq!(s, 200, "{series}");
    let sid = series["id"].as_i64().unwrap();
    assert_eq!((series["drafted"].as_i64(), series["next_from"].as_str()), (Some(0), Some(start.to_string().as_str())));
    assert_eq!(series["template"]["lines"][0]["source_kind"], "", "no time-entry source");
    assert_eq!(series["template"]["note"], "Vertrag 12");

    // Billed in advance from two months back: this month and the two
    // before are due. Two runs at once draft each period once.
    let (a, b) = tokio::join!(
        call(reqwest::Method::POST, "/recurring/run", Value::Null),
        call(reqwest::Method::POST, "/recurring/run", Value::Null)
    );
    assert_eq!((a.0, b.0), (200, 200), "{a:?} {b:?}");
    let drafted = a.1["drafted"].as_array().unwrap().len() + b.1["drafted"].as_array().unwrap().len();
    assert_eq!(drafted, 3, "{a:?} {b:?}");
    let (_, again) = call(reqwest::Method::POST, "/recurring/run", Value::Null).await;
    assert_eq!(again["drafted"].as_array().unwrap().len(), 0);
    let (_, series) = call(reqwest::Method::GET, &format!("/recurring/{sid}"), Value::Null).await;
    assert_eq!(series["drafted"], 3);
    assert_eq!(series["next_from"], first_of_month(-1).to_string());

    let mut drafts: Vec<tiny_orders_api::Invoice> =
        sqlx::query_as("SELECT * FROM invoices WHERE recurring_id = ? ORDER BY service_from").bind(sid).fetch_all(&pool).await.unwrap();
    assert_eq!(drafts.len(), 3);
    for (i, d) in drafts.iter().enumerate() {
        let from = first_of_month(2 - i as i32);
        let to = from.checked_add(jiff::Span::new().months(1)).unwrap().yesterday().unwrap();
        assert_eq!((d.service_from.clone(), d.service_to.clone()), (Some(from.to_string()), Some(to.to_string())));
        assert_eq!((d.status.as_str(), d.crm_company_id, d.note.as_str(), d.amount_cents), ("draft", Some(7), "Vertrag 12", 59500));
    }
    let lines = tiny_orders::db::invoice_lines(&pool, drafts[0].id).await.unwrap();
    assert_eq!((lines[0].text.as_str(), lines[0].source_kind.as_str()), ("Wartung", ""));

    // The schedule is fixed now; name, timing and pause are not.
    let (s, v) = call(
        reqwest::Method::PUT,
        &format!("/recurring/{sid}"),
        json!({"name": "Wartung", "interval": "quarter", "timing": "advance", "start_date": start.to_string()}),
    )
    .await;
    assert_eq!((s, v["code"].as_str()), (400, Some("recurring-schedule-locked")));

    // A changed draft becomes the template for the next periods.
    let latest = drafts.pop().unwrap();
    let (s, v) = call(
        reqwest::Method::PUT,
        &format!("/invoices/{}", latest.id),
        json!({"crm_company_id": 7, "currency": "EUR", "tax_case": "standard", "due_date": latest.due_date,
               "service_from": latest.service_from, "service_to": latest.service_to, "note": "Vertrag 12",
               "lines": [{"text": "Wartung Plus", "quantity_milli": 1000, "unit": "flat", "unit_price_cents": 60000, "tax": "19"}]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (s, series) = call(reqwest::Method::POST, &format!("/recurring/{sid}/template"), json!({"invoice_id": latest.id})).await;
    assert_eq!(s, 200, "{series}");
    assert_eq!(
        (series["template"]["lines"][0]["text"].as_str(), series["template"]["service_from"].as_str()),
        (Some("Wartung Plus"), None)
    );

    // In arrears: last month is drafted (on the 1st of this month), this
    // month not yet. Paused series draft nothing.
    let (_, arrears) = call(
        reqwest::Method::POST,
        "/recurring",
        json!({"from_invoice_id": source, "interval": "month", "timing": "arrears", "start_date": first_of_month(1).to_string()}),
    )
    .await;
    assert_eq!(arrears["name"], "Wartung", "named after the first line");
    let (_, paused) = call(
        reqwest::Method::POST,
        "/recurring",
        json!({"from_invoice_id": source, "name": "Pause", "start_date": first_of_month(1).to_string()}),
    )
    .await;
    let (s, v) = call(
        reqwest::Method::PUT,
        &format!("/recurring/{}", paused["id"]),
        json!({"name": "Pause", "interval": "month", "timing": "advance", "start_date": first_of_month(1).to_string(), "paused": true}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let (_, run) = call(reqwest::Method::POST, "/recurring/run", Value::Null).await;
    assert_eq!(run["drafted"].as_array().unwrap().len(), 1, "{run}");
    let drafted: tiny_orders_api::Invoice =
        sqlx::query_as("SELECT * FROM invoices WHERE recurring_id = ?").bind(arrears["id"].as_i64()).fetch_one(&pool).await.unwrap();
    assert_eq!(drafted.service_from, Some(first_of_month(1).to_string()));

    // The pages: the invoice offers a series, a series draft links back,
    // the list shows the series.
    let page = http.get(format!("{base}/invoices/{source}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("/recurring/new?from_invoice="), "{page}");
    let page = http.get(format!("{base}/invoices/{}", latest.id)).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Drafted by the series") && page.contains(&format!("/web/recurring/{sid}/take/{}", latest.id)), "{page}");
    let page = http.get(format!("{base}/recurring")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Wartung Acme") && page.contains("monthly · in advance") && page.contains("paused"), "{page}");
    let page = http.get(format!("{base}/recurring/new?from_invoice={source}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("New recurring invoice") && page.contains("Wartung"), "{page}");
    let r = http
        .post(format!("{base}/recurring/new"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(format!("from_invoice={source}&name=Web&interval=year&timing=advance&start_date=2030-01-01"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 303);
    let edit = r.headers()["location"].to_str().unwrap().to_string();
    let page = http.get(format!("{base}{edit}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Period 2030-01-01 – 2030-12-31, drafted on 2030-01-01"), "{page}");

    // Deleting a series keeps its invoices.
    let (s, _) = call(reqwest::Method::DELETE, &format!("/recurring/{sid}"), Value::Null).await;
    assert_eq!(s, 204);
    assert!(tiny_orders::db::get_invoice(&pool, latest.id).await.is_ok());
}
