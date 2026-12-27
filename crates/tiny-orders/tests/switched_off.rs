//! What tiny-orders answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("orders", tiny_orders::migrator()).await;
    let (addr, _server) = tiny_orders::spawn_ephemeral(pool, tiny_orders::crm::CrmLink::new("http://127.0.0.1:1")).await.unwrap();
    switched_off::check("orders", addr, "/invoices", &["/api/v1/sources/1/ingest"]).await;
}
