//! Sending quotes by email (plan quotes.md, step 2): through a tiny-crm
//! mailbox like invoices (ADR 43), a draft finalised on the way, every
//! attempt logged.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::Arc;

use reqwest::Method;
use serde_json::{json, Value};
use tiny_crm_client::api::{BillingDetails, CreateCompany, CreateContact, CreateDeal, MailboxInput};
use tiny_crm_client::TinyCrmClient;
use tiny_mail_core::{FakeBackend, MailError};

#[tokio::test]
async fn quotes_go_out_through_a_crm_mailbox() {
    let dir = std::env::temp_dir().join(format!("tiny-orders-quote-send-{}", std::process::id()));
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

    let contact = crm
        .create_contact(&CreateContact {
            name: "Erika Kern".into(),
            company_id: Some(company.id),
            email: "erika@acme.test".into(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap();

    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("orders.db").display()), tiny_orders::migrator()).await.unwrap();
    let mut seller = tiny_orders_api::Seller { name: "Tiny GmbH".into(), ..Default::default() };
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();
    let (addr, _orders) =
        tiny_orders::spawn_ephemeral(pool.clone(), tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}"))).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let call = |method: Method, path: String, body: Value| {
        let req = http.request(method, format!("{base}/api/v1{path}")).json(&body);
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };
    let draft = |contact: Option<i64>, lines: Value| {
        let call = &call;
        async move {
            let (_, q) = call(Method::POST, "/quotes".into(), json!({"crm_company_id": company.id, "crm_contact_id": contact})).await;
            let id = q["id"].as_i64().unwrap();
            let body = json!({"crm_company_id": company.id, "crm_contact_id": contact, "title": "Relaunch", "currency": "EUR",
                              "tax_case": "standard", "valid_until": "2099-01-31", "lines": lines});
            let (status, q) = call(Method::PUT, format!("/quotes/{id}"), body).await;
            assert_eq!(status, 200, "{q}");
            id
        }
    };
    let work = || json!([{"text": "Development", "quantity_milli": 10000, "unit": "h", "unit_price_cents": 9500, "tax": "19"}]);

    // What can be checked is checked before the draft is finalised.
    let id = draft(None, work()).await;
    let send = format!("/quotes/{id}/send");
    let (status, e) = call(Method::POST, send.clone(), json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("invoice-send-no-mailbox")));
    seller.send_mailbox_id = Some(mailbox.id);
    tiny_orders::db::save_seller(&pool, &seller).await.unwrap();
    let (status, e) = call(Method::POST, send.clone(), json!({"to": "nobody"})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("email-invalid")));
    let empty = draft(None, json!([])).await;
    let (status, e) = call(Method::POST, format!("/quotes/{empty}/send"), json!({"to": "a@acme.test"})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-lines-required")));
    let (_, q) = call(Method::GET, format!("/quotes/{id}"), json!({})).await;
    assert_eq!(q["status"], "draft", "a mail that can't go out finalises nothing");

    // A draft is finalised and sent; without a contact, to the company.
    let (status, sent) = call(Method::POST, send.clone(), json!({})).await;
    assert_eq!((status, sent["to_email"].as_str()), (200, Some("rechnung@acme.test")), "{sent}");
    let (_, q) = call(Method::GET, format!("/quotes/{id}"), json!({})).await;
    let number = q["number"].as_str().unwrap().to_string();
    assert_eq!((q["status"].as_str(), q["sends"].as_array().unwrap().len()), (Some("open"), 1));
    let mails = fake.sent();
    let mail = &mails[0].1;
    assert_eq!(mail.subject, format!("Angebot {number} von Tiny GmbH"));
    assert!(mail.body.contains("1.130,50 EUR") && mail.body.contains("gilt bis zum 31.01.2099"), "{}", mail.body);
    assert!(!mail.body.contains("E-Rechnung"));
    assert_eq!(mail.attachments.len(), 1);
    assert!(mail.attachments[0].filename == format!("{number}.pdf") && mail.attachments[0].data.starts_with(b"%PDF-"));

    // The contact asked for the quote, so it goes to them.
    let personal = draft(Some(contact.id), work()).await;
    let (_, sent) = call(Method::POST, format!("/quotes/{personal}/send"), json!({})).await;
    assert_eq!(sent["to_email"], "erika@acme.test");
    let page = http.get(format!("{base}/quotes/{personal}")).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("value=\"erika@acme.test\"") && page.contains("Send again"));

    // Its deal moves on to "proposal" if asked to, and never back.
    for (stage, updated, after) in [("lead", Some(true), "proposal"), ("won", None, "won")] {
        let deal = CreateDeal { title: "Relaunch".into(), contact_id: None, value_cents: 0, currency: "EUR".into(), stage: stage.into() };
        let deal = crm.create_deal(&deal).await.unwrap().id;
        sqlx::query("UPDATE quotes SET crm_deal_id = ?1 WHERE id = ?2").bind(deal).bind(personal).execute(&pool).await.unwrap();
        let path = format!("/quotes/{personal}/send");
        let (_, sent) = call(Method::POST, path.clone(), json!({})).await;
        assert!(sent.get("deal_updated").is_none());
        assert_eq!(crm.list_deals_by_ids(&[deal]).await.unwrap()[0].stage, stage);
        let (_, sent) = call(Method::POST, path, json!({"update_deal": true})).await;
        assert_eq!(sent["deal_updated"].as_bool(), updated, "{sent}");
        assert_eq!(crm.list_deals_by_ids(&[deal]).await.unwrap()[0].stage, after);
    }

    // Refused: logged, said, the quote stays open, and it can go again.
    fake.fail_next_sends(vec![MailError::Rejected("550 mailbox unavailable".into())]);
    let r = http
        .post(format!("{base}/web/quotes/{id}/send"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("to=other%40acme.test")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let page = r.text().await.unwrap();
    assert!(page.contains("the quote was not sent") && page.contains("550") && page.contains("value=\"other@acme.test\""));
    let (_, q) = call(Method::GET, format!("/quotes/{id}"), json!({})).await;
    assert_eq!((q["status"].as_str(), q["sends"][1]["ok"].as_bool()), (Some("open"), Some(false)));
    assert_eq!(call(Method::POST, send.clone(), json!({})).await.0, 200);

    // Declined: not sent any more. Accepted: a copy can go out.
    call(Method::POST, format!("/quotes/{id}/answer"), json!({"answer": "declined"})).await;
    let (status, e) = call(Method::POST, send, json!({})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-send-status")));
    call(Method::POST, format!("/quotes/{personal}/answer"), json!({"answer": "accepted"})).await;
    assert_eq!(call(Method::POST, format!("/quotes/{personal}/send"), json!({})).await.0, 200);
    let expired: i64 = sqlx::query_scalar(
        "INSERT INTO quotes (number, status, currency, tax_case, valid_until, snapshot, finalised_on)
         VALUES ('AN-2020-0001', 'open', 'EUR', 'standard', '2020-02-01', '{}', '2020-01-01') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let (status, e) = call(Method::POST, format!("/quotes/{expired}/send"), json!({"to": "a@acme.test"})).await;
    assert_eq!((status, e["code"].as_str()), (400, Some("quote-send-expired")));
    let _ = std::fs::remove_dir_all(&dir);
}
