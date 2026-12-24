//! Interop test: boot a real tiny-crm AND a real tiny-orders server
//! in-process, plus a mock external orders API, and verify the whole
//! flow over real HTTP — exactly how the connected suite works:
//! sync from the external API, match customers to CRM contacts by
//! email, reverse links back into the CRM, and invoicing.

// Typst (ADR 42) and a whole CRM in one test binary: macOS's linker
// notes that the unwind table is large. Harmless; Linux builds don't.
#![allow(linker_messages, reason = "macOS notes the large unwind table")]

use axum::{routing::get, Json, Router};
use tiny_crm::orders::OrdersLink;
use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::CreateContact;
use tiny_crm_client::TinyCrmClient;
use tiny_orders::crm::CrmLink;
use tiny_orders_client::api::*;
use tiny_orders_client::TinyOrdersClient;

/// A unique temporary database per test.
fn temp_db_url(tag: &str) -> (String, std::path::PathBuf) {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-orders-interop-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

fn external_order(external_id: &str, email: &str, total_cents: i64) -> ExternalOrder {
    ExternalOrder {
        external_id: external_id.to_string(),
        customer_email: email.to_string(),
        status: "completed".to_string(),
        total_cents,
        currency: "USD".to_string(),
        ordered_at: "2026-01-15T10:30:00Z".to_string(),
        lines: vec![ExternalLine { sku: "WIDGET".to_string(), name: "Widget".to_string(), quantity: 1, unit_price_cents: total_cents }],
    }
}

/// Spawn a mock external orders API serving the given orders at /orders.
async fn spawn_mock_external(orders: Vec<ExternalOrder>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let app = Router::new().route(
        "/orders",
        get(move || {
            let orders = orders.clone();
            async move { Json(orders) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind mock external");
    let addr = listener.local_addr().expect("mock addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (addr, handle)
}

#[tokio::test]
async fn sync_match_invoice_and_reverse_links_over_http() {
    // --- Mock external orders API: two valid orders + one invalid ---
    let (ext_addr, _ext_server) = spawn_mock_external(vec![
        external_order("ext-1", "jane@acme.example", 12000),
        external_order("ext-2", "unknown@example.com", 5000),
        ExternalOrder {
            external_id: "".to_string(), // invalid: empty id
            customer_email: "bad".to_string(),
            status: "completed".to_string(),
            total_cents: 100,
            currency: "USD".to_string(),
            ordered_at: "2026-01-15T10:30:00Z".to_string(),
            lines: vec![],
        },
    ])
    .await;

    // --- Real tiny-crm with a contact matching ext-1's email ---
    let (crm_db, _crm_path) = temp_db_url("crm");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, _crm_server) =
        tiny_crm::spawn_ephemeral(crm_pool, ProjectsLink::new("http://127.0.0.1:1"), OrdersLink::new("http://127.0.0.1:1"))
            .await
            .expect("crm server");
    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let contact = crm
        .create_contact(&CreateContact {
            name: "Jane Doe".to_string(),
            company_id: None,
            email: "jane@acme.example".to_string(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .expect("create contact");

    // --- Real tiny-orders wired to the CRM and the mock external API ---
    let (orders_db, _orders_path) = temp_db_url("orders");
    let orders_pool = tiny_core::db::init_pool(&orders_db, tiny_orders::migrator()).await.expect("orders pool");
    tiny_orders::db::create_source(&orders_pool, "Mock shop", &format!("http://{ext_addr}"), "", "fetch", true)
        .await
        .expect("create source");
    let (orders_addr, _orders_server) = tiny_orders::spawn_ephemeral_with(
        orders_pool,
        CrmLink::new(format!("http://{crm_addr}")),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Allow,
    )
    .await
    .expect("orders server");
    let client = TinyOrdersClient::new(format!("http://{orders_addr}"));

    // --- Sync: 2 created, 1 invalid skipped ---
    let report = client.sync().await.expect("sync");
    assert_eq!(report.created, 2);
    assert_eq!(report.updated, 0);
    assert_eq!(report.errors.len(), 1);

    // --- Orders matched to CRM contacts by email, names resolved ---
    let orders = client.list_orders(&ListOrdersParams::default()).await.expect("list orders");
    assert_eq!(orders.len(), 2);
    let jane_order = orders.iter().find(|o| o.external_id == "ext-1").expect("ext-1 present");
    assert_eq!(jane_order.crm_contact_id, Some(contact.id));
    assert_eq!(jane_order.customer_name.as_deref(), Some("Jane Doe"));
    let unknown_order = orders.iter().find(|o| o.external_id == "ext-2").expect("ext-2 present");
    assert_eq!(unknown_order.crm_contact_id, None);
    assert_eq!(unknown_order.customer_name, None);

    // --- Re-sync upserts instead of duplicating ---
    let report = client.sync().await.expect("re-sync");
    assert_eq!(report.created, 0);
    assert_eq!(report.updated, 2);
    let orders = client.list_orders(&ListOrdersParams::default()).await.expect("list orders after re-sync");
    assert_eq!(orders.len(), 2);

    // --- Invoice for jane's order: its lines become the invoice's (ADR 39) ---
    let invoice = client
        .create_invoice(&CreateInvoice { order_id: Some(jane_order.id), status: "draft".to_string(), ..Default::default() })
        .await
        .expect("create invoice");
    // Drafts have no number yet (ADR 26).
    assert_eq!(invoice.invoice.number, None);
    assert_eq!(invoice.lines.len(), 1);
    assert_eq!(invoice.lines[0].text, "Widget (WIDGET)");
    assert_eq!((invoice.lines[0].tax_category.as_str(), invoice.lines[0].tax_rate_bp), ("S", 1900));
    assert_eq!(invoice.invoice.net_cents, 12000);
    assert_eq!(invoice.invoice.tax_cents, 2280);
    assert_eq!(invoice.invoice.amount_cents, 14280, "gross");
    assert_eq!(invoice.invoice.currency, "USD", "the order's currency");
    assert_eq!(invoice.invoice.service_from.as_deref(), Some("2026-01-15"), "the order date");
    assert_eq!(invoice.invoice.status, "draft");
    assert_eq!(invoice.invoice.customer_name.as_deref(), Some("Jane Doe"));

    // --- One invoice per order ---
    let dup =
        client.create_invoice(&CreateInvoice { order_id: Some(jane_order.id), status: "draft".to_string(), ..Default::default() }).await;
    assert!(dup.is_err());

    // --- Edit the draft: lines at two rates, tax rounded per group ---
    let mut draft = InvoiceDraft {
        crm_company_id: None,
        crm_contact_id: Some(contact.id),
        currency: "EUR".into(),
        tax_case: "standard".into(),
        service_from: Some("2026-01-01".into()),
        service_to: Some("2026-01-31".into()),
        due_date: "2026-03-01".into(),
        note: "Payable within 30 days.".into(),
        lines: vec![
            LineInput {
                text: "Consulting".into(),
                quantity_milli: 2500,
                unit: "h".into(),
                unit_price_cents: 9500,
                tax: "19".into(),
                exemption_reason: String::new(),
                source_kind: String::new(),
                source_ids: vec![],
                service_type_id: None,
                rate_id: None,
            },
            LineInput {
                text: "Handbook".into(),
                quantity_milli: 1000,
                unit: "pcs".into(),
                unit_price_cents: 1999,
                tax: "7".into(),
                exemption_reason: String::new(),
                source_kind: String::new(),
                source_ids: vec![],
                service_type_id: None,
                rate_id: None,
            },
        ],
    };
    let saved = client.save_invoice(invoice.invoice.id, &draft).await.expect("save draft");
    assert_eq!(saved.lines.len(), 2);
    assert_eq!(saved.invoice.net_cents, 23750 + 1999);
    assert_eq!(saved.groups.len(), 2);
    assert_eq!(saved.groups[0].tax_cents, 4513, "19 % of 237.50 = 45.125 → 45.13");
    assert_eq!(saved.groups[1].tax_cents, 140, "7 % of 19.99 = 1.3993 → 1.40");
    assert_eq!(saved.invoice.amount_cents, 25749 + 4513 + 140);
    assert_eq!(saved.invoice.currency, "EUR");

    // --- Issuing needs the seller's and the buyer's details (ADR 40) ---
    let code_of = |e: tiny_core::http::ApiError| match e {
        tiny_core::http::ApiError::Status { body, .. } => body,
        other => panic!("expected a status error, got {other:?}"),
    };
    let body = code_of(client.issue_invoice(invoice.invoice.id).await.expect_err("no seller yet"));
    assert!(body.contains("seller-name-missing"), "{body}");
    let seller = client
        .save_seller(&Seller {
            name: "Tiny GmbH".into(),
            street: "Hauptstr. 1".into(),
            postcode: "10115".into(),
            city: "Berlin".into(),
            country: "de".into(),
            vat_id: "DE 123456789".into(),
            email: "billing@tiny.test".into(),
            phone: "+49 30 1234567".into(),
            iban: "DE89 3704 0044 0532 0130 00".into(),
            ..Default::default()
        })
        .await
        .expect("save seller");
    assert_eq!((seller.country.as_str(), seller.iban.as_str()), ("DE", "DE89370400440532013000"), "normalized");
    let body = code_of(client.issue_invoice(invoice.invoice.id).await.expect_err("no billing address yet"));
    assert!(body.contains("buyer-address-missing"), "{body}");
    crm.save_contact_billing(
        contact.id,
        &tiny_crm_client::api::BillingDetails {
            street: "Am Markt 3".into(),
            postcode: "04109".into(),
            city: "Leipzig".into(),
            country: "DE".into(),
            ..Default::default()
        },
    )
    .await
    .expect("contact billing");

    // --- Issue it: number, issue date and snapshot are assigned now ---
    let issued = client.issue_invoice(invoice.invoice.id).await.expect("issue invoice");
    assert_eq!(issued.invoice.status, "sent");
    let number = issued.invoice.number.clone().expect("issued invoices have a number");
    assert!(number.starts_with("RE-"), "{number}");
    assert!(issued.invoice.issued_at.is_some());
    assert_eq!(issued.invoice.customer_name.as_deref(), Some("Jane Doe"), "from the snapshot");

    // --- Reverse links: what tiny-crm's buying history uses ---
    let history = client.orders_for_contact(contact.id).await.expect("orders for contact");
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].external_id, "ext-1");
    assert_eq!(history[0].invoice_number.as_deref(), Some(number.as_str()));
    let inv_history = client.invoices_for_contact(contact.id).await.expect("invoices for contact");
    assert_eq!(inv_history.len(), 1);
    assert_eq!(inv_history[0].number.as_deref(), Some(number.as_str()));

    // --- Lifecycle rules (ADRs 15, 26 and 39) ---
    let status_err = |e: tiny_core::http::ApiError| match e {
        tiny_core::http::ApiError::Status { status, body } => (status, body),
        other => panic!("expected a status error, got {other:?}"),
    };
    let id = invoice.invoice.id;
    // Issued invoices can't be deleted...
    let (status, body) = status_err(client.delete_invoice(id).await.expect_err("sent is kept"));
    assert_eq!(status, 400);
    assert!(body.contains("\"code\":\"invoice-delete-not-draft\""), "400 JSON carries the stable code: {body}");
    // ...can't go back to draft (which would make them deletable)...
    let (status, _) = status_err(client.set_invoice_status(id, "draft").await.expect_err("no way back to draft"));
    assert_eq!(status, 400);
    // ...and their content is fixed.
    draft.lines.truncate(1);
    let (status, body) = status_err(client.save_invoice(id, &draft).await.expect_err("issued content is fixed"));
    assert_eq!(status, 400);
    assert!(body.contains("invoice-issued-locked"), "{body}");
    let (status, _) = status_err(client.issue_invoice(id).await.expect_err("issued once"));
    assert_eq!(status, 400);
    // Cancelling is how an issued invoice is reversed; it keeps its number.
    let cancelled = client.set_invoice_status(id, "cancelled").await.expect("cancel");
    assert_eq!(cancelled.invoice.number.as_deref(), Some(number.as_str()));
    assert_eq!(cancelled.lines.len(), 2, "lines kept");

    // --- An invoice without an order, for the contact ---
    let loose = client
        .create_invoice(&CreateInvoice { crm_contact_id: Some(contact.id), status: "draft".into(), ..Default::default() })
        .await
        .expect("draft for a contact");
    assert_eq!(loose.invoice.order_id, None);
    assert_eq!(loose.invoice.currency, "EUR");
    let (status, body) = status_err(client.issue_invoice(loose.invoice.id).await.expect_err("no lines yet"));
    assert_eq!(status, 400);
    assert!(body.contains("invoice-lines-required"), "{body}");
}

#[tokio::test]
async fn sync_degrades_when_crm_is_down() {
    // Mock external API with one order; NO CRM running.
    let (ext_addr, _ext_server) = spawn_mock_external(vec![external_order("ext-1", "jane@acme.example", 12000)]).await;

    let (orders_db, _orders_path) = temp_db_url("orders-down");
    let orders_pool = tiny_core::db::init_pool(&orders_db, tiny_orders::migrator()).await.expect("orders pool");
    tiny_orders::db::create_source(&orders_pool, "Mock shop", &format!("http://{ext_addr}"), "", "fetch", true)
        .await
        .expect("create source");
    let (orders_addr, _orders_server) = tiny_orders::spawn_ephemeral_with(
        orders_pool,
        // CRM unreachable: sync must still work, orders stay unlinked (ADR 5/6).
        CrmLink::new("http://127.0.0.1:1"),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Allow,
    )
    .await
    .expect("orders server");
    let client = TinyOrdersClient::new(format!("http://{orders_addr}"));

    let report = client.sync().await.expect("sync degrades");
    assert_eq!(report.created, 1);
    let orders = client.list_orders(&ListOrdersParams::default()).await.expect("list orders");
    assert_eq!(orders.len(), 1);
    assert_eq!(orders[0].crm_contact_id, None);
    assert_eq!(orders[0].customer_name, None);
}

#[tokio::test]
async fn sync_fails_cleanly_without_sources() {
    let (orders_db, _orders_path) = temp_db_url("orders-nosources");
    let orders_pool = tiny_core::db::init_pool(&orders_db, tiny_orders::migrator()).await.expect("orders pool");
    let (orders_addr, _orders_server) = tiny_orders::spawn_ephemeral_with(
        orders_pool,
        CrmLink::new("http://127.0.0.1:1"),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Allow,
    )
    .await
    .expect("orders server");
    let client = TinyOrdersClient::new(format!("http://{orders_addr}"));

    let err = client.sync().await.expect_err("sync without sources fails");
    match err {
        tiny_core::http::ApiError::Status { status, body } => {
            assert_eq!(status, 400);
            assert!(body.contains("no fetch sources configured"));
        }
        other => panic!("expected status error, got {other:?}"),
    }
}

#[tokio::test]
async fn client_reports_transport_errors_when_server_is_down() {
    let client = TinyOrdersClient::new("http://127.0.0.1:1");
    let err = client.list_orders(&ListOrdersParams::default()).await.expect_err("down server must error");
    assert!(matches!(err, tiny_core::http::ApiError::Transport(_)));
}

#[tokio::test]
async fn stats_group_totals_by_currency() {
    // Mock external API with orders in two currencies; no CRM needed
    // (the link degrades gracefully).
    let mut usd = external_order("ext-usd", "a@example.com", 10000);
    usd.currency = "USD".to_string();
    let mut eur = external_order("ext-eur", "b@example.com", 7700);
    eur.currency = "EUR".to_string();
    let (ext_addr, _ext_server) = spawn_mock_external(vec![usd, eur]).await;

    let (orders_db, _orders_path) = temp_db_url("orders-currency");
    let orders_pool = tiny_core::db::init_pool(&orders_db, tiny_orders::migrator()).await.expect("orders pool");
    tiny_orders::db::create_source(&orders_pool, "Mock shop", &format!("http://{ext_addr}"), "", "fetch", true)
        .await
        .expect("create source");
    let (orders_addr, _orders_server) = tiny_orders::spawn_ephemeral_with(
        orders_pool,
        CrmLink::new("http://127.0.0.1:1"),
        tiny_auth_client::AuthClient::disabled(),
        tiny_core::net::InternalHosts::Allow,
    )
    .await
    .expect("orders server");
    let client = TinyOrdersClient::new(format!("http://{orders_addr}"));

    client.sync().await.expect("sync");
    let stats = client.stats().await.expect("stats");
    assert_eq!(stats.orders_total, 2);
    // ADR 15: totals grouped by currency, never summed across.
    assert_eq!(stats.revenue.len(), 2);
    let usd_total = stats.revenue.iter().find(|a| a.currency == "USD").expect("USD total");
    let eur_total = stats.revenue.iter().find(|a| a.currency == "EUR").expect("EUR total");
    assert_eq!(usd_total.cents, 10000);
    assert_eq!(eur_total.cents, 7700);
}
