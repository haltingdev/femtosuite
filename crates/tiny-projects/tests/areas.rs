//! Tasks that belong to a deal while the org doesn't use deals (ADR 97):
//! the deal isn't shown anywhere, and saving the task keeps it.
//!
//! The switches are one value per process, so this is a binary of its own.

use tiny_crm_client::api::CreateDeal;
use tiny_projects::crm::CrmLink;

fn switch_off(ids: &[&str]) {
    let org = tiny_core::org::OrgDefaults::default().with_switched_off(ids.iter().map(|id| id.to_string()).collect());
    tiny_core::org::set(Some(org));
}

async fn pool(tag: &str, migrator: sqlx::migrate::Migrator) -> sqlx::SqlitePool {
    let path = std::env::temp_dir().join(format!("tiny-projects-areas-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), migrator).await.unwrap()
}

#[tokio::test]
async fn a_deal_rests_with_its_task() {
    let nowhere = "http://127.0.0.1:1";
    let (crm_addr, _crm) = tiny_crm::spawn_ephemeral(
        pool("crm", tiny_crm::migrator()).await,
        tiny_crm::projects::ProjectsLink::new(nowhere),
        tiny_crm::orders::OrdersLink::new(nowhere),
    )
    .await
    .unwrap();
    let crm_url = format!("http://{crm_addr}");
    let deal =
        CreateDeal { title: "Relaunch offer".into(), contact_id: None, value_cents: 0, currency: "EUR".into(), stage: "lead".into() };
    let deal = tiny_crm_client::TinyCrmClient::new(&crm_url).create_deal(&deal).await.unwrap().id;
    let projects = pool("projects", tiny_projects::migrator()).await;
    sqlx::query("INSERT INTO tasks (id, title, status, priority, notes, crm_deal_id) VALUES (1, 'Draft', 'todo', 'normal', '', ?1)")
        .bind(deal)
        .execute(&projects)
        .await
        .unwrap();
    let (addr, _server) = tiny_projects::spawn_ephemeral(projects.clone(), CrmLink::new(crm_url)).await.unwrap();
    let http = reqwest::Client::new();
    let get = |path: &str| {
        let r = http.get(format!("http://{addr}{path}")).header("accept-language", "en");
        async move { r.send().await.unwrap().text().await.unwrap() }
    };

    let (list, form) = (get("/tasks").await, get("/tasks/1/edit").await);
    assert!(list.contains("Relaunch offer") && list.contains("CRM contact") && list.contains("CRM deal"), "{list}");
    assert!(form.contains("<select id=\"task-crm-deal-id\""), "{form}");

    switch_off(&["crm.deals"]);
    let (list, form) = (get("/tasks").await, get("/tasks/1/edit").await);
    assert!(list.contains("CRM contact") && !list.contains("CRM deal") && !list.contains("Relaunch offer"), "{list}");
    assert!(form.contains("task-crm-contact-id") && !form.contains("task-crm-deal-id"), "{form}");
    let kept = format!("<input type=\"hidden\" name=\"crm_deal_id\" value=\"{deal}\">");
    assert!(form.contains(&kept), "{form}");

    switch_off(&[]);
    assert!(get("/tasks").await.contains("Relaunch offer"));
}
