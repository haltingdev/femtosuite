//! Reverse-link interop test: boot tiny-crm AND tiny-projects wired to
//! each other, link a task to a CRM contact from the projects side, and
//! verify the CRM shows it as a linked task — over real HTTP, in both
//! directions.

use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::{CreateContact, CreateDeal};
use tiny_crm_client::TinyCrmClient;
use tiny_projects::crm::CrmLink;
use tiny_projects_client::api::{CreateProject, CreateTask};
use tiny_projects_client::TinyProjectsClient;

fn temp_db_url(tag: &str) -> (String, std::path::PathBuf) {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-reverse-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

#[tokio::test]
async fn crm_shows_tasks_linked_from_projects() {
    // Pre-bind the projects address so the CRM can be wired to it
    // before the projects server starts serving.
    let proj_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind projects listener");
    let proj_addr = proj_listener.local_addr().expect("projects addr");

    // Boot the CRM, wired to the (not yet serving) projects address.
    let (crm_db, crm_path) = temp_db_url("crm");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, crm_server) = tiny_crm::spawn_ephemeral(
        crm_pool,
        ProjectsLink::new(format!("http://{proj_addr}")),
        // No tiny-orders running in this test; the link degrades gracefully.
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("crm server");

    // Boot tiny-projects on the pre-bound listener, wired back to the CRM.
    let (proj_db, proj_path) = temp_db_url("projects");
    let proj_pool = tiny_core::db::init_pool(&proj_db, tiny_projects::migrator()).await.expect("projects pool");
    let proj_server = tokio::spawn(async move {
        let crm = CrmLink::new(format!("http://{crm_addr}"));
        let app = tiny_projects::app_with_auth(proj_pool, crm, tiny_auth_client::AuthClient::disabled());
        let _ = axum::serve(proj_listener, app).await;
    });

    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let projects = TinyProjectsClient::new(format!("http://{proj_addr}"));

    // CRM side: a contact and a deal.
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

    // Projects side: a project with tasks linked to the CRM records.
    // (The forward link still works: task creation resolves the CRM
    // contact name over HTTP.)
    let project = projects
        .create_project(&CreateProject { name: "Website redesign".to_string(), description: String::new(), ..Default::default() })
        .await
        .expect("create project");

    let task = projects
        .create_task(&CreateTask {
            title: "Design mockups".to_string(),
            project_id: Some(project.id),
            status: "todo".to_string(),
            priority: "high".to_string(),
            due_date: None,
            notes: String::new(),
            crm_contact_id: Some(contact.id),
            crm_deal_id: Some(deal.id),
        })
        .await
        .expect("create linked task");
    assert_eq!(task.crm_contact_name.as_deref(), Some("Jane Doe"));

    // Reverse link: the CRM now shows the task as linked to the contact.
    let contact_tasks = crm.list_contact_tasks(contact.id).await.expect("list contact tasks");
    assert_eq!(contact_tasks.len(), 1);
    assert_eq!(contact_tasks[0].task_id, task.id);
    assert_eq!(contact_tasks[0].title, "Design mockups");
    assert_eq!(contact_tasks[0].status, "todo");
    assert_eq!(contact_tasks[0].priority, "high");
    assert_eq!(contact_tasks[0].project_name.as_deref(), Some("Website redesign"));

    // ... and linked to the deal.
    let deal_tasks = crm.list_deal_tasks(deal.id).await.expect("list deal tasks");
    assert_eq!(deal_tasks.len(), 1);
    assert_eq!(deal_tasks[0].task_id, task.id);

    // Unknown CRM records still 404.
    let err = crm.list_contact_tasks(9_999).await.expect_err("unknown contact");
    assert_eq!(err.status(), Some(404));

    // Cleanup.
    proj_server.abort();
    crm_server.abort();
    let _ = std::fs::remove_file(&proj_path);
    let _ = std::fs::remove_file(&crm_path);
}

#[tokio::test]
async fn crm_degrades_gracefully_when_projects_is_down() {
    // CRM wired to a dead projects URL.
    let (crm_db, crm_path) = temp_db_url("crm-down");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, crm_server) = tiny_crm::spawn_ephemeral(
        crm_pool,
        ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("crm server");

    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let contact = crm
        .create_contact(&CreateContact {
            name: "Jane Doe".to_string(),
            company_id: None,
            email: String::new(),
            phone: String::new(),
            notes: String::new(),
        })
        .await
        .expect("create contact");

    // The reverse-link endpoint degrades to an empty list, not an error.
    let tasks = crm.list_contact_tasks(contact.id).await.expect("linked tasks degrade to empty");
    assert!(tasks.is_empty());

    // The rest of the CRM is unaffected.
    assert_eq!(crm.health().await.expect("health").app, "tiny-crm");
    let stats = crm.stats().await.expect("stats");
    assert_eq!(stats.contacts, 1);

    crm_server.abort();
    let _ = std::fs::remove_file(&crm_path);
}
