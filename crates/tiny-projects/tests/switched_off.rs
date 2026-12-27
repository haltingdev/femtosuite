//! What tiny-projects answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("projects", tiny_projects::migrator()).await;
    let (addr, _server) = tiny_projects::spawn_ephemeral(pool, tiny_projects::crm::CrmLink::new("http://127.0.0.1:1")).await.unwrap();
    switched_off::check("projects", addr, "/projects", &[]).await;
}
