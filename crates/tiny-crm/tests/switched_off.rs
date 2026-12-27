//! What tiny-crm answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("crm", tiny_crm::migrator()).await;
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    switched_off::check("crm", addr, "/contacts", &[]).await;
}
