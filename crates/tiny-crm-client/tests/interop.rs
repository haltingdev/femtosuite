//! Interop test: boot a real tiny-crm server in-process and drive it
//! through `tiny-crm-client` over real HTTP — exactly how another Tiny
//! suite app (or a mobile app) would integrate with it.

use tiny_core::http::ApiError;
use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::*;
use tiny_crm_client::TinyCrmClient;

/// A unique temporary database per test run.
fn temp_db_url() -> (String, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!(
        "tiny-crm-interop-test-{}-{}.db",
        std::process::id(),
        std::thread::current().name().unwrap_or("t")
    ));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

#[tokio::test]
async fn suite_apps_interop_over_rest_api() {
    // Given a running tiny-crm server (fresh database, ephemeral port)
    let (db_url, db_path) = temp_db_url();
    let pool = tiny_core::db::init_pool(&db_url, tiny_crm::migrator()).await.expect("init pool");
    let (addr, server) = tiny_crm::spawn_ephemeral(
        pool,
        // No tiny-projects running in this test; the link degrades gracefully.
        ProjectsLink::new("http://127.0.0.1:1"),
        // No tiny-orders running in this test; the link degrades gracefully.
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("spawn server");
    let crm = TinyCrmClient::new(format!("http://{addr}"));

    // Another suite app would do exactly this, typically via from_env()
    // with TINY_CRM_URL pointing at this server.

    // Health + stats
    let health = crm.health().await.expect("health");
    assert_eq!(health.status, "ok");
    assert_eq!(health.app, "tiny-crm");

    // Create a company and a contact through the API
    let company = crm.create_company(&CreateCompany { name: "Acme Corp".to_string() }).await.expect("create company");
    assert_eq!(company.name, "Acme Corp");

    let contact = crm
        .create_contact(&CreateContact {
            name: "Jane Doe".to_string(),
            company_id: Some(company.id),
            email: "jane@acme.example".to_string(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .expect("create contact");
    assert_eq!(contact.company_id, Some(company.id));

    let contacts = crm.list_contacts().await.expect("list contacts");
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].company_name.as_deref(), Some("Acme Corp"));

    // Open a support ticket and hold a conversation in its thread
    let ticket = crm
        .create_ticket(&CreateTicket {
            subject: "Cannot log in".to_string(),
            contact_id: Some(contact.id),
            priority: None,
            category_id: None,
        })
        .await
        .expect("create ticket");
    assert_eq!(ticket.status, "open");

    crm.add_message(ticket.id, "inbound", "Password reset loop, help!").await.expect("inbound message");
    crm.add_message(ticket.id, "outbound", "Looking into it now.").await.expect("outbound message");

    let thread = crm.list_messages(ticket.id).await.expect("list messages");
    assert_eq!(thread.len(), 2);
    assert_eq!(thread[0].direction, "inbound");
    assert_eq!(thread[1].direction, "outbound");

    // Triage the ticket
    let updated = crm.set_ticket_status(ticket.id, "pending").await.expect("set status");
    assert_eq!(updated.status, "pending");
    assert_eq!(updated.contact_name.as_deref(), Some("Jane Doe"));

    let pending = crm.list_tickets(Some("pending")).await.expect("filter tickets");
    assert_eq!(pending.len(), 1);
    let open = crm.list_tickets(Some("open")).await.expect("filter tickets");
    assert!(open.is_empty());

    // Deals pipeline
    let deal = crm
        .create_deal(&CreateDeal {
            title: "Website redesign".to_string(),
            contact_id: Some(contact.id),
            value_cents: 250_000,
            currency: "EUR".to_string(),
            stage: "proposal".to_string(),
        })
        .await
        .expect("create deal");
    assert_eq!(deal.stage, "proposal");

    // Aggregate stats reflect everything above
    let stats = crm.stats().await.expect("stats");
    assert_eq!(stats.companies, 1);
    assert_eq!(stats.contacts, 1);
    assert_eq!(stats.deals, 1);
    // Open pipeline value is grouped by currency (never summed across).
    assert_eq!(stats.open_deal_value.len(), 1);
    assert_eq!(stats.open_deal_value[0].currency, "EUR");
    assert_eq!(stats.open_deal_value[0].cents, 250_000);
    assert_eq!(stats.tickets_pending, 1);
    assert_eq!(stats.tickets_open, 0);

    // Error mapping: unknown resources surface as HTTP status errors
    let err = crm.get_ticket(9_999).await.expect_err("unknown ticket");
    assert!(matches!(err, ApiError::Status { status: 404, .. }));
    assert_eq!(err.status(), Some(404));

    // Validation errors surface too
    let err = crm
        .create_contact(&CreateContact {
            name: "".to_string(),
            company_id: None,
            email: String::new(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .expect_err("empty name");
    assert_eq!(err.status(), Some(400));

    // Cleanup
    server.abort();
    drop(crm);
    let _ = std::fs::remove_file(&db_path);
}

#[tokio::test]
async fn client_reports_transport_errors_when_server_is_down() {
    // Nothing listens on this port, so requests must fail as transport
    // errors rather than panicking or hanging.
    let crm = TinyCrmClient::new("http://127.0.0.1:1");
    let err = crm.health().await.expect_err("connection refused");
    assert!(matches!(err, ApiError::Transport(_)));
    assert_eq!(err.status(), None);
}

#[tokio::test]
async fn targeted_lookups_by_ids_and_email() {
    // Boot a real CRM and verify the filtered list endpoints (ADR 16):
    // enrichment and sync must be able to fetch only what they need.
    let (db_url, db_path) = temp_db_url();
    let pool = tiny_core::db::init_pool(&db_url, tiny_crm::migrator()).await.expect("init pool");
    let (addr, server) =
        tiny_crm::spawn_ephemeral(pool, ProjectsLink::new("http://127.0.0.1:1"), tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"))
            .await
            .expect("spawn server");
    let crm = TinyCrmClient::new(format!("http://{addr}"));

    let mut ids = Vec::new();
    for (name, email) in [("Alice", "alice@example.com"), ("Bob", "bob@example.com"), ("Carol", "carol@example.com")] {
        let c = crm
            .create_contact(&CreateContact {
                name: name.to_string(),
                company_id: None,
                email: email.to_string(),
                phone: String::new(),
                notes: String::new(),
            })
            .await
            .expect("create contact");
        ids.push(c.id);
    }
    let deal = crm
        .create_deal(&CreateDeal {
            title: "Deal A".to_string(),
            contact_id: Some(ids[0]),
            value_cents: 1000,
            currency: "EUR".to_string(),
            stage: "lead".to_string(),
        })
        .await
        .expect("create deal");

    // By ids: only the requested contacts come back.
    let some = crm.list_contacts_by_ids(&[ids[0], ids[2]]).await.expect("by ids");
    assert_eq!(some.len(), 2);
    assert!(some.iter().all(|c| c.id == ids[0] || c.id == ids[2]));
    assert!(crm.list_contacts_by_ids(&[]).await.expect("empty").is_empty());

    // By email: exact, case-insensitive; no match -> None.
    let found = crm.find_contact_by_email("BOB@example.com").await.expect("by email").expect("bob found");
    assert_eq!(found.id, ids[1]);
    assert!(crm.find_contact_by_email("nobody@example.com").await.expect("no match").is_none());

    // Deals by ids.
    let deals = crm.list_deals_by_ids(&[deal.id]).await.expect("deals by ids");
    assert_eq!(deals.len(), 1);
    assert_eq!(deals[0].id, deal.id);

    // Invalid ids param -> 400.
    let resp = reqwest::get(format!("http://{addr}/api/v1/contacts?ids=abc")).await.expect("request");
    assert_eq!(resp.status(), 400);

    // Cleanup
    server.abort();
    drop(crm);
    let _ = std::fs::remove_file(&db_path);
}

#[tokio::test]
async fn contacts_can_be_looked_up_by_many_emails_at_once() {
    let (db_url, _path) = temp_db_url();
    let pool = tiny_core::db::init_pool(&db_url, tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let crm = TinyCrmClient::new(format!("http://{addr}"));
    for (name, email) in [("Ada", "Ada@Example.com"), ("Bob", "bob@example.com"), ("Cy", "cy@example.com")] {
        crm.create_contact(&CreateContact {
            name: name.into(),
            company_id: None,
            email: email.into(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .unwrap();
    }
    let found = crm.find_contacts_by_emails(&["ada@example.com".into(), "cy@example.com".into(), "zz@example.com".into()]).await.unwrap();
    let mut names: Vec<_> = found.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["Ada", "Cy"], "case-insensitive, only the asked emails");
    // More than the per-call limit is batched by the client.
    let many: Vec<String> = (0..250).map(|i| format!("u{i}@example.com")).collect();
    assert!(crm.find_contacts_by_emails(&many).await.unwrap().is_empty());
}
