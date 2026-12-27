//! Two instances on one bucket (ADR 67): each keeps its contents below
//! a prefix of its own, so neither removes the other's; contents from
//! before the prefix stay readable.

use tiny_files::{AppState, BlobStore, Limits};
use tiny_files_client::TinyFilesClient;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-files-shared-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

async fn pool(tag: &str) -> sqlx::SqlitePool {
    tiny_core::db::init_pool(&format!("sqlite:{}", temp(&format!("{tag}.db")).display()), tiny_files::migrator()).await.unwrap()
}

async fn boot(pool: &sqlx::SqlitePool, blobs: &std::path::Path) -> TinyFilesClient {
    let store = BlobStore::local(blobs).unwrap().for_instance(pool).await.unwrap();
    let (addr, _h) = tiny_files::spawn_ephemeral(AppState::new(pool.clone(), store, Limits::with_max_bytes(1_000_000))).await.unwrap();
    TinyFilesClient::new(format!("http://{addr}"))
}

#[tokio::test]
async fn purging_in_one_instance_leaves_the_others_content() {
    let blobs = temp("blobs");
    let (a, b) = (boot(&pool("a").await, &blobs).await, boot(&pool("b").await, &blobs).await);
    let in_a = a.upload(None, "terms.txt", b"the same terms".to_vec()).await.unwrap();
    let in_b = b.upload(None, "terms.txt", b"the same terms".to_vec()).await.unwrap();
    assert_eq!(in_a.sha256, in_b.sha256);

    a.delete(in_a.id).await.unwrap();
    a.purge(in_a.id).await.unwrap();
    assert_eq!(b.download(in_b.id).await.unwrap(), b"the same terms");
}

#[tokio::test]
async fn an_instance_with_files_keeps_its_keys() {
    let blobs = temp("old-blobs");
    // The database as the version before left it, with one file.
    let mut before = tiny_files::migrator();
    before.migrations = before.migrations.iter().filter(|m| m.version < 4).cloned().collect::<Vec<_>>().into();
    let url = format!("sqlite:{}", temp("old.db").display());
    let old = tiny_core::db::init_pool(&url, before).await.unwrap();
    let unprefixed = BlobStore::local(&blobs).unwrap();
    // Written as that version did: today's code needs today's columns.
    let sha256 = "66c9067036e28168c49762231eb7d58d482dab41191a62455ec10def5bf4ede9";
    let content = temp("old.txt");
    std::fs::write(&content, b"from before").unwrap();
    unprefixed.put_file(sha256, &content).await.unwrap();
    for sql in [
        "INSERT INTO files (id, name, content_type, size, sha256) VALUES (1, 'old.txt', 'text/plain', 11, ?)",
        "INSERT INTO file_versions (file_id, number, content_type, size, sha256) VALUES (1, 1, 'text/plain', 11, ?)",
    ] {
        sqlx::query(sql).bind(sha256).execute(&old).await.unwrap();
    }

    let updated = tiny_core::db::init_pool(&url, tiny_files::migrator()).await.unwrap();
    let files = boot(&updated, &blobs).await;
    assert_eq!(files.download(1).await.unwrap(), b"from before");
    files.delete(1).await.unwrap();
    files.purge(1).await.unwrap();
    assert!(!unprefixed.exists(sha256).await.unwrap(), "its own content goes with the last file");
}

/// The version before stores one more upload while the new one starts:
/// readable, and never deleted, since it may be another instance's.
#[tokio::test]
async fn content_without_the_prefix_is_read_but_not_deleted() {
    let blobs = temp("swap-blobs");
    let new = pool("swap").await;
    let unprefixed = BlobStore::local(&blobs).unwrap();
    let (addr, _h) =
        tiny_files::spawn_ephemeral(AppState::new(new.clone(), unprefixed.clone(), Limits::with_max_bytes(1_000_000))).await.unwrap();
    let file = TinyFilesClient::new(format!("http://{addr}")).upload(None, "late.txt", b"during the swap".to_vec()).await.unwrap();

    let files = boot(&new, &blobs).await;
    assert_eq!(files.download(file.id).await.unwrap(), b"during the swap");
    files.delete(file.id).await.unwrap();
    files.purge(file.id).await.unwrap();
    assert!(unprefixed.exists(&file.sha256).await.unwrap());
}
