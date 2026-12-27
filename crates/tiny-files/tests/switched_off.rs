//! What tiny-files answers while the org doesn't use it (ADR 97).

#[path = "../../../tests/switched_off.rs"]
mod switched_off;

#[tokio::test]
async fn an_app_that_is_off_is_gone_until_it_is_on_again() {
    let pool = switched_off::pool("files", tiny_files::migrator()).await;
    let dir = std::env::temp_dir().join(format!("tiny-switched-off-blobs-{}", std::process::id()));
    let store = tiny_files::BlobStore::local(&dir).unwrap();
    let (addr, _server) =
        tiny_files::spawn_ephemeral(tiny_files::AppState::new(pool, store, tiny_files::Limits::with_max_bytes(1_000))).await.unwrap();
    switched_off::check("files", addr, "/trash", &["/remote.php/dav/files/1/", "/ocs/v2.php/cloud/user", "/index.php/login/v2"]).await;
}
