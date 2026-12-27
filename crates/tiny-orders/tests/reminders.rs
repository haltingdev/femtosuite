//! Payment reminders (plan reminders-recurring.md, R1, R2): overdue
//! invoices with an open amount are listed; each level goes out once,
//! through the seller's CRM mailbox, with the open amount, a new
//! deadline and the invoice PDF; a paid invoice leaves the list.

#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::Arc;

use serde_json::{json, Value};
use tiny_crm_client::api::{BillingDetails, CreateCompany, MailboxInput};
use tiny_crm_client::TinyCrmClient;
use tiny_mail_core::FakeBackend;

#[tokio::test]
async fn overdue_invoices_get_three_reminder_levels() {
    let dir = std::env::temp_dir().join(format!("tiny-orders-remind-{}", std::process::id()));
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
               "service_from": "2026-11-01", "service_to": "2026-11-30", "due_date": "2026-01-15", "note": "",
               "lines": [{"text": "Development", "quantity_milli": 10000, "unit": "h", "unit_price_cents": 9500, "tax": "19"}]}),
    )
    .await;
    assert_eq!(s, 200, "{v}");

    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/issue"), json!({})).await;
    assert_eq!(s, 200, "{v}");
    seller.send_mailbox_id = Some(mailbox.id);
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();

    // A partial payment: the reminder asks for the rest.
    let (s, v) =
        call(reqwest::Method::POST, &format!("/invoices/{id}/payments"), json!({"paid_on": "2026-02-01", "amount_cents": 30050})).await;
    assert_eq!(s, 200, "{v}");

    let (s, overdue) = call(reqwest::Method::GET, "/invoices/overdue", Value::Null).await;
    assert_eq!(s, 200, "{overdue}");
    assert_eq!(overdue.as_array().unwrap().len(), 1, "{overdue}");
    assert_eq!(overdue[0]["open_cents"], 83000);
    assert_eq!((overdue[0]["last_level"].as_i64(), overdue[0]["next_level"].as_i64()), (Some(0), Some(1)));

    // The suite's dates (ADR 82) have it on the day it is due.
    let (s, due) = call(reqwest::Method::GET, "/dates?from=2026-01-15&to=2026-01-15", Value::Null).await;
    assert_eq!((s, due["app"].as_str()), (200, Some("orders")), "{due}");
    assert_eq!(due["dates"].as_array().unwrap().len(), 1, "{due}");
    let date = &due["dates"][0];
    assert_eq!((date["kind"].as_str(), date["date"].as_str()), (Some("invoice"), Some("2026-01-15")));
    assert!(date["title"].as_str().unwrap().ends_with(" · Acme GmbH"), "{date}");
    assert_eq!(date["path"], format!("/invoices/{id}"));
    assert_eq!(call(reqwest::Method::GET, "/dates?from=2026-01-16&to=2026-12-31", Value::Null).await.1["dates"], json!([]));

    // The invoice list links to the reminders with the count; the page
    // offers the first level.
    let list = http.get(format!("{base}/invoices")).send().await.unwrap().text().await.unwrap();
    assert!(list.contains("href=\"/reminders\"") && list.contains(">1</span>"), "{list}");
    let page = http.get(format!("{base}/reminders")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Send payment reminder") && page.contains("830.00"), "{page}");

    // The last reminder's deadline (7 days) has passed: age what was sent.
    let age = || async {
        sqlx::query("UPDATE invoice_sends SET sent_at = strftime('%Y-%m-%dT%H:%M:%fZ', sent_at, '-8 days') WHERE invoice_id = ?")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    };
    let press = |level: i64| {
        let req = http
            .post(format!("{base}/web/invoices/{id}/remind"))
            .header("content-type", "application/x-www-form-urlencoded")
            .body(format!("level={level}"));
        async move { req.send().await.unwrap() }
    };

    // Level 1 from the page: a redirect with the notice, the mail in German.
    assert!(page.contains("name=\"level\" value=\"1\""), "the form names the level it sends: {page}");
    let r = press(1).await;
    assert_eq!(r.status(), 303);
    assert_eq!(r.headers()["location"], "/reminders?sent=1");
    let mails = fake.sent();
    assert_eq!(mails.len(), 1);
    let mail = &mails[0].1;
    assert_eq!(mail.to, vec!["rechnung@acme.test".to_string()]);
    assert!(mail.subject.starts_with("Zahlungserinnerung zur Rechnung RE-"), "{}", mail.subject);
    assert!(mail.body.contains("830,00 EUR") && mail.body.contains("am 15.01.2026 fällig"), "{}", mail.body);
    assert!(mail.body.contains("gegenstandslos"));
    assert_eq!(mail.attachments.len(), 1);
    assert!(mail.attachments[0].data.starts_with(b"%PDF-"));
    let page = http.get(format!("{base}/reminders?sent=1")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("The payment reminder was sent."), "{page}");
    assert!(page.contains("next level after") && !page.contains("Send 1st dunning notice"), "no button before the deadline: {page}");

    // The same request again (a double click, a reload) sends nothing:
    // level 1 is no longer the next one.
    let again = press(1).await;
    assert_eq!(again.status(), 200);
    assert!(again.text().await.unwrap().contains("already been sent"));
    // Nor does the next level go out before the reminder's deadline.
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/remind"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-too-early")), "{v}");
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/remind"), json!({"expected_level": 2})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-too-early")), "{v}");
    assert_eq!(fake.sent().len(), 1, "nothing escalated");

    // Eight days later the next level is offered; a stale level is still refused.
    age().await;
    let page = http.get(format!("{base}/reminders")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("Send 1st dunning notice") && page.contains("name=\"level\" value=\"2\""), "{page}");
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/remind"), json!({"expected_level": 1})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-level-changed")), "{v}");
    assert_eq!(fake.sent().len(), 1);

    // Two requests at once send one mail: the level is claimed first.
    let path = format!("/invoices/{id}/remind");
    let (a, b) = tokio::join!(call(reqwest::Method::POST, &path, json!({})), call(reqwest::Method::POST, &path, json!({})));
    let mut statuses = [a.0, b.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 400], "{a:?} {b:?}");
    let lost = if a.0 == 400 { &a.1 } else { &b.1 };
    assert!(matches!(lost["code"].as_str(), Some("reminder-in-progress" | "reminder-too-early")), "{lost}");
    assert_eq!(fake.sent().len(), 2, "level 2 went out once");
    assert!(fake.sent().last().unwrap().1.subject.starts_with("1. Mahnung"));

    // A claim alone holds the level; a failed send gives it back.
    assert!(!tiny_orders::db::claim_reminder(&pool, id, 2).await.unwrap(), "level 2 is taken for good");
    assert!(tiny_orders::db::claim_reminder(&pool, id, 3).await.unwrap());
    age().await;
    let (s, v) = call(reqwest::Method::POST, &path, json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-in-progress")), "{v}");
    tiny_orders::db::release_reminder(&pool, id, 3).await.unwrap();

    // Level 3 over the API, then nothing more.
    let (s, v) = call(reqwest::Method::POST, &path, json!({"expected_level": 3})).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["reminder_level"], 3);
    assert!(fake.sent().last().unwrap().1.subject.starts_with("2. Mahnung"));
    age().await;
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/remind"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-all-sent")));
    assert_eq!(fake.sent().len(), 3);

    // The invoice page logs each level.
    let page = http.get(format!("{base}/invoices/{id}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("payment reminder") && page.contains("2nd dunning notice"), "{page}");

    // Paid in full: off the list, and no reminder.
    let (s, v) =
        call(reqwest::Method::POST, &format!("/invoices/{id}/payments"), json!({"paid_on": "2026-03-01", "amount_cents": 83000})).await;
    assert_eq!(s, 200, "{v}");
    let (_, overdue) = call(reqwest::Method::GET, "/invoices/overdue", Value::Null).await;
    assert_eq!(overdue.as_array().unwrap().len(), 0);
    assert_eq!(call(reqwest::Method::GET, "/dates?from=2026-01-15&to=2026-01-15", Value::Null).await.1["dates"], json!([]));
    let (s, v) = call(reqwest::Method::POST, &format!("/invoices/{id}/remind"), json!({})).await;
    assert_eq!((s, v["code"].as_str()), (400, Some("reminder-not-overdue")));
}
