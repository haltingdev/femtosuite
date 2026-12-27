//! What tiny-mail answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("mail", tiny_mail::migrator()).await;
    let (addr, _server) =
        tiny_mail::spawn_ephemeral(tiny_mail::AppState::new(pool, std::sync::Arc::new(tiny_mail_core::domain::FakeDns::default())))
            .await
            .unwrap();
    switched_off::check("mail", addr, "/domains", &[]).await;
}
