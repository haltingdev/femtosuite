//! Folders in the trash, modification time and SHA-1 (ADR 81).

use reqwest::multipart::{Form, Part};
use tiny_core::http::ApiError;
use tiny_core::search::SearchParams;
use tiny_files::{service, AppState, BlobStore, Limits};
use tiny_files_client::api::{CreateFolder, FileMeta, Folder, Target};
use tiny_files_client::TinyFilesClient;

struct World {
    url: String,
    files: TinyFilesClient,
    state: AppState,
    http: reqwest::Client,
    blobs: std::path::PathBuf,
}

async fn boot(tag: &str) -> World {
    let base = std::env::temp_dir().join(format!("tiny-files-trash-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", base.join("t.db").display()), tiny_files::migrator()).await.unwrap();
    let blobs = base.join("blobs");
    let state = AppState::new(pool, BlobStore::local(&blobs).unwrap(), Limits::with_max_bytes(1_000_000));
    let (addr, _h) = tiny_files::spawn_ephemeral(state.clone()).await.unwrap();
    let url = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    World { files: TinyFilesClient::new(&url), url, state, http, blobs }
}

impl World {
    async fn folder(&self, name: &str, parent_id: Option<i64>) -> Folder {
        self.files.create_folder(&CreateFolder { name: name.into(), parent_id }).await.unwrap()
    }
    async fn upload(&self, folder: Option<i64>, name: &str) -> FileMeta {
        self.files.upload(folder, name, name.as_bytes().to_vec()).await.unwrap()
    }
    async fn hits(&self, q: &str) -> usize {
        self.files.search(&SearchParams { q: q.into(), ..Default::default() }).await.unwrap().hits.len()
    }
    async fn post(&self, path: &str) -> (u16, String, String) {
        let r = self.http.post(format!("{}{path}", self.url)).send().await.unwrap();
        let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), to, r.text().await.unwrap())
    }
    /// Everything in the trash as if its days were over.
    async fn expire(&self) -> usize {
        for table in ["files", "folders"] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET deleted_at = '2020-01-01T00:00:00.000Z' WHERE deleted_at IS NOT NULL"
            )))
            .execute(&self.state.pool)
            .await
            .unwrap();
        }
        service::purge_expired(&self.state).await.unwrap()
    }
    async fn rows(&self, table: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}"))).fetch_one(&self.state.pool).await.unwrap()
    }
}

fn blob_count(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| if e.path().is_dir() { blob_count(&e.path()) } else { 1 }).sum()
}

#[track_caller]
fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>, status: u16, code: &str) {
    match r.unwrap_err() {
        ApiError::Status { status: s, body } => assert!(s == status && body.contains(code), "{s} {body}"),
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn a_folder_goes_and_comes_back_with_everything_in_it() {
    let w = boot("folder").await;
    let a = w.folder("Kunden", None).await;
    let b = w.folder("Vertraege", Some(a.id)).await;
    let top = w.upload(Some(a.id), "liste.txt").await;
    let deep = w.upload(Some(b.id), "vertrag.txt").await;
    let deal = Target::new("crm", "deal", 4);
    w.files.attach(deep.id, &deal).await.unwrap();
    // In the trash before the folder: that one stays there.
    let before = w.upload(Some(b.id), "alt.txt").await;
    w.files.delete(before.id).await.unwrap();

    w.files.delete_folder(a.id).await.unwrap();
    // Nothing of it is anywhere.
    for id in [a.id, b.id] {
        refused(w.files.list(Some(id)).await, 404, "");
        refused(w.files.rename_folder(id, "x").await, 404, "");
        refused(w.files.move_folder(id, None).await, 404, "");
        refused(w.files.delete_folder(id).await, 404, "");
        refused(w.files.create_folder(&CreateFolder { name: "x".into(), parent_id: Some(id) }).await, 404, "");
        refused(w.files.upload(Some(id), "x.txt", b"x".to_vec()).await, 404, "");
    }
    for id in [top.id, deep.id] {
        refused(w.files.get(id).await, 404, "");
        refused(w.files.move_file(id, None).await, 404, "");
    }
    assert!(w.files.list(None).await.unwrap().folders.is_empty());
    assert!(w.files.attachments(&deal).await.unwrap().is_empty());
    assert_eq!((w.hits("kunden").await, w.hits("vertrag").await), (0, 0));
    let all: Vec<Folder> = w.http.get(format!("{}/api/v1/folders", w.url)).send().await.unwrap().json().await.unwrap();
    assert!(all.is_empty(), "{all:?}");

    // One entry for the folder; the file from before is on its own.
    let trash = w.files.trashed_folders().await.unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!((trash[0].folder.id, trash[0].files, trash[0].size), (a.id, 2, top.size + deep.size));
    assert_eq!((trash[0].deleted_by.as_str(), trash[0].purge_on.len()), ("dev", 10));
    assert_eq!(w.files.trash().await.unwrap().iter().map(|t| t.file.id).collect::<Vec<_>>(), [before.id]);
    // What is in it doesn't come back alone.
    refused(w.files.restore(before.id).await, 409, "restore-folder-first");
    refused(w.files.restore(deep.id).await, 409, "restore-folder-first");
    refused(w.files.restore_folder(b.id).await, 404, "");

    // Its name is free meanwhile, so it comes back with a number.
    w.folder("KUNDEN", None).await;
    let back = w.files.restore_folder(a.id).await.unwrap();
    assert_eq!((back.id, back.name.as_str()), (a.id, "Kunden (2)"));
    let inner = w.files.list(Some(b.id)).await.unwrap();
    assert_eq!(inner.files.iter().map(|f| f.id).collect::<Vec<_>>(), [deep.id], "not the one from before");
    assert_eq!(w.files.attachments(&deal).await.unwrap().len(), 1);
    assert_eq!((w.hits("kunden").await, w.hits("vertrag").await), (2, 1));
    assert!(w.files.trashed_folders().await.unwrap().is_empty());
    refused(w.files.restore_folder(a.id).await, 404, "");
    assert_eq!(w.files.restore(before.id).await.unwrap().folder_id, Some(b.id));
}

#[tokio::test]
async fn a_folder_inside_one_that_was_deleted_later() {
    let w = boot("nested").await;
    let a = w.folder("A", None).await;
    let b = w.folder("B", Some(a.id)).await;
    let c = w.folder("C", Some(a.id)).await;
    let in_b = w.upload(Some(b.id), "b.txt").await;
    let in_c = w.upload(Some(c.id), "c.txt").await;
    w.files.delete_folder(b.id).await.unwrap();
    w.files.delete_folder(a.id).await.unwrap();
    assert_eq!(w.files.trashed_folders().await.unwrap().iter().map(|t| t.folder.id).collect::<Vec<_>>(), [a.id, b.id]);
    refused(w.files.restore_folder(b.id).await, 409, "restore-folder-first");
    // A comes back without B, which was deleted on its own.
    w.files.restore_folder(a.id).await.unwrap();
    assert_eq!(w.files.list(Some(a.id)).await.unwrap().folders.iter().map(|f| f.id).collect::<Vec<_>>(), [c.id]);
    assert!(w.files.get(in_c.id).await.is_ok() && w.files.get(in_b.id).await.is_err());
    w.files.restore_folder(b.id).await.unwrap();
    assert!(w.files.get(in_b.id).await.is_ok());
}

#[tokio::test]
async fn removed_for_good_with_everything_in_it() {
    let w = boot("purge").await;
    let shared = w.files.upload(None, "keep.txt", b"in both places".to_vec()).await.unwrap();
    let fill = |name: &'static str| {
        let w = &w;
        async move {
            let a = w.folder(name, None).await;
            let b = w.folder("B", Some(a.id)).await;
            w.files.upload(Some(b.id), "copy.txt", b"in both places".to_vec()).await.unwrap();
            let two = w.upload(Some(b.id), "two.txt").await;
            w.files.upload_version(two.id, b"second".to_vec()).await.unwrap();
            let gone = w.upload(Some(b.id), "gone.txt").await;
            w.files.delete(gone.id).await.unwrap();
            w.files.delete_folder(b.id).await.unwrap();
            w.files.delete_folder(a.id).await.unwrap();
            a.id
        }
    };
    // By hand, B in it included.
    let a = fill("one").await;
    refused(w.files.purge_folder(shared.id + 1000).await, 404, "");
    assert_eq!(blob_count(&w.blobs), 4);
    w.files.purge_folder(a).await.unwrap();
    assert_eq!((w.rows("folders").await, w.rows("files").await, w.rows("file_versions").await), (0, 1, 1));
    assert_eq!(blob_count(&w.blobs), 1, "the content another file has stays");
    assert_eq!(w.files.download(shared.id).await.unwrap(), b"in both places");

    // By time: all three at once, in whatever order they come.
    fill("two").await;
    assert_eq!(service::purge_expired(&w.state).await.unwrap(), 0, "not yet");
    w.expire().await;
    assert_eq!((w.rows("folders").await, w.rows("files").await), (0, 1));
    assert_eq!(blob_count(&w.blobs), 1);
}

/// The previous release runs next to this one during an update and
/// writes to folders it doesn't know are in the trash.
#[tokio::test]
async fn nothing_live_gets_into_a_folder_in_the_trash() {
    let w = boot("guard").await;
    let a = w.folder("A", None).await;
    let live = w.folder("live", None).await;
    let f = w.upload(Some(a.id), "in.txt").await;
    let out = w.upload(None, "out.txt").await;
    w.files.delete_folder(a.id).await.unwrap();
    for sql in [
        format!("INSERT INTO files (folder_id, name, content_type, size, sha256) VALUES ({}, 'x', 'text/plain', 1, 'x')", a.id),
        format!("UPDATE files SET folder_id = {} WHERE id = {}", a.id, out.id),
        format!("UPDATE files SET deleted_at = NULL WHERE id = {}", f.id),
        format!("INSERT INTO folders (parent_id, name) VALUES ({}, 'x')", a.id),
        format!("UPDATE folders SET parent_id = {} WHERE id = {}", a.id, live.id),
    ] {
        let e = sqlx::query(sqlx::AssertSqlSafe(sql.clone())).execute(&w.state.pool).await.unwrap_err();
        assert!(e.to_string().contains("in the trash"), "{sql}: {e}");
    }
}

#[tokio::test]
async fn the_time_of_the_last_change() {
    let w = boot("times").await;
    let up = |modified: &'static str| w.files.upload_modified(None, "a.txt", modified.as_bytes().to_vec(), modified);
    let f = up("2024-02-29T13:14:15.250+02:00").await.unwrap();
    assert_eq!(f.modified_at, "2024-02-29T11:14:15.250Z", "kept in UTC");
    assert!(f.created_at > f.modified_at);
    assert_eq!(up("2024-02-29T13:14:15Z").await.unwrap().modified_at, "2024-02-29T13:14:15.000Z");
    let now = up("").await.unwrap();
    assert_eq!(now.modified_at, w.files.versions(now.id).await.unwrap()[0].created_at, "not said: the upload");
    for bad in [
        "now",
        "2450000.5",
        "2024-02-29",
        "2024-13-01T00:00:00Z",
        "1969-12-31T00:00:00Z",
        "2024-02-29T13:14:15 +02:00",
        "Mär 2024, 10:00 Uhr Z",
    ] {
        refused(up(bad).await, 400, "modified-invalid");
    }
    // Neither renaming nor moving changes the content.
    w.files.rename_file(f.id, "b.txt").await.unwrap();
    let a = w.folder("A", None).await;
    assert_eq!(w.files.move_file(f.id, Some(a.id)).await.unwrap().modified_at, f.modified_at);

    // Each version has its own; the file shows the current one's.
    let v2 = w.files.upload_version_modified(f.id, b"2".to_vec(), "2025-01-01T00:00:00Z").await.unwrap();
    assert_eq!((v2.modified_at.as_str(), v2.created_at == f.created_at), ("2025-01-01T00:00:00.000Z", true));
    let versions = w.files.versions(f.id).await.unwrap();
    assert_eq!(versions.iter().map(|v| v.modified_at.as_str()).collect::<Vec<_>>(), [v2.modified_at.as_str(), f.modified_at.as_str()]);
    // Making the first one current again is a change made now.
    let r = w.http.post(format!("{}/api/v1/files/{}/versions/1/restore", w.url, f.id)).send().await.unwrap();
    let v3: FileMeta = r.json().await.unwrap();
    assert!(v3.modified_at > f.created_at && v3.sha1 == f.sha1, "{v3:?}");

    // One form with several files: a time counts for the file after it.
    let form = Form::new()
        .text("modified", "2023-01-01T00:00:00Z")
        .part("file", Part::bytes(b"1".to_vec()).file_name("one.txt"))
        .part("file", Part::bytes(b"2".to_vec()).file_name("two.txt"));
    let stored: Vec<FileMeta> = w.http.post(format!("{}/api/v1/files", w.url)).multipart(form).send().await.unwrap().json().await.unwrap();
    assert_eq!(stored[0].modified_at, "2023-01-01T00:00:00.000Z");
    assert!(stored[1].modified_at >= stored[1].created_at, "its own time, not the one before");
    let page = reqwest::get(format!("{}/files/{}", w.url, stored[0].id)).await.unwrap().text().await.unwrap();
    assert!(page.contains("Last changed") && page.contains("2023-01-01"), "{page}");
}

#[tokio::test]
async fn sha1_of_new_and_of_older_contents() {
    let w = boot("sha1").await;
    const ABC: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let f = w.files.upload(None, "abc.txt", b"abc".to_vec()).await.unwrap();
    assert_eq!(f.sha1.as_deref(), Some(ABC));
    // More than one chunk.
    let big = w.files.upload(None, "zeros.bin", vec![0u8; 1_000_000]).await.unwrap();
    assert_eq!(big.sha1.as_deref(), Some("bef3595266a65a2ff36b700a75e8ed95c68210b6"));

    // From before: none, and the time of the upload.
    let twin = w.files.upload(None, "twin.txt", b"abc".to_vec()).await.unwrap();
    let lost = w.files.upload(None, "lost.txt", b"lost".to_vec()).await.unwrap();
    sqlx::query("UPDATE file_versions SET sha1 = NULL, modified_at = NULL").execute(&w.state.pool).await.unwrap();
    w.state.store.delete(&lost.sha256).await.unwrap();
    let old = w.files.get(f.id).await.unwrap();
    assert!(old.sha1.is_none() && old.modified_at >= old.created_at, "{} {}", old.modified_at, old.created_at);

    // Not while another process does it.
    let elsewhere = tiny_core::lease::acquire(&w.state.pool, "files.sha1").await.unwrap().expect("free");
    assert_eq!(service::fill_in_sha1(&w.state).await.unwrap(), 0);
    elsewhere.release().await;
    // Each content once; one that can't be read doesn't stop the rest.
    assert_eq!(service::fill_in_sha1(&w.state).await.unwrap(), 2);
    for id in [f.id, twin.id] {
        assert_eq!(w.files.get(id).await.unwrap().sha1.as_deref(), Some(ABC));
    }
    assert_eq!(w.files.get(big.id).await.unwrap().sha1, big.sha1);
    assert_eq!(w.files.get(lost.id).await.unwrap().sha1, None);
}

#[tokio::test]
async fn the_pages() {
    let w = boot("web").await;
    let a = w.folder("Kunden", None).await;
    let b = w.folder("Alt", Some(a.id)).await;
    let f = w.upload(Some(b.id), "x.txt").await;
    let page = |path: String| {
        let url = format!("{}{path}", w.url);
        async move { reqwest::get(url).await.unwrap().text().await.unwrap() }
    };
    assert!(page("/".into()).await.contains(&format!("action=\"/f/{}/delete\"", a.id)));
    let (s, to, _) = w.post(&format!("/f/{}/delete", b.id)).await;
    assert_eq!((s, to), (303, format!("/f/{}", a.id)));
    let (s, to, _) = w.post(&format!("/f/{}/delete", a.id)).await;
    assert_eq!((s, to.as_str()), (303, "/"));
    let trash = page("/trash".into()).await;
    assert!(trash.contains("no files") && trash.contains("with 1 file<") && !trash.contains("x.txt"), "{trash}");
    let (s, _, html) = w.post(&format!("/trash/folders/{}/restore", b.id)).await;
    assert!(s == 409 && html.contains("restore that folder first"), "{s} {html}");
    let (s, _, html) = w.post(&format!("/trash/{}/restore", f.id)).await;
    assert!(s == 409 && html.contains("restore that folder first"), "{s} {html}");
    w.folder("Kunden", None).await;
    let (s, to, _) = w.post(&format!("/trash/folders/{}/restore", a.id)).await;
    assert_eq!((s, to.clone()), (303, format!("/f/{}?restored=1", a.id)));
    assert!(page(to).await.contains("restored as &quot;Kunden (2)&quot;"));
    let (s, to, _) = w.post(&format!("/trash/folders/{}/purge", b.id)).await;
    assert_eq!((s, to.as_str()), (303, "/trash"));
    assert!(page("/trash".into()).await.contains("The trash is empty"));
}
