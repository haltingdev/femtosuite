//! What tiny-wiki answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("wiki", tiny_wiki::migrator()).await;
    let (addr, _server) = tiny_wiki::spawn_ephemeral(pool, tiny_wiki::links::SuiteLinks::from_registry(vec![])).await.unwrap();
    switched_off::check("wiki", addr, "/trash", &[]).await;
}
