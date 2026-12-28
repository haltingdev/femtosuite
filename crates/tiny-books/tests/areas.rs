//! tiny-books while the org doesn't use bank matching (ADR 97): receipts
//! and what was paid stay, and nothing mentions the bank.
//!
//! The switches are one value per process, so one test does all of it.

#[path = "../../../tests/switched_off.rs"]
#[expect(dead_code, reason = "the test of the whole app uses the rest")]
mod switched_off;

use tiny_core::features;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

#[tokio::test]
async fn without_bank_matching_receipts_stay() {
    let pool = switched_off::pool("books-areas", tiny_books::migrator()).await;
    sqlx::raw_sql(
        "INSERT INTO receipts (id, supplier, currency, file_id, file_name) VALUES (1, 'Paper Ltd', 'EUR', 1, 'a.pdf');
         INSERT INTO bank_transactions (id, account, booked_on, amount_cents, currency, payee_name, fingerprint, seq)
         VALUES (1, 'DE1', '2027-03-01', -1000, 'EUR', 'Paper Ltd', 'x', 0);
         INSERT INTO receipt_payments (receipt_id, paid_on, amount_cents, transaction_id, bank_cents, recorded)
         VALUES (1, '2027-03-01', 1000, 1, 1000, 1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    let state = tiny_books::AppState::new(pool, "http://127.0.0.1:1", "http://127.0.0.1:1", None);
    let (addr, _server) = tiny_books::spawn_ephemeral(state).await.unwrap();
    let get = |path: &str| {
        let r = reqwest::Client::new().get(format!("http://{addr}{path}")).header("accept-language", "en");
        async move {
            let r = r.send().await.unwrap();
            (r.status().as_u16(), r.text().await.unwrap())
        }
    };

    for on in [true, false, true] {
        switch_off(if on { &[] } else { &["books.bank"] });
        for path in ["/bank", "/bank/1", "/api/v1/bank/transactions"] {
            assert_eq!(get(path).await.0, if on { 200 } else { 404 }, "{path}");
        }
        for path in ["/", "/receipts/1", "/settings", "/handovers"] {
            let (status, html) = get(path).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(html.contains("href=\"/bank\""), on, "{path}: {html}");
        }
        let receipt = get("/receipts/1").await.1;
        assert!(receipt.contains("10.00"), "the payment stays: {receipt}");
        assert_eq!(receipt.contains("<span class=\"tag is-light\">Bank</span>"), on, "{receipt}");
        assert_eq!(get("/api/v1/commands?lang=en").await.1.contains("\"/bank"), on);
    }

    // The list goes on without imports, and doesn't send anyone to them.
    switch_off(&["orders.bank"]);
    let (status, html) = get("/bank?view=matched").await;
    assert!(status == 200 && html.contains("Paper Ltd") && !html.contains("Import a statement"), "{html}");
}

/// The registry names paths as text, so nothing but this notices when a
/// route is renamed or a new one is forgotten.
#[test]
fn the_registry_matches_the_routes() {
    let routes = |source: &'static str, base: &'static str| {
        source.split(".route(\"").skip(1).map(move |r| format!("{base}{}", r.split('"').next().unwrap()))
    };
    let all: Vec<String> = routes(include_str!("../src/web.rs"), "")
        .chain(routes(include_str!("../src/web_bank.rs"), ""))
        .chain(routes(include_str!("../src/web_billing.rs"), ""))
        .chain(routes(include_str!("../src/web_reading.rs"), ""))
        .chain(routes(include_str!("../src/web_mailbox.rs"), ""))
        .chain(routes(include_str!("../src/api.rs"), "/api/v1"))
        .collect();
    let found = |route: &str| features::area_of_path("books", route).map(|a| a.id);
    let of = |id: &str| all.iter().filter(|r| found(r) == Some(id)).count();
    for route in &all {
        let area = [("/bank", "books.bank"), ("/billing", "books.billing")].into_iter().find(|(path, _)| route.contains(path));
        assert_eq!(found(route), area.map(|(_, id)| id), "{route}");
    }
    assert!(of("books.bank") >= 10 && of("books.billing") == 2, "{all:?}");
}
