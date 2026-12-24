//! The org logo on invoices (plan settings.md, step 6): issuing copies
//! the logo from tiny-auth into tiny-orders and the snapshot names it,
//! so an issued invoice keeps its logo when the org changes or removes
//! it (ADR 40). tiny-auth is faked by a local server whose logo the test
//! swaps; tiny-crm is real, for the recipient.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use std::sync::{Arc, Mutex};

use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde_json::{json, Value};
use tiny_crm_client::api::{BillingDetails, CreateCompany};
use tiny_crm_client::TinyCrmClient;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

type Logo = Arc<Mutex<Option<(&'static str, Vec<u8>)>>>;

/// A tiny-auth with one admin and a logo the test can change.
async fn fake_auth(logo: Logo) -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        if token != ADMIN {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(axum::Json(json!({"user": {"id": 1, "email": "admin@example.com", "name": "Admin",
            "role": "admin", "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": []},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let app = axum::Router::new().route("/api/v1/session", get(session)).route(
        "/api/v1/org/logo",
        get(move || {
            let logo = logo.clone();
            async move {
                match logo.lock().unwrap().clone() {
                    Some((content_type, bytes)) => ([(header::CONTENT_TYPE, content_type)], bytes).into_response(),
                    None => StatusCode::NOT_FOUND.into_response(),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

fn svg(fill: &str) -> Vec<u8> {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="{fill}"/></svg>"#)
        .into_bytes()
}

#[tokio::test]
async fn issued_invoices_keep_the_logo_they_were_issued_with() {
    let dir = std::env::temp_dir().join(format!("tiny-orders-logo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // tiny-crm with a company that has billing details.
    let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let settings = tiny_crm::mail::MailSettings::for_tests(dir.join("mail"));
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

    // tiny-orders behind the fake tiny-auth.
    let logo: Logo = Arc::new(Mutex::new(Some(("image/svg+xml", svg("#2f3a4a")))));
    let auth_url = fake_auth(logo.clone()).await;
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("orders.db").display()), tiny_orders::migrator()).await.unwrap();
    let seller = tiny_orders_api::Seller {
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
    let (addr, _orders) = tiny_orders::spawn_ephemeral_with_auth(
        pool.clone(),
        tiny_orders::crm::CrmLink::new(format!("http://{crm_addr}")),
        tiny_auth_client::AuthClient::new(auth_url.clone(), auth_url),
    )
    .await
    .unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();
    let issue = || {
        let (http, base) = (http.clone(), base.clone());
        async move {
            let call = |method: reqwest::Method, path: String, body: Value| {
                http.request(method, format!("{base}/api/v1{path}")).bearer_auth(ADMIN).json(&body).send()
            };
            let draft: Value =
                call(reqwest::Method::POST, "/invoices".into(), json!({"crm_company_id": company.id})).await.unwrap().json().await.unwrap();
            let id = draft["id"].as_i64().expect("a draft");
            let r = call(
                reqwest::Method::PUT,
                format!("/invoices/{id}"),
                json!({"crm_company_id": company.id, "currency": "EUR", "tax_case": "standard",
                       "service_from": "2026-11-01", "service_to": "2026-11-30", "due_date": "2027-01-03", "note": "",
                       "lines": [{"text": "Development", "quantity_milli": 1000, "unit": "h", "unit_price_cents": 9500, "tax": "19"}]}),
            )
            .await
            .unwrap();
            assert_eq!(r.status(), 200);
            let r = call(reqwest::Method::POST, format!("/invoices/{id}/issue"), json!({})).await.unwrap();
            assert_eq!(r.status(), 200, "{}", r.text().await.unwrap());
            id
        }
    };
    let snapshot_logo = |id: i64| {
        let pool = pool.clone();
        async move {
            let snapshot: String =
                sqlx::query_scalar("SELECT snapshot FROM invoices WHERE id = ?").bind(id).fetch_one(&pool).await.unwrap();
            serde_json::from_str::<Value>(&snapshot).unwrap()["logo"].as_str().map(str::to_string)
        }
    };
    let pdf = |id: i64| {
        let (http, base) = (http.clone(), base.clone());
        async move {
            let r = http.get(format!("{base}/invoices/{id}/invoice.pdf")).bearer_auth(ADMIN).send().await.unwrap();
            assert_eq!(r.status(), 200);
            r.bytes().await.unwrap().to_vec()
        }
    };

    // Issued with the dark logo: kept, named by the snapshot, on the PDF.
    let first = issue().await;
    let dark = snapshot_logo(first).await.expect("the snapshot names the logo");
    let first_pdf = pdf(first).await;

    // The org changes its logo: a new invoice gets the new one, the
    // first keeps its own, byte for byte.
    *logo.lock().unwrap() = Some(("image/svg+xml", svg("#c0392b")));
    let second = issue().await;
    let red = snapshot_logo(second).await.expect("logo");
    assert_ne!(dark, red);
    assert_eq!(snapshot_logo(first).await.as_deref(), Some(dark.as_str()));
    assert_eq!(pdf(first).await, first_pdf, "an issued invoice's PDF doesn't change");

    // The same logo again is stored once.
    let third = issue().await;
    assert_eq!(snapshot_logo(third).await.as_deref(), Some(red.as_str()));
    let kept: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM invoice_logos").fetch_one(&pool).await.unwrap();
    assert_eq!(kept, 2);

    // No logo: the invoice is issued without one, and its PDF is smaller.
    *logo.lock().unwrap() = None;
    let fourth = issue().await;
    assert_eq!(snapshot_logo(fourth).await, None);
    assert!(pdf(fourth).await.len() < pdf(second).await.len());

    let _ = std::fs::remove_dir_all(&dir);
}
