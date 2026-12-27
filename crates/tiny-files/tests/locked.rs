//! Locked files (ADR 86): once a record's app has locked a file for a
//! record, every path that would change, move or remove it is refused,
//! in the app and in the database itself.

use axum::http::{HeaderMap, StatusCode};
use serde_json::{json, Value};
use tiny_files::access::Records;
use tiny_files::{db, service, AppState, BlobStore, Limits};
use tiny_files_client::api::*;
use tiny_files_client::TinyFilesClient;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MEMBER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const STACK: &str = "stack-secret-for-locked-files-tests";

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role) = match token {
            ADMIN => (1, "admin"),
            MEMBER => (2, "member"),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
            "created_at": "2026-01-01T00:00:00Z", "groups": []}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    serve(axum::Router::new().route("/api/v1/session", axum::routing::get(session))).await
}

struct World {
    base: String,
    state: AppState,
    http: reqwest::Client,
}

impl World {
    async fn start(name: &str) -> World {
        let auth_url = fake_auth().await;
        let tag = format!("locked-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(format!("tiny-files-{tag}.db"));
        let _ = std::fs::remove_file(&path);
        let blobs = std::env::temp_dir().join(format!("tiny-files-{tag}-blobs"));
        let _ = std::fs::remove_dir_all(&blobs);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_files::migrator()).await.unwrap();
        let mut state = AppState::new(pool, BlobStore::local(&blobs).unwrap(), Limits::with_max_bytes(1_000_000));
        // Every member may read every record here.
        let records = axum::Router::new().fallback(|| async { "{}" });
        let records = serve(records).await;
        state.records = Records::default().with_app("books", &records).with_app("crm", &records);
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base: format!("http://{addr}"), state, http }
    }

    fn files(&self, token: &str) -> TinyFilesClient {
        TinyFilesClient::new(&self.base).with_token(token)
    }

    async fn post(&self, token: &str, path: &str, form: &[(&str, &str)]) -> (u16, String) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).form(form).send().await.unwrap();
        let to = r.headers().get("location").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), to)
    }
}

fn lock(file: &FileMeta, target: &Target) -> LockFile {
    LockFile { file_id: file.id, target: target.to_string(), sha256: file.sha256.clone(), by: "mara@example.com".into() }
}

/// The status and code of a refusal.
fn refused<T: std::fmt::Debug>(r: Result<T, tiny_core::http::ApiError>) -> (u16, String) {
    match r.unwrap_err() {
        tiny_core::http::ApiError::Status { status, body } => {
            let body: Value = serde_json::from_str(&body).unwrap_or_default();
            (status, body["code"].as_str().unwrap_or_default().to_string())
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_locked_file_stays_as_it_is_on_every_path() {
    let w = World::start("paths").await;
    let (files, stack) = (w.files(MEMBER), w.files(STACK));
    let (receipt, deal) = (Target::new("books", "receipt", 7), Target::new("crm", "deal", 3));
    let folder = files.create_folder(&CreateFolder { name: "2027".into(), parent_id: None }).await.unwrap();
    let file = files.upload_attachment(&receipt, "invoice.txt", b"first".to_vec()).await.unwrap();
    let file = files.upload_version(file.id, b"second".to_vec()).await.map(|f| FileMeta { id: file.id, ..f }).unwrap();
    assert!(!file.locked);
    files.attach(file.id, &deal).await.unwrap();

    let locked = stack.lock(&lock(&file, &receipt)).await.unwrap();
    assert!(locked.locked);
    assert_eq!(locked.sha256, file.sha256);
    // Again is fine: the app may have missed the first answer.
    assert!(stack.lock(&lock(&file, &receipt)).await.unwrap().locked);

    let no = (409, "file-locked".to_string());
    for token in [MEMBER, ADMIN, STACK] {
        let c = w.files(token);
        assert_eq!(refused(c.upload_version(file.id, b"third".to_vec()).await), no);
        assert_eq!(refused(c.move_file(file.id, Some(folder.id)).await), no);
        assert_eq!(refused(c.delete(file.id).await), no);
        assert_eq!(refused(c.detach(file.id, &receipt).await), no);
        let r = w.http.post(format!("{}/api/v1/files/{}/versions/1/restore", w.base, file.id)).bearer_auth(token).send().await.unwrap();
        assert_eq!(r.status(), 409);
    }
    // The pages.
    let id = file.id;
    assert_eq!(w.post(ADMIN, &format!("/files/{id}/delete"), &[]).await.0, 409);
    assert_eq!(w.post(ADMIN, &format!("/files/{id}/move"), &[("folder_id", "")]).await.0, 409);
    assert_eq!(w.post(ADMIN, &format!("/files/{id}/versions/1/restore"), &[]).await.0, 409);
    let form = [("target", "books:receipt:7"), ("return_to", "")];
    let (status, to) = w.post(MEMBER, &format!("/attach/{id}/detach"), &form).await;
    assert!(status == 303 && to.contains("file-locked"), "{status} {to}");
    let page = w.http.get(format!("{}/files/{id}", w.base)).bearer_auth(MEMBER).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("it is locked for that reason"), "{page}");
    for gone in ["/delete\"", "/move\"", "/versions\"", "/restore\""] {
        assert!(!page.contains(gone), "{gone}");
    }

    // Another record can let go of it.
    files.detach(id, &deal).await.unwrap();
    // Reading still works, and nothing was changed on the way.
    let now = files.get(id).await.unwrap();
    assert_eq!((now.version, now.sha256.as_str(), now.attachment_only), (2, file.sha256.as_str(), true));
    assert_eq!(files.download(id).await.unwrap(), b"second");
    assert_eq!(files.attachments(&receipt).await.unwrap().len(), 1);
    assert!(files.trash().await.unwrap().is_empty());
}

/// A document that was attached to a record and locked there keeps its
/// folder out of the trash, and nothing else in it goes either.
#[tokio::test]
async fn a_folder_with_a_locked_file_stays() {
    let w = World::start("folder").await;
    let (files, stack) = (w.files(MEMBER), w.files(STACK));
    let receipt = Target::new("books", "receipt", 7);
    let top = files.create_folder(&CreateFolder { name: "2027".into(), parent_id: None }).await.unwrap();
    let below = files.create_folder(&CreateFolder { name: "01".into(), parent_id: Some(top.id) }).await.unwrap();
    files.upload(Some(top.id), "notes.txt", b"notes".to_vec()).await.unwrap();
    let file = files.upload(Some(below.id), "invoice.txt", b"first".to_vec()).await.unwrap();
    files.attach(file.id, &receipt).await.unwrap();
    stack.lock(&lock(&file, &receipt)).await.unwrap();
    assert_eq!(refused(files.delete_folder(top.id).await), (409, "file-locked".into()));
    let live: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM files WHERE deleted_at IS NULL) + (SELECT COUNT(*) FROM folders WHERE deleted_at IS NULL)",
    )
    .fetch_one(&w.state.pool)
    .await
    .unwrap();
    assert_eq!(live, 4);
}

#[tokio::test]
async fn only_apps_lock_and_only_the_content_they_mean() {
    let w = World::start("who").await;
    let (files, stack) = (w.files(MEMBER), w.files(STACK));
    let receipt = Target::new("books", "receipt", 7);
    let file = files.upload_attachment(&receipt, "invoice.txt", b"first".to_vec()).await.unwrap();
    assert_eq!(refused(files.lock(&lock(&file, &receipt)).await).0, 403);
    assert_eq!(refused(w.files(ADMIN).lock(&lock(&file, &receipt)).await).0, 403);
    assert_eq!(refused(stack.lock(&lock(&file, &Target::new("books", "receipt", 8))).await).0, 404);

    // Replaced since the app looked at it: not locked.
    files.upload_version(file.id, b"other".to_vec()).await.unwrap();
    assert_eq!(refused(stack.lock(&lock(&file, &receipt)).await), (409, "file-changed".into()));
    assert!(!files.get(file.id).await.unwrap().locked);

    // In the trash: not there to be locked.
    let current = files.get(file.id).await.unwrap();
    files.delete(file.id).await.unwrap();
    assert_eq!(refused(stack.lock(&lock(&current, &receipt)).await).0, 404);
}

/// What the database itself refuses, whatever code asks: the trash purge,
/// and the release before this one.
#[tokio::test]
async fn the_database_keeps_locked_files_too() {
    let w = World::start("db").await;
    let receipt = Target::new("books", "receipt", 7);
    let file = w.files(MEMBER).upload_attachment(&receipt, "invoice.txt", b"first".to_vec()).await.unwrap();
    w.files(STACK).lock(&lock(&file, &receipt)).await.unwrap();
    let pool = &w.state.pool;
    assert!(db::is_locked_error(&db::purge(pool, file.id).await.unwrap_err()));
    assert!(service::purge(&w.state, file.id, "system").await.is_err());
    for sql in [
        "UPDATE files SET deleted_at = '2020-01-01T00:00:00.000Z'",
        "UPDATE files SET sha256 = 'x'",
        "UPDATE files SET folder_id = NULL, attachment_only = 0",
        "DELETE FROM files",
        "INSERT INTO file_versions (file_id, number, content_type, size, sha256) SELECT id, 9, 'text/plain', 1, 'x' FROM files",
        "UPDATE file_versions SET sha256 = 'x'",
        "DELETE FROM file_versions",
        "UPDATE attachments SET locked_at = NULL",
        "DELETE FROM attachments",
    ] {
        let e = sqlx::query(sql).execute(pool).await.expect_err(sql);
        assert!(db::is_locked_error(&e), "{sql}: {e}");
    }
    assert_eq!(service::purge_expired(&w.state).await.unwrap(), 0);
    assert_eq!(w.files(MEMBER).download(file.id).await.unwrap(), b"first");
}
