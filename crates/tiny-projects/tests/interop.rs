//! Interop test: boot a real tiny-crm AND a real tiny-projects server
//! in-process, wire tiny-projects to the CRM via `CrmLink`, and verify
//! that task links to CRM contacts/deals are resolved over real HTTP —
//! exactly how the connected suite works in production.

use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::{CreateContact, CreateDeal};
use tiny_crm_client::TinyCrmClient;
use tiny_projects::crm::CrmLink;
use tiny_projects_client::api::*;
use tiny_projects_client::TinyProjectsClient;

/// A unique temporary database per test.
fn temp_db_url(tag: &str) -> (String, std::path::PathBuf) {
    let thread = std::thread::current().name().unwrap_or("t").replace([':', ' '], "_");
    let path = std::env::temp_dir().join(format!("tiny-interop-{tag}-{}-{thread}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    (format!("sqlite:{}", path.display()), path)
}

fn empty_task(title: &str) -> CreateTask {
    CreateTask {
        title: title.to_string(),
        project_id: None,
        status: "todo".to_string(),
        priority: "normal".to_string(),
        due_date: None,
        notes: String::new(),
        crm_contact_id: None,
        crm_deal_id: None,
    }
}

#[tokio::test]
async fn projects_resolve_crm_links_over_http() {
    // Given a running tiny-crm ...
    let (crm_db, crm_path) = temp_db_url("crm");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, crm_server) = tiny_crm::spawn_ephemeral(
        crm_pool,
        // No reverse link needed in this test; the link degrades gracefully.
        ProjectsLink::new("http://127.0.0.1:1"),
        // No tiny-orders running in this test; the link degrades gracefully.
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("crm server");

    // ... and a running tiny-projects wired to that CRM.
    let (proj_db, proj_path) = temp_db_url("projects");
    let proj_pool = tiny_core::db::init_pool(&proj_db, tiny_projects::migrator()).await.expect("projects pool");
    let (proj_addr, proj_server) =
        tiny_projects::spawn_ephemeral(proj_pool, CrmLink::new(format!("http://{crm_addr}"))).await.expect("projects server");

    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let projects = TinyProjectsClient::new(format!("http://{proj_addr}"));

    // Both apps answer health checks with the suite-wide shape.
    assert_eq!(crm.health().await.expect("crm health").app, "tiny-crm");
    assert_eq!(projects.health().await.expect("projects health").app, "tiny-projects");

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
        .expect("create crm contact");
    let deal = crm
        .create_deal(&CreateDeal {
            title: "Website redesign".to_string(),
            contact_id: Some(contact.id),
            value_cents: 250_000,
            currency: "EUR".to_string(),
            stage: "proposal".to_string(),
        })
        .await
        .expect("create crm deal");

    // Projects side: a project with a task linked to both CRM records.
    let project = projects
        .create_project(&CreateProject {
            name: "Website redesign".to_string(),
            description: "Q1 project".to_string(),
            ..Default::default()
        })
        .await
        .expect("create project");

    let mut input = empty_task("Design mockups");
    input.project_id = Some(project.id);
    input.priority = "high".to_string();
    input.due_date = Some("2026-12-24".to_string());
    input.crm_contact_id = Some(contact.id);
    input.crm_deal_id = Some(deal.id);

    let task = projects.create_task(&input).await.expect("create linked task");

    // The projects app resolved both display names from the CRM over HTTP.
    assert_eq!(task.crm_contact_name.as_deref(), Some("Jane Doe"));
    assert_eq!(task.crm_deal_title.as_deref(), Some("Website redesign"));

    // Reads enrich too.
    let fetched = projects.get_task(task.id).await.expect("get task");
    assert_eq!(fetched.crm_contact_name.as_deref(), Some("Jane Doe"));

    let listed =
        projects.list_tasks(&ListTasksParams { project_id: Some(project.id), ..Default::default() }).await.expect("list project tasks");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].crm_deal_title.as_deref(), Some("Website redesign"));

    // Status flow and stats work through the client.
    let done = projects.set_task_status(task.id, "done").await.expect("set status");
    assert_eq!(done.status, "done");

    let stats = projects.stats().await.expect("stats");
    assert_eq!(stats.projects_active, 1);
    assert_eq!(stats.tasks_done, 1);
    assert_eq!(stats.tasks_overdue, 0);

    // Validation errors surface through the client as HTTP 400.
    let err = projects.create_task(&empty_task("")).await.expect_err("empty title");
    assert_eq!(err.status(), Some(400));

    let err = projects.get_task(9_999).await.expect_err("unknown task");
    assert_eq!(err.status(), Some(404));

    // Cleanup.
    proj_server.abort();
    crm_server.abort();
    let _ = std::fs::remove_file(&proj_path);
    let _ = std::fs::remove_file(&crm_path);
}

#[tokio::test]
async fn projects_degrade_gracefully_when_crm_is_down() {
    // tiny-projects wired to a dead CRM URL (nothing listens there).
    let (proj_db, proj_path) = temp_db_url("projects-down");
    let proj_pool = tiny_core::db::init_pool(&proj_db, tiny_projects::migrator()).await.expect("projects pool");
    let (proj_addr, proj_server) =
        tiny_projects::spawn_ephemeral(proj_pool, CrmLink::new("http://127.0.0.1:1")).await.expect("projects server");

    let projects = TinyProjectsClient::new(format!("http://{proj_addr}"));

    // Creating a linked task still succeeds; the link id is preserved
    // but the display name stays unresolved.
    let mut input = empty_task("Offline task");
    input.crm_contact_id = Some(42);
    let task = projects.create_task(&input).await.expect("create task with CRM down");
    assert_eq!(task.crm_contact_id, Some(42));
    assert_eq!(task.crm_contact_name, None);

    let fetched = projects.get_task(task.id).await.expect("get task");
    assert_eq!(fetched.crm_contact_id, Some(42));
    assert_eq!(fetched.crm_contact_name, None);

    // Unlinked tasks are unaffected.
    let plain = projects.create_task(&empty_task("Plain task")).await.expect("create plain task");
    assert_eq!(plain.crm_contact_id, None);

    proj_server.abort();
    let _ = std::fs::remove_file(&proj_path);
}

/// A project's customer (a CRM company) and hour budget, from the web
/// form and over REST (plan time-tracking.md step 4).
#[tokio::test]
async fn projects_have_a_customer_and_an_hour_budget() {
    let (crm_db, _) = temp_db_url("crm-customer");
    let crm_pool = tiny_core::db::init_pool(&crm_db, tiny_crm::migrator()).await.expect("crm pool");
    let (crm_addr, _crm) = tiny_crm::spawn_ephemeral(
        crm_pool,
        ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .expect("crm server");
    let (proj_db, _) = temp_db_url("projects-customer");
    let proj_pool = tiny_core::db::init_pool(&proj_db, tiny_projects::migrator()).await.expect("projects pool");
    let (proj_addr, _proj) =
        tiny_projects::spawn_ephemeral(proj_pool, CrmLink::new(format!("http://{crm_addr}"))).await.expect("projects server");
    let crm = TinyCrmClient::new(format!("http://{crm_addr}"));
    let acme = crm.create_company(&tiny_crm_client::api::CreateCompany { name: "Acme GmbH".to_string() }).await.expect("company");
    let base = format!("http://{proj_addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();

    // The form offers the CRM's companies.
    let form = http.get(format!("{base}/projects/new")).send().await.unwrap().text().await.unwrap();
    assert!(form.contains("name=\"customer\"") && form.contains("Acme GmbH"), "{form}");

    // A budget that can't be read is refused and kept in the form.
    let r = http
        .post(format!("{base}/projects/new"))
        .form(&[("name", "Relaunch"), ("status", "active"), ("customer", &acme.id.to_string()), ("budget", "lots"), ("next", "/projects")])
        .send()
        .await
        .unwrap();
    let body = r.text().await.unwrap();
    assert!(body.contains("value=\"lots\"") && body.contains("80:30"), "{body}");

    let r = http
        .post(format!("{base}/projects/new"))
        .form(&[("name", "Relaunch"), ("status", "active"), ("customer", &acme.id.to_string()), ("budget", "80:30"), ("next", "/projects")])
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 303);
    let projects = TinyProjectsClient::new(&base);
    let p = projects.list_projects().await.unwrap().into_iter().find(|p| p.name == "Relaunch").expect("created");
    assert_eq!((p.crm_company_id, p.budget_minutes), (Some(acme.id), Some(4830)));

    // The project page names the customer and the budget, and asks Tiny Time for hours.
    let page = http.get(format!("{base}/projects/{}", p.id)).send().await.unwrap().text().await.unwrap();
    assert!(
        page.contains("Acme GmbH") && page.contains("80:30 h") && page.contains(&format!("/web/time-hours?project={}", p.id)),
        "{page}"
    );
    // ... and tiny-files for its attachments (ADR 45).
    assert!(page.contains(&format!("/web/attachments?target=projects:project:{}", p.id)), "{page}");

    // REST: PUT replaces, so leaving them out clears them.
    let mut update = UpdateProject::from(&p);
    update.budget_minutes = Some(-5);
    assert!(projects.update_project(p.id, &update).await.is_err(), "negative budget");
    update.budget_minutes = None;
    update.crm_company_id = None;
    let p = projects.update_project(p.id, &update).await.unwrap();
    assert_eq!((p.crm_company_id, p.budget_minutes), (None, None));
}

#[test]
fn budgets_parse_like_people_type_them() {
    assert_eq!(parse_budget("120").unwrap(), Some(7200));
    assert_eq!(parse_budget("120,5").unwrap(), Some(7230));
    assert_eq!(parse_budget(" 80:30 ").unwrap(), Some(4830));
    assert_eq!(parse_budget("").unwrap(), None);
    assert!(parse_budget("80:75").is_err() && parse_budget("-3").is_err() && parse_budget("x").is_err());
}
