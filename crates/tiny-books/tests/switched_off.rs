//! What tiny-books answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("books", tiny_books::migrator()).await;
    let (addr, _server) =
        tiny_books::spawn_ephemeral(tiny_books::AppState::new(pool, "http://127.0.0.1:1", "http://127.0.0.1:1", None)).await.unwrap();
    switched_off::check("books", addr, "/settings", &[]).await;
}
