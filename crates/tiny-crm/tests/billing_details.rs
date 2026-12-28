//! Billing details of companies and contacts (ADR 40): their own
//! endpoints, the section in the edit forms, and that they go with the
//! record they belong to.

use tiny_crm_client::api::{BillingDetails, CreateCompany, CreateContact};
use tiny_crm_client::TinyCrmClient;

#[tokio::test]
async fn billing_details_round_trip_over_api_and_forms() {
    let path = std::env::temp_dir().join(format!("tiny-crm-billing-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool.clone(),
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let base = format!("http://{addr}");
    let crm = TinyCrmClient::new(base.clone());
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();

    let company = crm.create_company(&CreateCompany { name: "Acme GmbH".into() }).await.unwrap();
    let contact = crm
        .create_contact(&CreateContact {
            name: "Jane Doe".into(),
            company_id: None,
            email: "jane@example.test".into(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap();

    // None saved yet: empty, not an error.
    assert!(crm.company_billing(company.id).await.unwrap().is_empty());

    // API: normalized on save, shape-checked with a code.
    let saved = crm
        .save_company_billing(
            company.id,
            &BillingDetails {
                street: " Industriestr. 7 ".into(),
                country: "de".into(),
                vat_id: "de 123456789".into(),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!((saved.street.as_str(), saved.country.as_str(), saved.vat_id.as_str()), ("Industriestr. 7", "DE", "DE123456789"));
    let err =
        crm.save_contact_billing(contact.id, &BillingDetails { invoice_email: "nope".into(), ..Default::default() }).await.unwrap_err();
    assert!(format!("{err:?}").contains("invoice-email-invalid"), "{err:?}");
    assert!(crm.company_billing(999).await.is_err(), "unknown company");

    // The edit form shows the section and saves it with the name.
    let page = http.get(format!("{base}/companies/{}/edit", company.id)).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("name=\"billing_street\"") && page.contains("value=\"Industriestr. 7\""));
    // Folded, as it is optional (ADR 107); open again when saving failed.
    assert!(page.contains("<details class=\"suite-fold\">"), "{page}");
    let failed = http
        .post(format!("{base}/companies/{}/edit", company.id))
        .form(&[("name", "Acme GmbH"), ("billing_email", "nope"), ("next", "/companies")])
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(failed.contains("<details class=\"suite-fold\" open>"), "{failed}");
    let new_page = http.get(format!("{base}/companies/new")).send().await.unwrap().text().await.unwrap();
    assert!(!new_page.contains("billing_street"), "not on the 'new' form");
    let form =
        |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| format!("{k}={}", tiny_core::web::urlencode(v))).collect::<Vec<_>>().join("&");
    let post = |path: String, body: String| {
        http.post(format!("{base}{path}")).header("content-type", "application/x-www-form-urlencoded").body(body).send()
    };
    let bad = post(
        format!("/companies/{}/edit", company.id),
        form(&[("name", "Acme AG"), ("billing_street", "Neue Str. 1"), ("billing_terms", "viele"), ("next", "/companies")]),
    )
    .await
    .unwrap();
    assert_eq!(bad.status().as_u16(), 200);
    let body = bad.text().await.unwrap();
    assert!(body.contains("payment terms") && body.contains("value=\"Neue Str. 1\""), "error and input kept");
    assert_eq!(crm.list_companies().await.unwrap()[0].name, "Acme GmbH", "nothing saved");

    let ok = post(
        format!("/companies/{}/edit", company.id),
        form(&[
            ("name", "Acme AG"),
            ("billing_street", "Neue Str. 1"),
            ("billing_postcode", "80331"),
            ("billing_city", "München"),
            ("billing_country", "DE"),
            ("billing_email", "rechnung@acme.test"),
            ("billing_terms", "14"),
            ("next", "/companies"),
        ]),
    )
    .await
    .unwrap();
    assert_eq!(ok.status().as_u16(), 303);
    let b = crm.company_billing(company.id).await.unwrap();
    assert_eq!((b.city.as_str(), b.payment_terms_days, b.vat_id.as_str()), ("München", Some(14), ""));

    // Contacts the same way; clearing every field removes the row.
    let ok = post(
        format!("/contacts/{}/edit", contact.id),
        form(&[
            ("name", "Jane Doe"),
            ("company_id", ""),
            ("email", "jane@example.test"),
            ("billing_city", "Leipzig"),
            ("next", "/contacts"),
        ]),
    )
    .await
    .unwrap();
    assert_eq!(ok.status().as_u16(), 303);
    assert_eq!(crm.contact_billing(contact.id).await.unwrap().city, "Leipzig");
    crm.save_contact_billing(contact.id, &BillingDetails::default()).await.unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM billing_details").fetch_one(&pool).await.unwrap();
    assert_eq!(rows, 1, "only the company's left");

    // Deleting the company takes its billing details along.
    crm.delete_company(company.id).await.unwrap();
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM billing_details").fetch_one(&pool).await.unwrap();
    assert_eq!(rows, 0);
    let _ = std::fs::remove_file(&path);
}
