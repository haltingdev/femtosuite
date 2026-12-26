//! Who sees which tickets (email-tickets step 5): a `members` mailbox's
//! tickets are hidden from other users on every read path — web pages,
//! REST, MCP, the dashboard, the contact page, raw mail — while members,
//! admins and the stack secret see them. A hidden ticket is a 404.
//! tiny-auth is faked by a local server (session check + directory).

use std::path::PathBuf;
use std::sync::Arc;

use axum::http::HeaderMap;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_crm::mail::{ingest_mail, mailboxes, Ingested, MailSettings};
use tiny_crm_api::MailboxInput;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MEMBER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OTHER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const STACK: &str = "stack-secret-for-access-tests";

fn user(id: i64, email: &str, role: &str) -> Value {
    json!({"id": id, "email": email, "name": email.split('@').next().unwrap(), "role": role, "created_at": "2026-01-01T00:00:00Z"})
}

/// Groups the fake tiny-auth knows: (id, name, member user ids).
type Groups = std::sync::Arc<std::sync::Mutex<Vec<(i64, String, Vec<i64>)>>>;

/// A stand-in for tiny-auth: `/api/v1/session` maps the tokens to
/// users (with their groups), `/api/v1/users` and `/api/v1/groups` are
/// the directory (stack secret only), and the admin group endpoints
/// accept the admin's token only.
async fn fake_auth() -> (String, Groups) {
    use axum::extract::{Path, State};
    use axum::routing::{get, post, put};
    fn bearer(headers: &HeaderMap) -> String {
        headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string()
    }
    async fn session(State(groups): State<Groups>, headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let mut u = match bearer(&headers).as_str() {
            ADMIN => user(1, "admin@example.com", "admin"),
            MEMBER => user(2, "member@example.com", "member"),
            OTHER => user(3, "other@example.com", "member"),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        let id = u["id"].as_i64().unwrap();
        let mine: Vec<i64> = groups.lock().unwrap().iter().filter(|g| g.2.contains(&id)).map(|g| g.0).collect();
        u["groups"] = json!(mine);
        Ok(axum::Json(json!({"user": u, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    async fn users(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        if bearer(&headers) != STACK {
            return Err(axum::http::StatusCode::UNAUTHORIZED);
        }
        Ok(axum::Json(json!([
            {"id": 1, "email": "admin@example.com", "name": "Admin"},
            {"id": 2, "email": "member@example.com", "name": "Mia Member"},
            {"id": 3, "email": "other@example.com", "name": "Otto Other"},
        ])))
    }
    async fn list_groups(State(groups): State<Groups>, headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        if bearer(&headers) != STACK {
            return Err(axum::http::StatusCode::UNAUTHORIZED);
        }
        let list: Vec<Value> = groups.lock().unwrap().iter().map(|g| json!({"id": g.0, "name": g.1})).collect();
        Ok(axum::Json(json!(list)))
    }
    async fn create(
        State(groups): State<Groups>,
        headers: HeaderMap,
        axum::Json(body): axum::Json<Value>,
    ) -> Result<(axum::http::StatusCode, axum::Json<Value>), (axum::http::StatusCode, axum::Json<Value>)> {
        if bearer(&headers) != ADMIN {
            return Err((axum::http::StatusCode::FORBIDDEN, axum::Json(json!({"error": "admin role required"}))));
        }
        let name = body["name"].as_str().unwrap().to_string();
        let mut g = groups.lock().unwrap();
        if g.iter().any(|x| x.1.eq_ignore_ascii_case(&name)) {
            return Err((axum::http::StatusCode::BAD_REQUEST, axum::Json(json!({"error": "taken", "code": "group-name-taken"}))));
        }
        let id = 50 + g.len() as i64;
        g.push((id, name.clone(), vec![]));
        Ok((axum::http::StatusCode::CREATED, axum::Json(json!({"id": id, "name": name, "created_at": "2026-12-20T00:00:00Z"}))))
    }
    async fn members(
        State(groups): State<Groups>,
        headers: HeaderMap,
        Path(id): Path<i64>,
        axum::Json(body): axum::Json<Value>,
    ) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        if bearer(&headers) != ADMIN {
            return Err(axum::http::StatusCode::FORBIDDEN);
        }
        let ids: Vec<i64> = body["user_ids"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect();
        let mut g = groups.lock().unwrap();
        let group = g.iter_mut().find(|x| x.0 == id).ok_or(axum::http::StatusCode::NOT_FOUND)?;
        group.2 = ids;
        Ok(axum::Json(json!({"id": id, "name": group.1, "created_at": "2026-12-20T00:00:00Z", "members": [], "capabilities": []})))
    }
    let groups: Groups = Default::default();
    // "Board" is taken already: the conversion must pick another name.
    groups.lock().unwrap().push((40, "board".into(), vec![]));
    let app = axum::Router::new()
        .route("/api/v1/session", get(session))
        .route("/api/v1/users", get(users))
        .route("/api/v1/groups", get(list_groups))
        .route("/api/v1/admin/groups", post(create))
        .route("/api/v1/admin/groups/{id}/members", put(members))
        .with_state(groups.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), groups)
}

struct World {
    base: String,
    pool: SqlitePool,
    settings: MailSettings,
    auth: tiny_auth_client::AuthClient,
    groups: Groups,
    restricted: i64,
    secret_ticket: i64,
    secret_message: i64,
    public_ticket: i64,
    contact_id: i64,
    dir: PathBuf,
}

fn mailbox(name: &str, address: &str, visibility: &str, members: Vec<i64>) -> MailboxInput {
    MailboxInput {
        name: name.into(),
        address: address.into(),
        enabled: true,
        auto_create_contacts: true,
        auth_kind: "password".into(),
        imap_tls: "tls".into(),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        move_folder: "Tickets/Imported".into(),
        smtp_tls: "starttls".into(),
        visibility: visibility.into(),
        member_ids: Some(members),
        ..Default::default()
    }
}

async fn world(tag: &str) -> World {
    let dir = std::env::temp_dir().join(format!("tiny-crm-access-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    // The mailboxes here are on `localhost`, as with a mail server on the same host.
    let settings = MailSettings::for_tests(dir.join("mail"))
        .with_backend(Arc::new(tiny_mail_core::FakeBackend::new()))
        .with_internal_hosts(tiny_core::net::InternalHosts::Allow);
    let key = settings.secret_key.clone();
    let restricted = mailboxes::create(&pool, key.as_ref(), &mailbox("Board", "board@example.com", "members", vec![2])).await.unwrap();
    let open = mailboxes::create(&pool, key.as_ref(), &mailbox("Support", "support@example.com", "everyone", vec![])).await.unwrap();

    let secret = "From: Ada <ada@customer.test>\r\nTo: board@example.com\r\nSubject: Secret merger\r\n\
        Message-ID: <s1@customer.test>\r\n\r\nConfidential.\r\n";
    let (secret_ticket, secret_message) = match ingest_mail(&pool, &settings, &restricted, secret.as_bytes()).await.unwrap() {
        Ingested::Created { ticket_id, message_id } => (ticket_id, message_id),
        other => panic!("{other:?}"),
    };
    // Same contact writes to the open mailbox too.
    let public = "From: Ada <ada@customer.test>\r\nTo: support@example.com\r\nSubject: Public question\r\n\
        Message-ID: <p1@customer.test>\r\n\r\nHello.\r\n";
    let public_ticket = match ingest_mail(&pool, &settings, &open, public.as_bytes()).await.unwrap() {
        Ingested::Created { ticket_id, .. } => ticket_id,
        other => panic!("{other:?}"),
    };
    sqlx::query("INSERT INTO tickets (subject) VALUES ('Phone call')").execute(&pool).await.unwrap();
    let contact_id: i64 = sqlx::query_scalar("SELECT id FROM contacts WHERE email = 'ada@customer.test'").fetch_one(&pool).await.unwrap();

    let (auth_url, groups) = fake_auth().await;
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(pool.clone(), settings.clone(), auth.clone()).await.unwrap();
    World {
        base: format!("http://{addr}"),
        pool,
        settings,
        auth,
        groups,
        restricted: restricted.id,
        secret_ticket,
        secret_message,
        public_ticket,
        contact_id,
        dir,
    }
}

impl World {
    async fn get(&self, token: &str, path: &str) -> (u16, String) {
        let res = reqwest::Client::new().get(format!("{}{path}", self.base)).bearer_auth(token).send().await.unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    }

    async fn post_form(&self, token: &str, path: &str, body: &str) -> u16 {
        reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    async fn send(&self, token: &str, method: reqwest::Method, path: &str, body: Value) -> u16 {
        reqwest::Client::new()
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    /// Call an MCP tool over the streamable HTTP transport.
    async fn mcp(&self, token: &str, tool: &str, args: Value) -> Value {
        let c = reqwest::Client::new();
        let url = format!("{}/mcp", self.base);
        let post = |body: Value, session: Option<String>| {
            let mut req = c.post(&url).bearer_auth(token).header("accept", "application/json, text/event-stream").json(&body);
            if let Some(s) = session {
                req = req.header("mcp-session-id", s);
            }
            req.send()
        };
        let init = post(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "access-test", "version": "1"}}}),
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
        let text = res.text().await.unwrap();
        let data = text
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .rfind(|d| !d.is_empty())
            .map(str::to_string)
            .unwrap_or(text);
        serde_json::from_str(&data).unwrap_or_else(|e| panic!("{e}: {data}"))
    }
}

fn mcp_text(v: &Value) -> String {
    v.to_string()
}

#[tokio::test]
async fn members_only_tickets_are_hidden_on_every_read_path() {
    let w = world("paths").await;
    let (s, m) = (w.secret_ticket, w.secret_message);

    // --- Web pages ---
    let (_, list) = w.get(OTHER, "/tickets").await;
    assert!(list.contains("Public question") && list.contains("Phone call"));
    assert!(!list.contains("Secret merger"), "tickets list");
    assert!(!list.contains("Board"), "the filter tabs don't name the hidden mailbox");
    let (_, filtered) = w.get(OTHER, &format!("/tickets?mailbox={}", w.restricted)).await;
    assert!(!filtered.contains("Secret merger"), "mailbox filter");
    assert_eq!(w.get(OTHER, &format!("/tickets/{s}")).await.0, 404, "ticket detail");
    assert_eq!(w.get(OTHER, &format!("/tickets/{s}/edit")).await.0, 404, "edit form");
    let (_, dash) = w.get(OTHER, "/").await;
    assert!(!dash.contains("Secret merger"), "dashboard recent tickets");
    let (_, contact) = w.get(OTHER, &format!("/contacts/{}", w.contact_id)).await;
    assert!(contact.contains("Public question") && !contact.contains("Secret merger"), "contact page");
    assert_eq!(w.get(OTHER, &format!("/web/messages/{m}/raw")).await.0, 404, "raw mail");

    // Writes need to see the ticket too.
    assert_eq!(w.post_form(OTHER, &format!("/web/tickets/{s}/messages"), "direction=outbound&body=hi").await, 404);
    assert_eq!(w.post_form(OTHER, &format!("/web/tickets/{s}/status"), "status=closed").await, 404);
    assert_eq!(w.post_form(OTHER, &format!("/tickets/{s}/edit"), "subject=x&status=open").await, 404);
    assert_eq!(w.post_form(OTHER, &format!("/web/tickets/{s}/delete"), "next=/tickets").await, 404);
    assert_eq!(w.post_form(OTHER, &format!("/web/messages/{m}/delete"), "next=/tickets").await, 404);
    assert_eq!(w.post_form(OTHER, &format!("/web/messages/{m}/retry"), "").await, 404);

    // --- REST ---
    let (_, api_list) = w.get(OTHER, "/api/v1/tickets").await;
    let api_list: Vec<Value> = serde_json::from_str(&api_list).unwrap();
    assert_eq!(api_list.len(), 2);
    assert!(api_list.iter().all(|t| t["id"] != s));
    assert_eq!(w.get(OTHER, &format!("/api/v1/tickets/{s}")).await.0, 404);
    assert_eq!(w.get(OTHER, &format!("/api/v1/tickets/{s}/messages")).await.0, 404);
    let post = json!({"ticket_id": s, "direction": "outbound", "body": "hi"});
    assert_eq!(w.send(OTHER, reqwest::Method::POST, &format!("/api/v1/tickets/{s}/messages"), post).await, 404);
    let status = json!({"status": "closed"});
    assert_eq!(w.send(OTHER, reqwest::Method::POST, &format!("/api/v1/tickets/{s}/status"), status).await, 404);
    assert_eq!(w.send(OTHER, reqwest::Method::DELETE, &format!("/api/v1/tickets/{s}"), json!(null)).await, 404);
    assert_eq!(w.send(OTHER, reqwest::Method::DELETE, &format!("/api/v1/messages/{m}"), json!(null)).await, 404);
    let (_, stats) = w.get(OTHER, "/api/v1/stats").await;
    let stats: Value = serde_json::from_str(&stats).unwrap();
    assert_eq!(stats["tickets_open"], 2, "ticket counts");

    // --- MCP ---
    let listed = mcp_text(&w.mcp(OTHER, "list_tickets", json!({})).await);
    assert!(listed.contains("Public question") && !listed.contains("Secret merger"), "{listed}");
    let read = w.mcp(OTHER, "read_ticket", json!({"ticket_id": s})).await;
    assert!(read.get("error").is_some() || read["result"]["isError"] == true, "{read}");
    assert!(!mcp_text(&read).contains("Confidential"));
    let added = w.mcp(OTHER, "add_message", json!({"ticket_id": s, "direction": "outbound", "body": "hi"})).await;
    assert!(added.get("error").is_some() || added["result"]["isError"] == true, "{added}");
    let mcp_stats = mcp_text(&w.mcp(OTHER, "stats", json!({})).await);
    assert!(mcp_stats.contains("\"tickets_open\":2") || mcp_stats.contains("\\\"tickets_open\\\":2"), "{mcp_stats}");

    // Nothing was changed by the refused writes.
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE ticket_id = ?").bind(s).fetch_one(&w.pool).await.unwrap();
    assert_eq!(count, 1);

    // --- Members, admins and other apps see it ---
    for token in [MEMBER, ADMIN] {
        let (_, list) = w.get(token, "/tickets").await;
        assert!(list.contains("Secret merger"), "{token}");
        assert_eq!(w.get(token, &format!("/tickets/{s}")).await.0, 200);
        assert_eq!(w.get(token, &format!("/api/v1/tickets/{s}")).await.0, 200);
        assert_eq!(w.get(token, &format!("/web/messages/{m}/raw")).await.0, 200);
        let read = mcp_text(&w.mcp(token, "read_ticket", json!({"ticket_id": s})).await);
        assert!(read.contains("Confidential"), "{read}");
    }
    assert_eq!(w.get(STACK, &format!("/api/v1/tickets/{s}")).await.0, 200, "stack secret");
    assert_eq!(w.get(OTHER, &format!("/tickets/{}", w.public_ticket)).await.0, 200, "everyone mailbox");

    // --- Switching to everyone takes effect on the next request ---
    let mut input = mailboxes::input_from(&tiny_crm::db::get_mailbox(&w.pool, w.restricted).await.unwrap());
    input.visibility = "everyone".into();
    mailboxes::update(&w.pool, w.settings.secret_key.as_ref(), w.restricted, &input).await.unwrap();
    assert_eq!(w.get(OTHER, &format!("/tickets/{s}")).await.0, 200);
    let _ = std::fs::remove_dir_all(&w.dir);
}

/// Tags on a hidden ticket: neither the ticket nor the tag's name shows,
/// and they can't be changed; MCP follows the same rules.
#[tokio::test]
async fn tags_of_hidden_tickets_stay_hidden() {
    let w = world("tags").await;
    let put = reqwest::Method::PUT;
    let secret = format!("/api/v1/tickets/{}/tags", w.secret_ticket);
    let public = format!("/api/v1/tickets/{}/tags", w.public_ticket);
    assert_eq!(w.send(MEMBER, put.clone(), &secret, json!({"tags": ["Takeover", "Shared"]})).await, 200);
    assert_eq!(w.send(OTHER, put.clone(), &secret, json!({"tags": []})).await, 404);
    assert_eq!(w.send(OTHER, put.clone(), &public, json!({"tags": ["Shared"]})).await, 200);

    let uses = |body: &str| -> Vec<(String, i64)> {
        let v: Value = serde_json::from_str(body).unwrap();
        v.as_array().unwrap().iter().map(|t| (t["name"].as_str().unwrap().into(), t["uses"].as_i64().unwrap())).collect()
    };
    let (_, body) = w.get(MEMBER, "/api/v1/tags?scope=ticket").await;
    assert_eq!(uses(&body), vec![("Shared".to_string(), 2), ("Takeover".to_string(), 1)]);
    let takeover = serde_json::from_str::<Value>(&body).unwrap()[1]["id"].as_i64().unwrap();
    let (_, body) = w.get(OTHER, "/api/v1/tags?scope=ticket").await;
    assert_eq!(uses(&body), vec![("Shared".to_string(), 1)]);
    let (_, body) = w.get(OTHER, "/api/v1/tickets?tag=shared").await;
    assert!(body.contains("Public question") && !body.contains("Secret merger"));
    for path in [
        "/tickets".to_string(),
        "/tickets/new".to_string(),
        format!("/tickets/{}/edit", w.public_ticket),
        "/settings".to_string(),
        "/api/v1/search?q=Takeover".to_string(),
    ] {
        let (status, body) = w.get(OTHER, &path).await;
        assert_eq!(status, 200, "{path}");
        assert!(!body.contains("\"Takeover\"") && !body.contains(">Takeover<") && !body.contains(", Takeover"), "{path}: {body}");
        assert!(!body.contains("Secret merger"), "{path}");
    }
    assert!(w.get(MEMBER, "/tickets").await.1.contains(">Takeover<"));
    assert!(w.get(MEMBER, "/api/v1/search?q=Takeover").await.1.contains("Secret merger"));
    // Managing tags needs the capability, whoever sees them.
    assert_eq!(w.send(MEMBER, put.clone(), &format!("/api/v1/tags/{takeover}"), json!({"name": "X"})).await, 403);
    assert_eq!(w.send(ADMIN, put, &format!("/api/v1/tags/{takeover}"), json!({"name": "Merger"})).await, 200);

    let hidden = w.mcp(OTHER, "set_ticket_tags", json!({"ticket_id": w.secret_ticket, "tags": ["X"]})).await;
    assert!(!mcp_text(&hidden).contains("Secret merger") && hidden.get("result").is_none(), "{hidden}");
    let listed = mcp_text(&w.mcp(OTHER, "list_tags", json!({"scope": "ticket"})).await);
    assert!(listed.contains("Shared") && !listed.contains("Merger"), "{listed}");
    let set = mcp_text(&w.mcp(OTHER, "set_ticket_tags", json!({"ticket_id": w.public_ticket, "tags": ["Answered"]})).await);
    assert!(set.contains("Public question") && set.contains("Answered"), "{set}");
    let filtered = mcp_text(&w.mcp(MEMBER, "list_tickets", json!({"tag": "merger"})).await);
    assert!(filtered.contains("Secret merger") && !filtered.contains("Public question"), "{filtered}");
    let deal = w.mcp(OTHER, "create_deal", json!({"title": "Renewal", "contact_id": null, "value_cents": 0, "stage": "lead"})).await;
    let id = deal["result"]["structuredContent"]["id"].as_i64().unwrap_or_else(|| panic!("{deal}"));
    w.mcp(OTHER, "set_deal_tags", json!({"deal_id": id, "tags": ["Framework"]})).await;
    assert!(mcp_text(&w.mcp(OTHER, "list_deals", json!({"tag": "framework"})).await).contains("Renewal"));
    assert!(!mcp_text(&w.mcp(OTHER, "list_deals", json!({"tag": "other"})).await).contains("Renewal"));
    let _ = std::fs::remove_dir_all(&w.dir);
}

#[tokio::test]
async fn member_lists_become_groups() {
    let w = world("directory").await;
    assert!(!w.settings.staff.is_staff("member@example.com"));
    assert!(w.settings.staff.refresh(&w.auth).await, "the stack secret reads the directory");
    assert!(w.settings.staff.is_staff("Member@Example.com"));
    assert!(!w.settings.staff.is_staff("ada@customer.test"));
    let secret = format!("/tickets/{}", w.secret_ticket);
    assert_eq!(w.get(MEMBER, &secret).await.0, 200, "on the older member list");
    assert_eq!(w.get(OTHER, &secret).await.0, 404);

    // The form names the older list; the list page offers conversion.
    let (status, form) = w.get(ADMIN, &format!("/mailboxes/{}/edit", w.restricted)).await;
    assert_eq!(status, 200);
    assert!(form.contains("older member list: Mia Member"), "{form}");
    assert!(form.contains("name=\"group_40\" value=\"1\">"), "groups to pick");
    let (_, list) = w.get(ADMIN, "/mailboxes").await;
    assert!(
        list.contains("One mailbox still uses the older per-person member list") && list.contains("/mailboxes/convert-members"),
        "{list}"
    );
    assert_eq!(w.get(MEMBER, &format!("/mailboxes/{}/edit", w.restricted)).await.0, 403, "admins only");
    assert_eq!(w.post_form(MEMBER, "/mailboxes/convert-members", "").await, 403);

    // Convert: a group "Board 2" ("board" is taken) with the same people.
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .post(format!("{}/mailboxes/convert-members", w.base))
        .bearer_auth(ADMIN)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 303);
    assert_eq!(res.headers()["location"], "/mailboxes?done=converted&converted=1");
    let created = w.groups.lock().unwrap().iter().find(|g| g.0 != 40).cloned().unwrap();
    assert_eq!((created.1.as_str(), created.2.clone()), ("Board 2", vec![2]));
    let m = tiny_crm::db::get_mailbox(&w.pool, w.restricted).await.unwrap();
    assert!(m.member_ids.is_empty());
    assert_eq!(m.group_ids, vec![created.0]);
    assert_eq!(w.get(MEMBER, &secret).await.0, 200, "now through the group");
    assert_eq!(w.get(OTHER, &secret).await.0, 404);
    let (_, list) = w.get(ADMIN, "/mailboxes").await;
    assert!(!list.contains("/mailboxes/convert-members"), "nothing left to convert");
    let (_, form) = w.get(ADMIN, &format!("/mailboxes/{}/edit", w.restricted)).await;
    assert!(form.contains(&format!("name=\"group_{}\" value=\"1\" checked", created.0)) && !form.contains("older member list"));

    // Saving the form replaces the groups: Board 2 off, "board" on.
    let body = "name=Board&address=board%40example.com&auth_kind=password&imap_host=localhost&imap_tls=none\
        &imap_user=board&smtp_host=localhost&smtp_tls=none&imap_folder=INBOX\
        &after_import=track&move_folder=Tickets%2FImported&visibility=members\
        &groups_present=1&group_40=1&enabled=1";
    let res = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .post(format!("{}/mailboxes/{}/edit", w.base, w.restricted))
        .bearer_auth(ADMIN)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .unwrap();
    let status = res.status().as_u16();
    let page = res.text().await.unwrap();
    let error = page.split("role=\"alert\">").nth(1).and_then(|e| e.split('<').next()).unwrap_or("");
    assert_eq!(status, 303, "{error}");
    assert_eq!(tiny_crm::db::get_mailbox(&w.pool, w.restricted).await.unwrap().group_ids, vec![40]);
    assert_eq!(w.get(MEMBER, &secret).await.0, 404, "no longer in a listed group");

    // A members mailbox with tickets can't be deleted (they'd become public).
    let status = w.send(ADMIN, reqwest::Method::DELETE, &format!("/api/v1/mailboxes/{}", w.restricted), json!(null)).await;
    assert_eq!(status, 400);
    assert!(tiny_crm::db::get_mailbox(&w.pool, w.restricted).await.is_ok());
    let _ = std::fs::remove_dir_all(&w.dir);
}

/// ADR 62: files uploaded to a ticket are for those who may read the
/// ticket. Both real apps: tiny-files asks the CRM as the signed-in user.
#[tokio::test]
async fn files_on_a_hidden_ticket_are_hidden_too() {
    let w = world("files").await;
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", w.dir.join("files.db").display()), tiny_files::migrator()).await.unwrap();
    let store = tiny_files::BlobStore::local(w.dir.join("blobs")).unwrap();
    let mut state = tiny_files::AppState::new(pool, store, tiny_files::Limits::with_max_bytes(1_000_000));
    state.records = tiny_files::access::Records::default().with_app("crm", &w.base);
    let (addr, _h) = tiny_files::spawn_ephemeral_with_auth(state, w.auth.clone()).await.unwrap();
    let files = |token: &str| tiny_files_client::TinyFilesClient::new(format!("http://{addr}")).with_token(token);
    let secret = tiny_files_client::api::Target::new("crm", "ticket", w.secret_ticket);
    let public = tiny_files_client::api::Target::new("crm", "ticket", w.public_ticket);

    let term_sheet = files(MEMBER).upload_attachment(&secret, "Term sheet.txt", b"confidential".to_vec()).await.unwrap();
    let screenshot = files(OTHER).upload_attachment(&public, "Screenshot.txt", b"error".to_vec()).await.unwrap();
    for token in [MEMBER, ADMIN] {
        assert_eq!(files(token).attachments(&secret).await.unwrap().len(), 1);
        assert_eq!(files(token).download(term_sheet.id).await.unwrap(), b"confidential");
        assert_eq!(files(token).download(screenshot.id).await.unwrap(), b"error");
    }
    assert_eq!(files(OTHER).download(screenshot.id).await.unwrap(), b"error");
    assert_eq!(files(OTHER).attachments(&secret).await.unwrap_err().status(), Some(404));
    assert_eq!(files(OTHER).download(term_sheet.id).await.unwrap_err().status(), Some(404));
    assert_eq!(files(OTHER).upload_attachment(&secret, "x.txt", b"x".to_vec()).await.unwrap_err().status(), Some(404));

    // The mailbox opens to everyone: so does the file, without delay.
    sqlx::query("UPDATE mailboxes SET visibility = 'everyone' WHERE id = ?").bind(w.restricted).execute(&w.pool).await.unwrap();
    assert_eq!(files(OTHER).download(term_sheet.id).await.unwrap(), b"confidential");
}
