//! Sending invoices by email (ADR 43): through a tiny-crm mailbox, over
//! real HTTP between the two apps, with the fake mail backend behind
//! the CRM. The PDF always, the XML when asked; every attempt logged.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::Arc;

use serde_json::{json, Value};
use tiny_crm_client::api::{BillingDetails, CreateCompany, MailboxInput};
use tiny_crm_client::TinyCrmClient;
use tiny_mail_core::{FakeBackend, MailError};

#[tokio::test]
async fn invoices_go_out_through_a_crm_mailbox() {
    let dir = std::env::temp_dir().join(format!("tiny-orders-send-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // --- tiny-crm with a mailbox on the fake backend ---
    let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let fake = FakeBackend::new();
    fake.add_account("billing", "pw");
    let settings = tiny_crm::mail::MailSettings::for_tests(dir.join("mail")).with_backend(Arc::new(fake.clone()));
    let mailbox = tiny_crm::mail::mailboxes::create(
        &crm_pool,
        settings.secret_key.as_ref(),
        &MailboxInput {
            name: "Tiny Billing".into(),
            address: "billing@example.com".into(),
            enabled: true,
            auth_kind: "password".into(),
            imap_host: "localhost".into(),
            imap_tls: "none".into(),
            imap_user: "billing".into(),
            imap_password: Some("pw".into()),
            imap_folder: "INBOX".into(),
            after_import: "track".into(),
            move_folder: "Archive".into(),
            append_sent: true,
            sent_folder: "Sent".into(),
            smtp_host: "localhost".into(),
            smtp_tls: "none".into(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let (crm_addr, _crm) = tiny_crm::spawn_ephemeral_with_auth(crm_pool, settings, tiny_auth_client::AuthClient::disabled()).await.unwrap();
    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let company = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap();
    crm.save_company_billing(
        company.id,
        &BillingDetails {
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

    // --- tiny-orders, an issued invoice ---
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("orders.db").display()), tiny_orders::migrator()).await.unwrap();
    let mut seller = tiny_orders_api::Seller {
        name: "Tiny GmbH".into(),
        street: "Hauptstr. 1".into(),
        postcode: "10115".into(),
        city: "Berlin".into(),
        country: "DE".into(),
        vat_id: "DE123456789".into(),
        email: "billing@example.com".into(),
        phone: "+49 30 1234567".into(),
        iban: "DE89370400440532013000".into(),
        ..Default::default()
    };
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();
    let (addr, _orders) =
        tiny_orders::spawn_ephemeral(pool.clone(), tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}"))).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let call = |method: reqwest::Method, path: &str, body: Value| {
        let req = http.request(method, format!("{base}/api/v1{path}")).json(&body);
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };
    let (s, draft) = call(reqwest::Method::POST, "/invoices", json!({"crm_company_id": company.id})).await;
    assert_eq!(s, 200, "{draft}");
    let id = draft["id"].as_i64().unwrap();
    let (s, v) = call(
        reqwest::Method::PUT,
        &format!("/invoices/{id}"),
        json!({"crm_company_id": company.id, "currency": "EUR", "tax_case": "standard",
               "service_from": "2026-11-01", "service_to": "2026-11-30", "due_date": "2027-01-03", "note": "",
               "lines": [{"text": "Development", "quantity_milli": 10000, "unit": "h", "unit_price_cents": 9500, "tax": "19"}]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");

    // A draft isn't sent.
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/send"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("invoice-send-not-issued")));
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/issue"), json!({})).await;
    assert_eq!(s, 200, "{v}");

    // No mailbox chosen yet.
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/send"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("invoice-send-no-mailbox")));
    let page = http.get(format!("{base}/invoices/{id}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("no mailbox has been chosen for them"), "the page says why");

    // The settings page lists the CRM's mailboxes.
    let page = http.get(format!("{base}/settings")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Tiny Billing &lt;billing@example.com&gt;") || page.contains("Tiny Billing <billing@example.com>"), "{page}");
    seller.send_mailbox_id = Some(mailbox.id);
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();

    // Sent to the buyer's invoice email: the PDF only, no buyer reference.
    let (s, sent) = call(reqwest::Method::POST, &format!("/invoices/{id}/send"), json!({})).await;
    assert_eq!(s, 200, "{sent}");
    assert_eq!((sent["ok"].as_bool(), sent["to_email"].as_str()), (Some(true), Some("rechnung@acme.test")));
    let mails = fake.sent();
    assert_eq!(mails.len(), 1);
    let mail = &mails[0].1;
    assert_eq!(mail.to, vec!["rechnung@acme.test".to_string()]);
    assert!(mail.from.contains("billing@example.com"));
    assert!(mail.subject.contains("RE-") && mail.subject.contains("Tiny GmbH"), "German subject: {}", mail.subject);
    assert!(mail.body.contains("1.130,50 EUR") && mail.body.contains("zahlbar bis zum 03.01.2027"), "{}", mail.body);
    assert_eq!(mail.attachments.len(), 1);
    assert!(mail.attachments[0].filename.ends_with(".pdf") && mail.attachments[0].data.starts_with(b"%PDF-"));
    assert_eq!(fake.folder_raw("billing", "Sent").len(), 1, "a copy in Sent");

    // Again, elsewhere, with the XML.
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/send"), json!({"to": "ap@acme.test", "include_xml": true})).await;
    assert_eq!(s, 200, "{v}");
    let mails = fake.sent();
    let names: Vec<&str> = mails[1].1.attachments.iter().map(|a| a.filename.as_str()).collect();
    assert!(names.len() == 2 && names[1].ends_with(".xml"), "{names:?}");

    // A refused mail: logged, said, the invoice stays as it was.
    fake.fail_next_sends(vec![MailError::Rejected("550 mailbox unavailable".into())]);
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/send"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("invoice-send-failed")));
    assert!(v["error"].as_str().unwrap().contains("550"), "{v}");
    let (_, detail) = call(reqwest::Method::GET, &format!("/invoices/{id}"), Value::Null).await;
    let sends = detail["sends"].as_array().unwrap();
    assert_eq!(sends.len(), 3);
    assert_eq!((sends[2]["ok"].as_bool(), detail["status"].as_str()), (Some(false), Some("sent")));

    // The page: the log and "Send again".
    let page = http.get(format!("{base}/invoices/{id}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Send again") && page.contains("ap@acme.test") && page.contains("550 mailbox unavailable"));
    let r = http
        .post(format!("{base}/web/invoices/{id}/send"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("to=rechnung%40acme.test")
        .send()
        .await
        .unwrap();
    assert_eq!(r.headers()["location"], format!("/invoices/{id}?notice=mailed").as_str());
    assert_eq!(fake.sent().len(), 3, "the refused one never went out");
    let _ = std::fs::remove_dir_all(&dir);
}
