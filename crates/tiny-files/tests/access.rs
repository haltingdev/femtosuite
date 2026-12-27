//! Private folders (plan permissions.md step 2, ADR 37): a folder
//! restricted to groups is hidden, on every read path, from everyone
//! outside them — listings, single reads, downloads, search, uploads,
//! MCP — and a subfolder can only narrow access. Guests see only what
//! is shared with their groups. tiny-auth is faked by a local server.

use axum::http::HeaderMap;
use serde_json::{json, Value};
use tiny_files::access::Records;
use tiny_files::{AppState, BlobStore, Limits};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of group 10 (Buchhaltung).
const ACCOUNTS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Member in no group.
const OTHER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
/// Guest in group 10.
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
/// Guest in no group.
const LOST: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const STACK: &str = "stack-secret-for-files-access-tests";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, groups) = match token {
            ADMIN => (1, "admin", vec![]),
            ACCOUNTS => (2, "member", vec![10]),
            OTHER => (3, "member", vec![]),
            GUEST => (4, "guest", vec![10]),
            LOST => (5, "guest", vec![]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": groups}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    async fn groups(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {STACK}")) {
            return Err(axum::http::StatusCode::UNAUTHORIZED);
        }
        Ok(axum::Json(json!([{"id": 10, "name": "Buchhaltung"}, {"id": 20, "name": "Vertrieb"}])))
    }
    let app = axum::Router::new().route("/api/v1/session", get(session)).route("/api/v1/groups", get(groups));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

/// A record app: every member reads deals, only ACCOUNTS reads ticket 1;
/// ticket 2 is broken, ticket 3 answers with a redirect to a login page.
async fn fake_crm() -> String {
    use axum::extract::Path;
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Redirect, Response};
    use axum::routing::get;
    async fn ticket(headers: HeaderMap, Path(id): Path<i64>) -> Response {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string();
        match (id, token.as_str()) {
            (1, ACCOUNTS) => "{}".into_response(),
            (2, _) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            (3, _) => Redirect::to("/login").into_response(),
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }
    let app = axum::Router::new()
        .route("/api/v1/health", get(|| async { "{}" }))
        .route("/login", get(|| async { "please sign in" }))
        .route("/api/v1/deals/{id}", get(|| async { "{}" }))
        .route("/api/v1/tickets/{id}", get(ticket));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

struct World {
    base: String,
    http: reqwest::Client,
}

impl World {
    async fn get(&self, token: &str, path: &str) -> (u16, String) {
        let r = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
    async fn json(&self, token: &str, path: &str) -> Value {
        let (s, body) = self.get(token, path).await;
        assert_eq!(s, 200, "{path}: {body}");
        serde_json::from_str(&body).unwrap()
    }
    async fn post_json(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn put_access(&self, token: &str, folder: i64, groups: &[i64]) -> (u16, Value) {
        let r = self
            .http
            .put(format!("{}/api/v1/folders/{folder}/access", self.base))
            .bearer_auth(token)
            .json(&json!({"group_ids": groups}))
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn upload(&self, token: &str, folder: Option<i64>, name: &str, body: &str) -> (u16, Value) {
        let mut form = reqwest::multipart::Form::new();
        if let Some(f) = folder {
            form = form.text("folder_id", f.to_string());
        }
        form = form.part("file", reqwest::multipart::Part::bytes(body.as_bytes().to_vec()).file_name(name.to_string()));
        let r = self.http.post(format!("{}/api/v1/files", self.base)).bearer_auth(token).multipart(form).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn mcp(&self, token: &str, tool: &str, args: Value) -> String {
        let url = format!("{}/mcp", self.base);
        let post = |body: Value, session: Option<String>| {
            let mut req = self.http.post(&url).bearer_auth(token).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            req.send()
        };
        let init = post(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "access-test", "version": "1"}}}),
            None,
        )
        .await
        .unwrap();
        assert!(init.status().is_success(), "initialize: {}", init.status());
        let session = init.headers().get("mcp-session-id").map(|v| v.to_str().unwrap().to_string());
        let _ = init.text().await;
        let _ = post(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), session.clone()).await.unwrap();
        let res = post(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": tool, "arguments": args}}), session)
            .await
            .unwrap();
        res.text().await.unwrap()
    }
}

fn names(listing: &Value, key: &str) -> Vec<String> {
    listing[key].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn private_folders_on_every_read_path() {
    let auth_url = fake_auth().await;
    let tag = format!("access-{}", std::process::id());
    let db = std::env::temp_dir().join(format!("tiny-files-{tag}.db"));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let blobs = std::env::temp_dir().join(format!("tiny-files-{tag}-blobs"));
    let _ = std::fs::remove_dir_all(&blobs);
    let store = BlobStore::local(&blobs).unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    // Guests may upload here, so the folder rule is what refuses them.
    let mut state = AppState::new(pool, store, Limits { guest_uploads: true, ..Limits::with_max_bytes(1_000_000) });
    state.records = Records::default().with_app("crm", &fake_crm().await);
    let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };

    // Kunden (open) / Finanzen [10] / Löhne [20]; a file in each.
    let (s, kunden) = w.post_json(ADMIN, "/api/v1/folders", json!({"name": "Kunden"})).await;
    assert_eq!(s, 200, "{kunden}");
    let kunden = kunden["id"].as_i64().unwrap();
    let finanzen = w.post_json(ADMIN, "/api/v1/folders", json!({"name": "Finanzen"})).await.1["id"].as_i64().unwrap();
    let loehne = w.post_json(ADMIN, "/api/v1/folders", json!({"name": "Löhne", "parent_id": finanzen})).await.1["id"].as_i64().unwrap();
    let open_file = w.upload(ADMIN, Some(kunden), "angebot.txt", "offer").await.1[0]["id"].as_i64().unwrap();
    let fin_file = w.upload(ADMIN, Some(finanzen), "bilanz-geheim.txt", "balance sheet").await.1[0]["id"].as_i64().unwrap();
    let pay_file = w.upload(ADMIN, Some(loehne), "gehalt-geheim.txt", "salaries").await.1[0]["id"].as_i64().unwrap();
    let top_file = w.upload(ADMIN, None, "readme.txt", "hello").await.1[0]["id"].as_i64().unwrap();

    // Members may restrict only with one of their own groups kept.
    let (s, body) = w.put_access(OTHER, finanzen, &[10]).await;
    assert_eq!(s, 400, "{body}");
    assert_eq!(body["code"], "access-keep-own-group");
    assert_eq!(w.put_access(GUEST, kunden, &[10]).await.0, 404, "a folder the guest can't see");
    let (s, body) = w.put_access(ADMIN, finanzen, &[10, 99]).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("access-group-unknown")));
    assert_eq!(w.put_access(ACCOUNTS, finanzen, &[10]).await.0, 200);
    assert_eq!(w.put_access(ADMIN, loehne, &[20]).await.0, 200);

    assert_eq!(w.put_access(GUEST, finanzen, &[]).await.0, 403, "guests can't change access");

    // Listings.
    let top = |t| w.json(t, "/api/v1/files");
    assert_eq!(names(&top(ADMIN).await, "folders"), ["Finanzen", "Kunden"]);
    assert_eq!(names(&top(ACCOUNTS).await, "folders"), ["Finanzen", "Kunden"]);
    assert_eq!(names(&top(OTHER).await, "folders"), ["Kunden"]);
    assert_eq!(names(&top(OTHER).await, "files"), ["readme.txt"]);
    // A guest's top level is what was shared with them; no loose files.
    assert_eq!(names(&top(GUEST).await, "folders"), ["Finanzen"]);
    assert!(names(&top(GUEST).await, "files").is_empty());
    assert!(names(&top(LOST).await, "folders").is_empty());
    let fin = w.json(ACCOUNTS, &format!("/api/v1/files?folder_id={finanzen}")).await;
    assert_eq!(fin["folder"]["group_ids"], json!([10]));
    // Löhne needs group 20 as well: hidden from the accounts member.
    assert!(names(&fin, "folders").is_empty());
    assert_eq!(names(&w.json(ADMIN, &format!("/api/v1/files?folder_id={finanzen}")).await, "folders"), ["Löhne"]);
    let folders = w.json(OTHER, "/api/v1/folders").await;
    assert_eq!(folders.as_array().unwrap().len(), 1, "{folders}");

    // Hidden = 404 on single reads, downloads, web pages.
    for (token, path, want) in [
        (OTHER, format!("/api/v1/files?folder_id={finanzen}"), 404),
        (OTHER, format!("/api/v1/files/{fin_file}"), 404),
        (OTHER, format!("/api/v1/files/{fin_file}/content"), 404),
        (OTHER, format!("/d/{fin_file}"), 404),
        (OTHER, format!("/f/{finanzen}"), 404),
        (ACCOUNTS, format!("/api/v1/files/{pay_file}/content"), 404),
        (ACCOUNTS, format!("/f/{loehne}"), 404),
        (GUEST, format!("/api/v1/files/{open_file}"), 404),
        (GUEST, format!("/api/v1/files/{top_file}/content"), 404),
        (GUEST, format!("/f/{kunden}"), 404),
        (ACCOUNTS, format!("/api/v1/files/{fin_file}/content"), 200),
        (GUEST, format!("/api/v1/files/{fin_file}/content"), 200),
        (GUEST, format!("/f/{finanzen}"), 200),
        (ADMIN, format!("/api/v1/files/{pay_file}/content"), 200),
    ] {
        assert_eq!(w.get(token, &path).await.0, want, "{token:.4} {path}");
    }

    // Search.
    let search = |t| w.json(t, "/api/v1/search?q=geheim");
    assert_eq!(search(ADMIN).await["hits"].as_array().unwrap().len(), 2);
    assert_eq!(search(ACCOUNTS).await["hits"].as_array().unwrap().len(), 1);
    assert!(search(OTHER).await["hits"].as_array().unwrap().is_empty());
    let finanzen_hits = w.json(OTHER, "/api/v1/search?q=finanzen").await;
    assert!(finanzen_hits["hits"].as_array().unwrap().is_empty(), "{finanzen_hits}");

    // Uploads and new folders only where the caller sees.
    assert_eq!(w.upload(OTHER, Some(finanzen), "x.txt", "x").await.0, 404);
    assert_eq!(w.upload(GUEST, None, "x.txt", "x").await.0, 404);
    assert_eq!(w.upload(GUEST, Some(finanzen), "von-gast.txt", "x").await.0, 200);
    assert_eq!(w.post_json(OTHER, "/api/v1/folders", json!({"name": "x", "parent_id": finanzen})).await.0, 404);
    assert_eq!(w.post_json(GUEST, "/api/v1/folders", json!({"name": "x"})).await.0, 404);

    // MCP.
    let listed = w.mcp(OTHER, "list_files", json!({})).await;
    assert!(listed.contains("Kunden") && !listed.contains("Finanzen"), "{listed}");
    let found = w.mcp(OTHER, "search_files", json!({"q": "geheim"})).await;
    assert!(!found.contains("bilanz"), "{found}");
    let read = w.mcp(OTHER, "get_file_text", json!({"file_id": fin_file})).await;
    assert!(!read.contains("balance sheet"), "{read}");
    let read = w.mcp(ACCOUNTS, "get_file_text", json!({"file_id": fin_file})).await;
    assert!(read.contains("balance sheet"), "{read}");

    // The web page shows the lock and the access form with group names.
    let (s, page) = w.get(ACCOUNTS, &format!("/f/{finanzen}")).await;
    assert_eq!(s, 200);
    assert!(page.contains("Buchhaltung") && page.contains("name=\"group_10\" value=\"1\" checked"), "{page}");
    let (_, guest_page) = w.get(GUEST, &format!("/f/{finanzen}")).await;
    assert!(!guest_page.contains("/access\""), "guests get no access form");
    let (_, guest_top) = w.get(GUEST, "/").await;
    assert!(guest_top.contains("Shared with you") && guest_top.contains("Finanzen") && !guest_top.contains("Kunden"));

    // Attachments (plan files.md step 2): a record's list shows only what
    // the caller may see; guests can't attach or detach.
    let deal = "crm:deal:7";
    for id in [open_file, fin_file] {
        assert_eq!(w.post_json(ADMIN, "/api/v1/attachments", json!({"file_id": id, "target": deal})).await.0, 200);
    }
    let on_deal = |t| w.json(t, "/api/v1/attachments?target=crm:deal:7");
    let ids = |v: Value| v.as_array().unwrap().iter().map(|a| a["file"]["id"].as_i64().unwrap()).collect::<Vec<_>>();
    assert_eq!(ids(on_deal(ACCOUNTS).await), [open_file, fin_file]);
    assert_eq!(ids(on_deal(OTHER).await), [open_file]);
    assert_eq!(w.post_json(OTHER, "/api/v1/attachments", json!({"file_id": fin_file, "target": deal})).await.0, 404, "a hidden file");
    assert_eq!(w.post_json(GUEST, "/api/v1/attachments", json!({"file_id": fin_file, "target": deal})).await.0, 403);
    let (s, body) = w.post_json(ADMIN, "/api/v1/attachments", json!({"file_id": open_file, "target": "crm:user:1"})).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("target-invalid")));
    assert_eq!(w.get(GUEST, "/api/v1/attachments?target=crm:deal:7").await.0, 403, "guests get no attachment lists");
    let mcp = w.mcp(OTHER, "list_attachments", json!({"target": deal})).await;
    assert!(mcp.contains("angebot.txt") && !mcp.contains("bilanz"), "{mcp}");

    // Moving: into folders the mover sees; guests can't; a move changes
    // who sees the file.
    let mv = |token: &'static str, file: i64, folder: Option<i64>| {
        let w = &w;
        async move {
            w.http
                .post(format!("{}/api/v1/files/{file}/move", w.base))
                .bearer_auth(token)
                .json(&json!({"folder_id": folder}))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16()
        }
    };
    assert_eq!(mv(OTHER, open_file, Some(finanzen)).await, 404, "a folder OTHER can't see");
    assert_eq!(mv(OTHER, fin_file, Some(kunden)).await, 404, "a file OTHER can't see");
    assert_eq!(mv(GUEST, fin_file, Some(finanzen)).await, 403);
    assert_eq!(mv(ACCOUNTS, open_file, Some(finanzen)).await, 200);
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{open_file}")).await.0, 404, "now private");
    assert_eq!(mv(ACCOUNTS, open_file, Some(kunden)).await, 200);
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{open_file}")).await.0, 200);

    // Renaming, and moving folders: members, on what they see, into what
    // they see. A move changes who sees what is in the folder.
    let rename = json!({"name": "neu"});
    for (token, path, body, want) in [
        (GUEST, format!("/api/v1/files/{fin_file}/rename"), &rename, 403),
        (GUEST, format!("/api/v1/folders/{finanzen}/rename"), &rename, 403),
        (GUEST, format!("/api/v1/folders/{finanzen}/move"), &json!({}), 403),
        (OTHER, format!("/api/v1/files/{fin_file}/rename"), &rename, 404),
        (OTHER, format!("/api/v1/folders/{finanzen}/rename"), &rename, 404),
        (OTHER, format!("/api/v1/folders/{finanzen}/move"), &json!({"parent_id": kunden}), 404),
        (OTHER, format!("/api/v1/folders/{kunden}/move"), &json!({"parent_id": finanzen}), 404),
        // A hidden name is taken all the same, or the folder would hold it twice.
        (OTHER, "/api/v1/folders".to_string(), &json!({"name": "finanzen"}), 409),
        (ACCOUNTS, format!("/api/v1/folders/{kunden}/move"), &json!({"parent_id": finanzen}), 200),
    ] {
        let (s, answer) = w.post_json(token, &path, body.clone()).await;
        assert_eq!(s, want, "{token:.4} {path} {answer}");
    }
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{open_file}")).await.0, 404, "private with its folder");
    let (_, guest_page) = w.get(GUEST, &format!("/f/{finanzen}")).await;
    assert!(!guest_page.contains("/rename\"") && !guest_page.contains("/move\""), "guests get no such forms");
    let (s, back) = w.post_json(ACCOUNTS, &format!("/api/v1/folders/{kunden}/move"), json!({"parent_id": null})).await;
    assert_eq!((s, &back["parent_id"]), (200, &Value::Null));
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{open_file}")).await.0, 200);
    // A folder keeps its own restriction wherever it goes.
    let (s, moved) = w.post_json(ACCOUNTS, &format!("/api/v1/folders/{finanzen}/move"), json!({"parent_id": kunden})).await;
    assert_eq!((s, &moved["group_ids"]), (200, &json!([10])));
    assert_eq!(w.get(OTHER, &format!("/f/{finanzen}")).await.0, 404);
    assert_eq!(w.get(ACCOUNTS, &format!("/f/{loehne}")).await.0, 404, "nor does what is in it open up");
    assert_eq!(w.post_json(ACCOUNTS, &format!("/api/v1/folders/{finanzen}/move"), json!({})).await.0, 200);

    // The trash: members only, and only what they may see.
    assert_eq!(w.http.delete(format!("{}/api/v1/files/{fin_file}", w.base)).bearer_auth(GUEST).send().await.unwrap().status(), 403);
    assert_eq!(w.http.delete(format!("{}/api/v1/files/{fin_file}", w.base)).bearer_auth(OTHER).send().await.unwrap().status(), 404);
    assert_eq!(w.http.delete(format!("{}/api/v1/files/{fin_file}", w.base)).bearer_auth(ACCOUNTS).send().await.unwrap().status(), 204);
    assert_eq!(ids(on_deal(ACCOUNTS).await), [open_file], "a file in the trash leaves the record");
    assert!(w.json(OTHER, "/api/v1/trash").await.as_array().unwrap().is_empty());
    assert_eq!(w.json(ACCOUNTS, "/api/v1/trash").await.as_array().unwrap().len(), 1);
    // Removing for good needs files.delete.
    assert_eq!(w.http.delete(format!("{}/api/v1/trash/{fin_file}", w.base)).bearer_auth(ACCOUNTS).send().await.unwrap().status(), 403);
    assert_eq!(w.post_json(ACCOUNTS, &format!("/api/v1/trash/{fin_file}/restore"), json!({})).await.0, 200);
    assert_eq!(ids(on_deal(ACCOUNTS).await), [open_file, fin_file], "restored with its attachments");

    // Folders in the trash: members, on what they see, and never with a
    // folder in it that is hidden from them (Löhne, from ACCOUNTS).
    let del = |token: &'static str, path: String| {
        let w = &w;
        async move { w.http.delete(format!("{}/api/v1/{path}", w.base)).bearer_auth(token).send().await.unwrap().status().as_u16() }
    };
    assert_eq!(del(OTHER, format!("folders/{finanzen}")).await, 404);
    assert_eq!(del(GUEST, format!("folders/{finanzen}")).await, 403);
    assert_eq!(del(ACCOUNTS, format!("folders/{finanzen}")).await, 409, "holds a hidden folder");
    let (s, page) = w.get(ACCOUNTS, &format!("/f/{finanzen}")).await;
    assert!(s == 200 && page.contains("bilanz-geheim.txt"), "nothing happened");
    assert_eq!(del(ADMIN, format!("folders/{finanzen}")).await, 204);
    assert_eq!(w.get(GUEST, "/").await.0, 200, "the guest's top level without it");
    assert_eq!(w.put_access(ADMIN, finanzen, &[]).await.0, 404, "gone until it is restored");
    let folders_in_trash = |t| w.json(t, "/api/v1/trash/folders");
    assert!(folders_in_trash(OTHER).await.as_array().unwrap().is_empty());
    assert!(!w.get(OTHER, "/trash").await.1.contains("Finanzen"));
    // Counted is only what the reader may see.
    let (admin, accounts) = (folders_in_trash(ADMIN).await, folders_in_trash(ACCOUNTS).await);
    assert_eq!((&admin[0]["files"], &accounts[0]["files"]), (&json!(3), &json!(2)), "{admin} {accounts}");
    assert_eq!(del(ACCOUNTS, format!("trash/folders/{finanzen}")).await, 403, "needs files.delete");
    let restore = format!("/api/v1/trash/folders/{finanzen}/restore");
    assert_eq!(w.post_json(OTHER, &restore, json!({})).await.0, 404);
    assert_eq!(w.post_json(GUEST, &restore, json!({})).await.0, 403);
    let (s, back) = w.post_json(ACCOUNTS, &restore, json!({})).await;
    assert_eq!((s, &back["group_ids"]), (200, &json!([10])), "with its restriction");
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{fin_file}")).await.0, 404);
    assert_eq!(w.get(ACCOUNTS, &format!("/api/v1/files/{pay_file}")).await.0, 404);
    assert_eq!(w.get(ADMIN, &format!("/api/v1/files/{pay_file}")).await.0, 200);

    // Lifting the restriction opens the folder again.
    assert_eq!(w.put_access(ADMIN, finanzen, &[]).await.0, 200);
    assert_eq!(w.get(OTHER, &format!("/api/v1/files/{fin_file}/content")).await.0, 200);
    assert_eq!(w.get(GUEST, &format!("/f/{finanzen}")).await.0, 404, "nothing shared with the guest any more");

    let _ = std::fs::remove_file(&db);
    let _ = std::fs::remove_dir_all(&blobs);
}

/// ADR 59: with the session cookie, only tiny-files' own pages may
/// write, except the attachment forms, which the other suite apps'
/// record pages post straight here (ADR 45). Those take the suite
/// apps' origins and no other host of the site.
#[tokio::test]
async fn attachment_forms_take_suite_origins_everything_else_only_our_own() {
    let auth_url = fake_auth().await;
    let tag = format!("origins-{}", std::process::id());
    let db = std::env::temp_dir().join(format!("tiny-files-{tag}.db"));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let blobs = std::env::temp_dir().join(format!("tiny-files-{tag}-blobs"));
    let _ = std::fs::remove_dir_all(&blobs);
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let mut state = AppState::new(
        pool,
        BlobStore::local(&blobs).unwrap(),
        Limits { max_file_bytes: 1_000_000, quota_bytes: None, trash_days: 30, guest_uploads: false },
    );
    state.records = Records::default().with_app("crm", &fake_crm().await);
    let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state, auth).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    // The CRM's public origin (the registry's default) and its deal page.
    let crm = "http://127.0.0.1:3000";
    let upload = |origin: Option<&'static str>, site: &'static str| {
        let form = reqwest::multipart::Form::new()
            .text("return_to", format!("{crm}/deals/4"))
            .text("target", "crm:deal:4")
            .part("file", reqwest::multipart::Part::bytes(b"note".to_vec()).file_name("Notiz.txt"));
        let mut req =
            http.post(format!("{base}/attach/upload")).header("cookie", format!("tiny_session={ACCOUNTS}")).header("sec-fetch-site", site);
        if let Some(origin) = origin {
            req = req.header("origin", origin);
        }
        async move { req.multipart(form).send().await.unwrap() }
    };
    let attached = || async {
        let r = http.get(format!("{base}/api/v1/attachments?target=crm:deal:4")).bearer_auth(ACCOUNTS).send().await.unwrap();
        r.json::<Value>().await.unwrap().as_array().unwrap().len()
    };

    // Some other host that shares the site, or a page that hides its origin: refused, nothing stored.
    assert_eq!(upload(Some("http://127.0.0.1:9"), "same-site").await.status(), 403);
    assert_eq!(upload(Some("null"), "cross-site").await.status(), 403);
    assert_eq!(upload(None, "same-site").await.status(), 403);
    assert_eq!(attached().await, 0);
    // The CRM's record page: stored, and back to the record.
    let r = upload(Some(crm), "same-site").await;
    assert_eq!((r.status().as_u16(), r.headers()["location"].to_str().unwrap()), (303, "http://127.0.0.1:3000/deals/4#attachments"));
    assert_eq!(attached().await, 1);

    // The rest of tiny-files is not open to the CRM's pages…
    let folders = |headers: &'static [(&'static str, &'static str)]| {
        let mut req =
            http.post(format!("{base}/folders")).header("cookie", format!("tiny_session={ACCOUNTS}")).form(&[("name", "Von nebenan")]);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        async move { req.send().await.unwrap().status().as_u16() }
    };
    assert_eq!(folders(&[("origin", "http://127.0.0.1:3000"), ("sec-fetch-site", "same-site")]).await, 403);
    // …only to its own.
    assert_eq!(folders(&[("sec-fetch-site", "same-origin")]).await, 303);
    let listing: Value = http.get(format!("{base}/api/v1/files")).bearer_auth(ACCOUNTS).send().await.unwrap().json().await.unwrap();
    assert_eq!(names(&listing, "folders"), ["Von nebenan"]);
}

/// ADR 62: a file uploaded to a record is for those who may read the
/// record, on every path that shows, changes or restores it. No clear
/// "yes" from the record's app means no.
#[tokio::test]
async fn uploads_to_a_record_follow_the_record() {
    let auth_url = fake_auth().await;
    let dir = std::env::temp_dir().join(format!("tiny-files-records-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("files.db").display()), tiny_files::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let mut state = AppState::new(pool, BlobStore::local(dir.join("blobs")).unwrap(), Limits::with_max_bytes(1_000_000));
    // The wiki is down.
    state.records = Records::default().with_app("crm", &fake_crm().await).with_app("wiki", "http://127.0.0.1:1");
    let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let upload_to = |token: &'static str, target: &'static str, name: &'static str| {
        let form = reqwest::multipart::Form::new()
            .text("target", target)
            .part("file", reqwest::multipart::Part::bytes(b"confidential".to_vec()).file_name(name));
        let req = w.http.post(format!("{}/api/v1/files", w.base)).bearer_auth(token).multipart(form);
        async move {
            let r = req.send().await.unwrap();
            (r.status().as_u16(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };
    let delete = |token: &'static str, path: String| {
        let req = w.http.delete(format!("{}{path}", w.base)).bearer_auth(token);
        async move { req.send().await.unwrap().status().as_u16() }
    };

    let (s, body) = upload_to(ACCOUNTS, "crm:ticket:1", "geheim.txt").await;
    assert_eq!(s, 200, "{body}");
    let id = body[0]["id"].as_i64().unwrap();

    // Every read, for everyone.
    let list = "/api/v1/attachments?target=crm:ticket:1".to_string();
    let reads = [
        format!("/api/v1/files/{id}"),
        format!("/api/v1/files/{id}/content"),
        format!("/api/v1/files/{id}/versions"),
        format!("/api/v1/files/{id}/versions/1/content"),
        format!("/api/v1/files/{id}/attachments"),
        format!("/d/{id}"),
        format!("/d/{id}/v/1"),
        format!("/files/{id}"),
        list.clone(),
        "/attach/pick?target=crm:ticket:1".to_string(),
    ];
    for path in &reads {
        // OTHER first, so a remembered "yes" for ACCOUNTS can't leak.
        assert_eq!(w.get(OTHER, path).await.0, 404, "OTHER {path}");
        for token in [ACCOUNTS, ADMIN, STACK] {
            assert_eq!(w.get(token, path).await.0, 200, "{token:.4} {path}");
        }
        assert_eq!(w.get(OTHER, path).await.0, 404, "OTHER again {path}");
        assert!([403, 404].contains(&w.get(GUEST, path).await.0), "GUEST {path}");
    }
    let mcp = w.mcp(OTHER, "get_file_text", json!({"file_id": id})).await;
    assert!(!mcp.contains("confidential"), "{mcp}");
    let mcp = w.mcp(OTHER, "list_attachments", json!({"target": "crm:ticket:1"})).await;
    assert!(!mcp.contains("geheim"), "{mcp}");
    assert!(w.mcp(ACCOUNTS, "get_file_text", json!({"file_id": id})).await.contains("confidential"));

    // Two tokens in one request: the app is asked as the user the
    // middleware let in (the bearer token's), not as the cookie's.
    let r = w.http.get(format!("{}/d/{id}", w.base)).bearer_auth(OTHER).header("cookie", format!("tiny_session={ACCOUNTS}"));
    assert_eq!(r.send().await.unwrap().status(), 404);
    let r = w.http.get(format!("{}/d/{id}", w.base)).header("cookie", format!("tiny_session={ACCOUNTS}"));
    assert_eq!(r.send().await.unwrap().status(), 200, "the browser's way in");

    // Every change.
    assert_eq!(w.post_json(OTHER, "/api/v1/attachments", json!({"file_id": id, "target": "crm:deal:1"})).await.0, 404);
    assert_eq!(w.post_json(OTHER, &format!("/api/v1/files/{id}/move"), json!({"folder_id": null})).await.0, 404);
    assert_eq!(delete(OTHER, format!("/api/v1/files/{id}")).await, 404);
    assert_eq!(delete(OTHER, format!("{list}&file_id={id}")).await, 404);
    let form = reqwest::multipart::Form::new().part("file", reqwest::multipart::Part::bytes(b"v2".to_vec()).file_name("x"));
    let r = w.http.post(format!("{}/api/v1/files/{id}/versions", w.base)).bearer_auth(OTHER).multipart(form).send().await.unwrap();
    assert_eq!(r.status(), 404);

    // Nothing can be put on a record the caller can't read either, by
    // upload or from the documents.
    let (s, body) = upload_to(OTHER, "crm:ticket:1", "x.txt").await;
    assert_eq!((s, body["code"].as_str()), (404, Some("record-not-found")));
    let doc = w.upload(OTHER, None, "preise.txt", "prices").await.1[0]["id"].as_i64().unwrap();
    assert_eq!(w.post_json(OTHER, "/api/v1/attachments", json!({"file_id": doc, "target": "crm:ticket:1"})).await.0, 404);
    assert_eq!(w.json(ACCOUNTS, &list).await.as_array().unwrap().len(), 1);

    // Off its last record: in the trash, still only for those who may
    // read the record; restored, it is back on it.
    assert_eq!(delete(ACCOUNTS, format!("{list}&file_id={id}")).await, 204);
    assert!(w.json(ACCOUNTS, &list).await.as_array().unwrap().is_empty());
    assert!(w.json(OTHER, "/api/v1/trash").await.as_array().unwrap().is_empty());
    assert!(!w.get(OTHER, "/trash").await.1.contains("geheim"));
    assert_eq!(w.json(ACCOUNTS, "/api/v1/trash").await.as_array().unwrap().len(), 1);
    assert_eq!(w.post_json(OTHER, &format!("/api/v1/trash/{id}/restore"), json!({})).await.0, 404);
    assert_eq!(w.post_json(ACCOUNTS, &format!("/api/v1/trash/{id}/restore"), json!({})).await.0, 200);
    assert_eq!(w.json(ACCOUNTS, &list).await.as_array().unwrap().len(), 1);

    // On a second record that OTHER may read, they see the file there,
    // and still not the first record's list.
    assert_eq!(w.post_json(ACCOUNTS, "/api/v1/attachments", json!({"file_id": id, "target": "crm:deal:1"})).await.0, 200);
    assert_eq!(w.get(OTHER, &format!("/d/{id}")).await.0, 200);
    assert_eq!(w.get(OTHER, &list).await.0, 404);

    // An app that is broken or down: 503, not the file and not a 404. A
    // redirect to a login page is no answer either. Admins aren't asked.
    for (target, why) in [("crm:ticket:2", "broken"), ("crm:ticket:3", "redirect"), ("wiki:page:1", "down")] {
        let (s, body) = upload_to(ADMIN, target, "scan.txt").await;
        assert_eq!(s, 200, "{why}: {body}");
        let id = body[0]["id"].as_i64().unwrap();
        assert_eq!(w.get(ACCOUNTS, &format!("/api/v1/files/{id}/content")).await.0, 503, "{why}");
        assert_eq!(w.get(ACCOUNTS, &format!("/api/v1/attachments?target={target}")).await.0, 503, "{why}");
        let (s, body) = upload_to(ACCOUNTS, target, "scan.txt").await;
        assert_eq!((s, body["code"].as_str()), (503, Some("record-unavailable")), "{why}");
        assert_eq!(w.get(ADMIN, &format!("/api/v1/files/{id}/content")).await.0, 200, "{why}");
        // In the trash the file is left out until the app answers.
        assert_eq!(delete(ADMIN, format!("/api/v1/files/{id}")).await, 204);
        assert!(w.json(ACCOUNTS, "/api/v1/trash").await.as_array().unwrap().is_empty(), "{why}");
    }
    // The panel's form comes back to the record with the reason.
    let form = reqwest::multipart::Form::new()
        .text("return_to", "http://127.0.0.1:3005/p/1")
        .text("target", "wiki:page:1")
        .part("file", reqwest::multipart::Part::bytes(b"x".to_vec()).file_name("x.txt"));
    let r = http.post(format!("{}/attach/upload", w.base)).bearer_auth(ACCOUNTS).multipart(form).send().await.unwrap();
    assert_eq!(r.headers()["location"], "http://127.0.0.1:3005/p/1?files_error=record-unavailable#attachments");

    let _ = std::fs::remove_dir_all(&dir);
}

/// One instance with a folder shared with the guest's group and a file
/// in it; returns the folder's and the file's id.
async fn boot_shared_folder(tag: &str, limits: Limits) -> (World, i64, i64) {
    let auth_url = fake_auth().await;
    let dir = std::env::temp_dir().join(format!("tiny-files-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("files.db").display()), tiny_files::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let mut state = AppState::new(pool, BlobStore::local(dir.join("blobs")).unwrap(), limits);
    state.records = Records::default().with_app("crm", &fake_crm().await);
    let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state, auth).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let w = World { base: format!("http://{addr}"), http };
    let folder = w.post_json(ADMIN, "/api/v1/folders", json!({"name": "Finanzen"})).await.1["id"].as_i64().unwrap();
    assert_eq!(w.put_access(ADMIN, folder, &[10]).await.0, 200);
    // A member uploads as before.
    let (s, uploaded) = w.upload(ACCOUNTS, Some(folder), "bilanz.txt", "balance sheet").await;
    assert_eq!(s, 200, "{uploaded}");
    (w, folder, uploaded[0]["id"].as_i64().unwrap())
}

impl World {
    /// A multipart POST with one file; `fields` come before it.
    async fn post_file(&self, token: &str, path: &str, fields: &[(&str, String)], body: &str) -> (u16, String) {
        let mut form = reqwest::multipart::Form::new();
        for (k, v) in fields {
            form = form.text(k.to_string(), v.clone());
        }
        form = form.part("file", reqwest::multipart::Part::bytes(body.as_bytes().to_vec()).file_name("von-gast.txt"));
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).multipart(form).send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }
}

/// Out of the box a guest adds no bytes, by any route, and sees no
/// control that would; reading stays as it was.
#[tokio::test]
async fn guests_do_not_upload_by_default() {
    let (w, folder, file) = boot_shared_folder("guests-off", Limits::with_max_bytes(1_000_000)).await;
    let in_folder = [("folder_id", folder.to_string())];

    // The REST API: 403 with a code and a message.
    let (s, body) = w.post_file(GUEST, "/api/v1/files", &in_folder, "x").await;
    assert_eq!(s, 403, "{body}");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["code"], "upload-not-for-guests");
    assert!(body["error"].as_str().unwrap().contains("Guests can't upload"), "{body}");
    let (s, body) = w.post_file(GUEST, &format!("/api/v1/files/{file}/versions"), &[], "new content").await;
    assert_eq!(s, 403, "{body}");
    assert!(body.contains("upload-not-for-guests"), "{body}");
    // Not even where a guest sees nothing: the answer is the same.
    assert_eq!(w.post_file(LOST, "/api/v1/files", &in_folder, "x").await.0, 403);

    // The web forms: the page again, with the reason.
    let (s, page) = w.post_file(GUEST, "/upload", &in_folder, "x").await;
    assert_eq!(s, 403);
    assert!(page.contains("Guests can&#x27;t upload files here") || page.contains("Guests can't upload files here"), "{page}");
    let (s, page) = w.post_file(GUEST, &format!("/files/{file}/versions"), &[], "new content").await;
    assert_eq!(s, 403);
    assert!(page.contains("role=\"alert\""), "{page}");
    // A record's panel is for members anyway (ADR 45).
    let (s, _) = w.post_file(GUEST, "/attach/upload", &[("target", "crm:deal:7".to_string())], "x").await;
    assert_eq!(s, 403);

    // Nothing was stored.
    let listing = w.json(ADMIN, &format!("/api/v1/files?folder_id={folder}")).await;
    assert_eq!(names(&listing, "files"), ["bilanz.txt"]);
    assert_eq!(w.json(ADMIN, &format!("/api/v1/files/{file}")).await["version"], 1);

    // No upload controls for the guest; the member has them.
    let (s, guest_folder) = w.get(GUEST, &format!("/f/{folder}")).await;
    assert_eq!(s, 200);
    assert!(guest_folder.contains("bilanz.txt"));
    assert!(!guest_folder.contains("action=\"/upload\"") && !guest_folder.contains("type=\"file\""), "{guest_folder}");
    assert!(!guest_folder.contains("data-drop-hint"), "{guest_folder}");
    let (_, guest_file) = w.get(GUEST, &format!("/files/{file}")).await;
    assert!(!guest_file.contains("/versions\"") && !guest_file.contains("type=\"file\""), "{guest_file}");
    let (_, member_folder) = w.get(ACCOUNTS, &format!("/f/{folder}")).await;
    assert!(member_folder.contains("action=\"/upload\"") && member_folder.contains("data-drop-hint"), "{member_folder}");
    let (_, member_file) = w.get(ACCOUNTS, &format!("/files/{file}")).await;
    assert!(member_file.contains(&format!("action=\"/files/{file}/versions\"")), "{member_file}");

    // Reading and downloading stay.
    assert_eq!(w.get(GUEST, &format!("/api/v1/files/{file}/content")).await, (200, "balance sheet".to_string()));
    assert_eq!(w.get(GUEST, &format!("/d/{file}")).await.0, 200);
}

/// `TINY_FILES_GUEST_UPLOADS=1`: a guest uploads into what is shared
/// with them, as before the default changed.
#[tokio::test]
async fn guests_upload_when_the_operator_allows_it() {
    let limits = Limits { guest_uploads: true, ..Limits::with_max_bytes(1_000_000) };
    let (w, folder, file) = boot_shared_folder("guests-on", limits).await;
    let in_folder = [("folder_id", folder.to_string())];

    assert_eq!(w.post_file(GUEST, "/api/v1/files", &in_folder, "one").await.0, 200);
    assert_eq!(w.post_file(GUEST, &format!("/api/v1/files/{file}/versions"), &[], "two").await.0, 200);
    assert_eq!(w.post_file(GUEST, "/upload", &in_folder, "three").await.0, 303);
    assert_eq!(w.post_file(GUEST, &format!("/files/{file}/versions"), &[], "four").await.0, 303);
    assert_eq!(w.json(ADMIN, &format!("/api/v1/files/{file}")).await["version"], 3);
    let listing = w.json(ADMIN, &format!("/api/v1/files?folder_id={folder}")).await;
    assert_eq!(listing["files"].as_array().unwrap().len(), 3, "{listing}");

    // Still only where the guest sees, and never to a record (ADR 45).
    assert_eq!(w.post_file(GUEST, "/api/v1/files", &[], "top level").await.0, 404);
    assert_eq!(w.post_file(GUEST, "/attach/upload", &[("target", "crm:deal:7".to_string())], "x").await.0, 403);

    let (_, guest_folder) = w.get(GUEST, &format!("/f/{folder}")).await;
    assert!(guest_folder.contains("action=\"/upload\"") && guest_folder.contains("data-drop-hint"), "{guest_folder}");
    let (_, guest_file) = w.get(GUEST, &format!("/files/{file}")).await;
    assert!(guest_file.contains(&format!("action=\"/files/{file}/versions\"")), "{guest_file}");
}
