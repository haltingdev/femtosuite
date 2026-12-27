//! Invoices with lines and tax (ADR 39): the migration of existing
//! invoices, the lock on issued lines, and the web editor end to end
//! against a real tiny-crm.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::borrow::Cow;
use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use tiny_crm::orders::OrdersLink;
use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::{CreateCompany, CreateContact};
use tiny_crm_client::TinyCrmClient;
use tiny_orders::crm::CrmLink;

fn temp_path(tag: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("tiny-orders-lines-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

async fn pool_at(path: &std::path::Path) -> sqlx::SqlitePool {
    let options = SqliteConnectOptions::from_str(&format!("sqlite:{}", path.display())).unwrap().create_if_missing(true).foreign_keys(true);
    SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap()
}

#[tokio::test]
async fn existing_invoices_get_one_line_and_issued_lines_are_locked() {
    let path = temp_path("migrate");
    let pool = pool_at(&path).await;
    let full = tiny_orders::migrator();
    let mut before = tiny_orders::migrator();
    before.migrations = Cow::Owned(full.migrations[..7].to_vec());
    before.run(&pool).await.unwrap();

    sqlx::query(
        "INSERT INTO orders (id, external_id, customer_email, ordered_at, total_cents, currency, crm_contact_id)
         VALUES (1, 'A-1', 'a@example.com', '2026-05-01', 10000, 'EUR', 4),
                (2, 'A-2', 'b@example.com', '2026-05-02', 5000, 'USD', NULL)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO invoices (id, order_id, number, status, amount_cents, issued_at, due_date)
         VALUES (1, 1, NULL, 'draft', 10000, NULL, '2026-06-01'),
                (2, 2, 'INV-2026-0001', 'sent', 5000, '2026-05-03', '2026-06-02')",
    )
    .execute(&pool)
    .await
    .unwrap();

    full.run(&pool).await.unwrap();

    let draft = tiny_orders::db::get_invoice(&pool, 1).await.unwrap();
    assert_eq!((draft.tax_case.as_str(), draft.net_cents, draft.tax_cents, draft.amount_cents), ("standard", 10000, 1900, 11900));
    assert_eq!((draft.crm_contact_id, draft.currency.as_str()), (Some(4), "EUR"), "recipient and currency from the order");
    let issued = tiny_orders::db::get_invoice(&pool, 2).await.unwrap();
    assert_eq!((issued.tax_case.as_str(), issued.amount_cents, issued.currency.as_str()), ("legacy", 5000, "USD"), "issued amounts stay");
    let lines = tiny_orders::db::invoice_lines(&pool, 2).await.unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].text.as_str(), lines[0].tax_category.as_str(), lines[0].net_cents), ("Order A-2", "O", 5000));

    // GoBD: the database itself refuses to touch an issued invoice's lines.
    for sql in [
        "UPDATE invoice_lines SET net_cents = 1 WHERE invoice_id = 2",
        "DELETE FROM invoice_lines WHERE invoice_id = 2",
        "INSERT INTO invoice_lines (invoice_id, position, text, quantity_milli, unit, unit_price_cents, tax_category, net_cents)
         VALUES (2, 2, 'x', 1000, 'flat', 1, 'S', 1)",
    ] {
        assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
    }
    // A draft's lines change freely.
    sqlx::query("UPDATE invoice_lines SET net_cents = 1 WHERE invoice_id = 1").execute(&pool).await.unwrap();

    // Search still finds invoices; an invoice without an order is fine.
    sqlx::query("UPDATE invoices SET order_id = NULL WHERE id = 1").execute(&pool).await.unwrap();
    let hits = tiny_orders::api::search_records(&pool, &tiny_core::search::SearchParams { q: "INV-2026".into(), ..Default::default() })
        .await
        .unwrap();
    assert_eq!(hits.hits.iter().map(|h| h.path.as_str()).collect::<Vec<_>>(), ["/invoices/2"]);
    let _ = std::fs::remove_file(&path);
}

/// A form body from pairs.
fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", tiny_core::web::urlencode(k), tiny_core::web::urlencode(v))).collect::<Vec<_>>().join("&")
}

#[tokio::test]
async fn the_editor_saves_lines_and_issues_with_a_snapshot() {
    // A real tiny-crm with a company and a contact.
    let crm_path = temp_path("crm");
    let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", crm_path.display()), tiny_crm::migrator()).await.unwrap();
    let (crm_addr, _crm) =
        tiny_crm::spawn_ephemeral(crm_pool, ProjectsLink::new("http://127.0.0.1:1"), OrdersLink::new("http://127.0.0.1:1")).await.unwrap();
    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let company = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap();
    crm.create_contact(&CreateContact {
        name: "Jane Doe".into(),
        company_id: Some(company.id),
        email: "jane@acme.example".into(),
        phone: String::new(),
        notes: String::new(),
    })
    .await
    .unwrap();

    let path = temp_path("web");
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_orders::migrator()).await.unwrap();
    let (addr, _h) = tiny_orders::spawn_ephemeral(pool.clone(), CrmLink::new(format!("http://{crm_addr}"))).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let post = |path: String, body: String| {
        http.post(format!("{base}{path}"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept-language", "de")
            .body(body)
            .send()
    };

    // "New invoice" picks the company from tiny-crm.
    let page = http.get(format!("{base}/invoices/new")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Acme GmbH") && page.contains("Jane Doe · Acme GmbH"), "pickers from tiny-crm");
    let r = post("/invoices/new".into(), form(&[("crm_company_id", &company.id.to_string()), ("crm_contact_id", ""), ("currency", "eur")]))
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 303);
    let location = r.headers()["location"].to_str().unwrap().to_string();
    let id: i64 = location.trim_start_matches("/invoices/").parse().unwrap();

    let company_id = company.id.to_string();
    let header = |intent: &'static str| {
        vec![
            ("crm_company_id", company_id.clone()),
            ("crm_contact_id", String::new()),
            ("currency", "EUR".to_string()),
            ("tax_case", "standard".to_string()),
            ("service_from", "2026-11-01".to_string()),
            ("service_to", "2026-11-30".to_string()),
            ("due_date", "2026-12-31".to_string()),
            ("note", "Zahlbar in 14 Tagen.".to_string()),
            ("intent", intent.to_string()),
        ]
    };
    let line = |i: usize, text: &str, qty: &str, unit: &str, price: &str, tax: &str, reason: &str| {
        [("text", text), ("quantity", qty), ("unit", unit), ("price", price), ("tax", tax), ("reason", reason)]
            .into_iter()
            .map(|(k, v)| (format!("l{i}_{k}"), v.to_string()))
            .collect::<Vec<_>>()
    };
    let body = |pairs: Vec<(String, String)>| {
        pairs
            .iter()
            .map(|(k, v)| format!("{}={}", tiny_core::web::urlencode(k), tiny_core::web::urlencode(v)))
            .collect::<Vec<_>>()
            .join("&")
    };
    let mut pairs: Vec<(String, String)> = header("save").into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    pairs.extend(line(0, "Beratung", "2,5", "h", "95,00", "19", ""));
    pairs.extend(line(1, "Fachbuch", "1", "pcs", "19,99", "7", ""));
    pairs.extend(line(2, "Schulung", "1", "day", "400", "exempt", ""));
    pairs.extend(line(3, "", "", "h", "", "19", "")); // a blank row is dropped

    // A bad quantity shows the form again, in German, with the input kept.
    let mut bad = pairs.clone();
    bad.iter_mut().find(|(k, _)| k == "l1_quantity").unwrap().1 = "1,2345".into();
    let r = post(format!("/invoices/{id}"), body(bad)).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    let page = r.text().await.unwrap();
    assert!(page.contains("Position 2: Die Menge"), "localized error naming the line");
    assert!(page.contains("value=\"1,2345\""), "input kept");
    assert!(tiny_orders::db::invoice_lines(&pool, id).await.unwrap().is_empty(), "nothing saved");

    // Saving stores lines, tax and totals.
    let r = post(format!("/invoices/{id}"), body(pairs.clone())).await.unwrap();
    assert_eq!(r.headers()["location"], format!("/invoices/{id}?notice=saved").as_str());
    let lines = tiny_orders::db::invoice_lines(&pool, id).await.unwrap();
    assert_eq!(lines.len(), 3);
    assert_eq!((lines[0].quantity_milli, lines[0].net_cents), (2500, 23750));
    assert_eq!((lines[2].tax_category.as_str(), lines[2].tax_rate_bp), ("E", 0));
    let inv = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!((inv.net_cents, inv.tax_cents), (23750 + 1999 + 40000, 4513 + 140));

    // The page shows the German numbers back.
    let page = http.get(format!("{base}/invoices/{id}")).header("accept-language", "de").send().await.unwrap().text().await.unwrap();
    assert!(page.contains("value=\"2,5\"") && page.contains("value=\"95,00\""), "German decimals in the inputs");
    assert!(page.contains("USt. 19 %") && page.contains("USt. 7 %"), "tax groups");

    // Issuing checks the exempt line's reason first.
    pairs.retain(|(k, _)| k != "intent");
    pairs.push(("intent".into(), "issue".into()));
    let r = post(format!("/invoices/{id}"), body(pairs.clone())).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.text().await.unwrap().contains("Position 3 ist steuerfrei"));
    assert_eq!(tiny_orders::db::get_invoice(&pool, id).await.unwrap().status, "draft");

    pairs.iter_mut().find(|(k, _)| k == "l2_reason").unwrap().1 = "§ 4 Nr. 21 UStG".into();
    // Then the seller's details (ADR 40), named in German.
    let r = post(format!("/invoices/{id}"), body(pairs.clone())).await.unwrap();
    assert!(r.text().await.unwrap().contains("Beim Rechnungssteller fehlt noch der Firmenname"));
    tiny_orders::db::save_seller(
        &pool,
        &tiny_orders_api::Seller {
            name: "Tiny GmbH".into(),
            street: "Hauptstr. 1".into(),
            postcode: "10115".into(),
            city: "Berlin".into(),
            country: "DE".into(),
            tax_number: "27/123/45678".into(),
            email: "billing@tiny.test".into(),
            phone: "+49 30 1234567".into(),
            iban: "DE89370400440532013000".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    // Then the buyer's billing details from tiny-crm.
    let r = post(format!("/invoices/{id}"), body(pairs.clone())).await.unwrap();
    assert!(r.text().await.unwrap().contains("vollständige Rechnungsanschrift"));
    crm.save_company_billing(
        company.id,
        &tiny_crm_client::api::BillingDetails {
            street: "Industriestr. 7".into(),
            postcode: "80331".into(),
            city: "München".into(),
            country: "DE".into(),
            invoice_email: "rechnung@acme.test".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let r = post(format!("/invoices/{id}"), body(pairs.clone())).await.unwrap();
    assert_eq!(r.headers()["location"], format!("/invoices/{id}?notice=issued").as_str());
    let inv = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!(inv.status, "sent");
    assert!(inv.number.as_deref().unwrap().starts_with("RE-"));
    assert!(inv.snapshot.as_deref().unwrap().contains("Acme GmbH"), "recipient kept on issue");
    let snapshot = inv.snapshot.as_deref().unwrap();
    assert!(snapshot.contains("Industriestr. 7") && snapshot.contains("27/123/45678"), "both parties kept: {snapshot}");

    // Issued: read-only, the form is gone; posting it changes nothing.
    let page = http.get(format!("{base}/invoices/{id}")).send().await.unwrap().text().await.unwrap();
    assert!(!page.contains("name=\"intent\"") && page.contains("Acme GmbH"));
    assert!(page.contains("80331 München") && page.contains("Hauptstr. 1"), "the parties from the snapshot");

    // The e-invoice (ADR 41): CII to XRechnung, from the snapshot.
    let r = http.get(format!("{base}/invoices/{id}/xrechnung.xml")).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.headers()["content-disposition"].to_str().unwrap().contains(".xml"));
    let xml = r.text().await.unwrap();
    for part in [
        "urn:xeinkauf.de:kosit:xrechnung_3.0",
        "<ram:TypeCode>380</ram:TypeCode>",
        "<ram:BuyerReference>n/a</ram:BuyerReference>",
        "<ram:ID schemeID=\"FC\">27/123/45678</ram:ID>",
        "<ram:URIID schemeID=\"EM\">rechnung@acme.test</ram:URIID>",
        "<ram:CategoryCode>E</ram:CategoryCode>",
        "<ram:ExemptionReason>§ 4 Nr. 21 UStG</ram:ExemptionReason>",
        "<ram:IBANID>DE89370400440532013000</ram:IBANID>",
        "<ram:DuePayableAmount>",
    ] {
        assert!(xml.contains(part), "{part} missing in {xml}");
    }
    let r = http.get(format!("{base}/invoices/{id}/invoice.pdf")).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["content-type"].to_str().unwrap()), (200, "application/pdf"));
    let pdf = r.bytes().await.unwrap();
    assert!(pdf.starts_with(b"%PDF-") && String::from_utf8_lossy(&pdf).contains("xrechnung.xml"), "ZUGFeRD PDF with the XML inside");
    assert!(xml.contains(&format!("<ram:GrandTotalAmount>{}</ram:GrandTotalAmount>", tiny_orders::einvoice::amount(inv.amount_cents))));
    let drafts =
        tiny_orders::db::create_invoice(&pool, &tiny_orders_api::CreateInvoice { crm_company_id: Some(company.id), ..Default::default() })
            .await
            .unwrap();
    let r = http.get(format!("{base}/invoices/{}/xrechnung.xml", drafts.id)).send().await.unwrap();
    assert_eq!(r.status().as_u16(), 404, "drafts have no e-invoice");
    // An edit from before it was issued isn't saved, and the page says so.
    let r = post(format!("/invoices/{id}"), body(pairs)).await.unwrap();
    assert_eq!(r.status().as_u16(), 200);
    assert!(r.text().await.unwrap().contains("ist kein Entwurf mehr"));
    assert_eq!(tiny_orders::db::invoice_lines(&pool, id).await.unwrap().len(), 3);

    // Paid: a payment of the whole amount (plan B19).
    let r = post(format!("/web/invoices/{id}/status"), form(&[("status", "paid")])).await.unwrap();
    assert_eq!(r.headers()["location"], format!("/invoices/{id}?notice=paid").as_str());
    let payments = tiny_orders::db::payments(&pool, id).await.unwrap();
    assert_eq!(payments.iter().map(|p| p.amount_cents).collect::<Vec<_>>(), vec![inv.amount_cents]);
    // Cancelled after payment: a full credit note, and the amount is
    // owed back until a refund is recorded (B11, B21).
    let r = post(format!("/web/invoices/{id}/status"), form(&[("status", "cancelled")])).await.unwrap();
    assert_eq!(r.status().as_u16(), 303);
    let paid = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!(paid.status, "cancelled");
    let credits = tiny_orders::db::credit_notes_of(&pool, id).await.unwrap();
    assert_eq!(credits.len(), 1);
    let credit = &credits[0];
    assert!(credit.number.as_deref().unwrap().starts_with("GS-"), "{:?}", credit.number);
    assert_eq!((credit.status.as_str(), credit.amount_cents), ("sent", inv.amount_cents));
    let balance = tiny_orders::db::balance(&pool, &paid).await.unwrap().unwrap();
    assert_eq!(balance.open_cents, -inv.amount_cents, "owed back");
    let r = http.get(format!("{base}/invoices/{}/xrechnung.xml", credit.id)).send().await.unwrap();
    let credit_xml = r.text().await.unwrap();
    assert!(credit_xml.contains("<ram:TypeCode>381</ram:TypeCode>"), "a credit note");
    assert!(credit_xml.contains(&format!("<ram:IssuerAssignedID>{}</ram:IssuerAssignedID>", paid.number.as_deref().unwrap())));
    let refund = tiny_orders_api::RecordPayment { paid_on: "2026-12-21".into(), amount_cents: -inv.amount_cents, note: String::new() };
    tiny_orders::db::record_payment(&pool, id, &refund, "test").await.unwrap();
    let paid = tiny_orders::db::get_invoice(&pool, id).await.unwrap();
    assert_eq!(paid.status, "cancelled");
    assert_eq!(tiny_orders::db::balance(&pool, &paid).await.unwrap().unwrap().open_cents, 0);
    // A second full credit note: nothing left to take back.
    let r = post(format!("/web/invoices/{id}/status"), form(&[("status", "cancelled")])).await.unwrap();
    assert_eq!(r.status().as_u16(), 303, "already cancelled: nothing happens");
    assert_eq!(tiny_orders::db::credit_notes_of(&pool, id).await.unwrap().len(), 1);

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&crm_path);
}
