//! Project access (plan permissions.md step 4, ADR 37): a project
//! restricted to groups is hidden, with its tasks, on every read path —
//! lists, pages, counts, search, MCP, the CRM's linked tasks — and
//! writes to it are 404. Guests see and work on tasks in projects
//! shared with their groups, nothing else. tiny-auth is faked by a
//! local server.

use axum::http::HeaderMap;
use serde_json::{json, Value};

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of group 10 (Buchhaltung).
const ACCOUNTS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Member in no group.
const OTHER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
/// Guest in group 10.
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const STACK: &str = "stack-secret-for-projects-access-tests";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, groups) = match token {
            ADMIN => (1, "admin", vec![]),
            ACCOUNTS => (2, "member", vec![10]),
            OTHER => (3, "member", vec![]),
            GUEST => (4, "guest", vec![10]),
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
    async fn send(&self, token: &str, method: reqwest::Method, path: &str, body: Value) -> (u16, Value) {
        let r = self.http.request(method, format!("{}{path}", self.base)).bearer_auth(token).json(&body).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }
    async fn post(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        self.send(token, reqwest::Method::POST, path, body).await
    }
    async fn access(&self, token: &str, project: i64, groups: &[i64]) -> (u16, Value) {
        self.send(token, reqwest::Method::PUT, &format!("/api/v1/projects/{project}/access"), json!({"group_ids": groups})).await
    }
    async fn post_form(&self, token: &str, path: &str, body: &str) -> u16 {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let r = client
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        r.status().as_u16()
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

fn names(v: &Value, key: &str) -> Vec<String> {
    let mut t: Vec<String> = v.as_array().unwrap().iter().map(|p| p[key].as_str().unwrap().to_string()).collect();
    t.sort();
    t
}

#[tokio::test]
async fn restricted_projects_on_every_read_path() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-projects-access-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_projects::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let crm = tiny_projects::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_projects::spawn_ephemeral_with_auth(pool, crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let id = |v: &Value| v["id"].as_i64().unwrap();

    // Website (open), Jahresabschluss [10], Kampagne [20]; one task in
    // each and one without a project, all linked to CRM contact 7.
    let (_, website) = w.post(ADMIN, "/api/v1/projects", json!({"name": "Website"})).await;
    let (_, abschluss) = w.post(ADMIN, "/api/v1/projects", json!({"name": "Jahresabschluss"})).await;
    let (_, kampagne) = w.post(ADMIN, "/api/v1/projects", json!({"name": "Kampagne"})).await;
    let (website, abschluss, kampagne) = (id(&website), id(&abschluss), id(&kampagne));
    let task =
        |title: &str, project: Option<i64>| json!({"title": title, "project_id": project, "crm_contact_id": 7, "due_date": "2020-01-01"});
    let (s, t) = w.post(ADMIN, "/api/v1/tasks", task("Relaunch geheim", Some(website))).await;
    assert_eq!(s, 200, "{t}");
    let (_, bilanz) = w.post(ADMIN, "/api/v1/tasks", task("Bilanz geheim", Some(abschluss))).await;
    let bilanz = id(&bilanz);
    let (_, plakat) = w.post(ADMIN, "/api/v1/tasks", task("Plakat geheim", Some(kampagne))).await;
    let plakat = id(&plakat);
    w.post(ADMIN, "/api/v1/tasks", task("Lose geheim", None)).await;

    // Who may restrict what.
    let (s, body) = w.access(OTHER, abschluss, &[10]).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("access-keep-own-group")), "{body}");
    let (s, body) = w.access(ADMIN, abschluss, &[10, 99]).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("access-group-unknown")));
    let (s, body) = w.access(ACCOUNTS, abschluss, &[10]).await;
    assert_eq!((s, body["group_ids"].clone()), (200, json!([10])), "{body}");
    assert_eq!(w.post_form(ADMIN, &format!("/projects/{kampagne}/access"), "group_20=1").await, 303);
    assert_eq!(w.access(GUEST, abschluss, &[]).await.0, 403, "guests can't change access");

    // Lists and counts.
    let projects = |t| w.json(t, "/api/v1/projects");
    assert_eq!(names(&projects(ADMIN).await, "name"), ["Jahresabschluss", "Kampagne", "Website"]);
    assert_eq!(names(&projects(ACCOUNTS).await, "name"), ["Jahresabschluss", "Website"]);
    assert_eq!(names(&projects(OTHER).await, "name"), ["Website"]);
    assert_eq!(names(&projects(GUEST).await, "name"), ["Jahresabschluss"]);
    let tasks = |t| w.json(t, "/api/v1/tasks");
    assert_eq!(names(&tasks(ACCOUNTS).await, "title"), ["Bilanz geheim", "Lose geheim", "Relaunch geheim"]);
    assert_eq!(names(&tasks(OTHER).await, "title"), ["Lose geheim", "Relaunch geheim"]);
    assert_eq!(names(&tasks(GUEST).await, "title"), ["Bilanz geheim"]);
    assert_eq!(w.json(OTHER, "/api/v1/stats").await["tasks_todo"], 2);
    assert_eq!(w.json(GUEST, "/api/v1/stats").await["tasks_overdue"], 1);
    assert_eq!(w.json(ADMIN, "/api/v1/stats").await["tasks_todo"], 4);

    // Hidden = 404, on reads and writes.
    for (token, path) in [
        (OTHER, format!("/api/v1/projects/{abschluss}")),
        (OTHER, format!("/api/v1/projects/{abschluss}/tasks")),
        (OTHER, format!("/api/v1/tasks/{bilanz}")),
        (OTHER, format!("/projects/{abschluss}")),
        (OTHER, format!("/tasks/{bilanz}/edit")),
        (ACCOUNTS, format!("/api/v1/tasks/{plakat}")),
        (GUEST, format!("/api/v1/projects/{website}")),
        (GUEST, format!("/projects/{website}")),
    ] {
        assert_eq!(w.get(token, &path).await.0, 404, "{token:.4} {path}");
    }
    assert_eq!(w.post(OTHER, &format!("/api/v1/tasks/{bilanz}/status"), json!({"status": "done"})).await.0, 404);
    assert_eq!(w.post(OTHER, "/api/v1/tasks", json!({"title": "x", "project_id": abschluss})).await.0, 400);
    let (_, open) = w.post(OTHER, "/api/v1/tasks", json!({"title": "Mine", "project_id": website})).await;
    let moved = json!({"title": "Mine", "project_id": abschluss, "status": "todo", "priority": "normal", "notes": ""});
    assert_eq!(
        w.send(OTHER, reqwest::Method::PUT, &format!("/api/v1/tasks/{}", id(&open)), moved).await.0,
        400,
        "can't move a task into a hidden project"
    );
    assert_eq!(w.send(OTHER, reqwest::Method::DELETE, &format!("/api/v1/projects/{abschluss}"), json!({})).await.0, 404);

    // The suite's dates (ADR 94), by the same rule and without what is done.
    let due = |v: Value| names(&v["dates"], "title");
    let day = "/api/v1/dates?from=2020-01-01&to=2020-01-01";
    assert_eq!(due(w.json(GUEST, day).await), ["Bilanz geheim"]);
    assert_eq!(due(w.json(OTHER, day).await), ["Lose geheim", "Relaunch geheim"]);
    let all = w.json(ADMIN, day).await;
    let one = all["dates"].as_array().unwrap().iter().find(|d| d["title"] == "Bilanz geheim").unwrap().clone();
    assert_eq!(one, json!({"kind": "task", "date": "2020-01-01", "title": "Bilanz geheim", "path": format!("/tasks/{bilanz}/edit")}));
    assert_eq!(due(w.json(ADMIN, "/api/v1/dates?from=2020-01-02&to=2020-02-01").await), [""; 0]);
    assert_eq!(w.get(ADMIN, "/api/v1/dates?from=2020-01-01&to=2022-01-01").await.0, 400, "a window has an end");
    w.post(ADMIN, &format!("/api/v1/tasks/{plakat}/status"), json!({"status": "done"})).await;
    assert!(!due(w.json(ADMIN, day).await).contains(&"Plakat geheim".to_string()));
    w.post(ADMIN, &format!("/api/v1/tasks/{plakat}/status"), json!({"status": "todo"})).await;

    // Search, the web pages, MCP.
    let hits = |v: Value| v["hits"].as_array().unwrap().iter().map(|h| h["title"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(hits(w.json(GUEST, "/api/v1/search?q=geheim").await), ["Bilanz geheim"]);
    assert!(!hits(w.json(OTHER, "/api/v1/search?q=geheim").await).contains(&"Bilanz geheim".to_string()));
    assert_eq!(hits(w.json(ADMIN, "/api/v1/search?q=geheim").await).len(), 4);
    let (_, page) = w.get(OTHER, "/tasks").await;
    assert!(page.contains("Relaunch") && !page.contains("Bilanz") && !page.contains("Plakat"));
    let (_, page) = w.get(OTHER, "/projects").await;
    assert!(page.contains("Website") && !page.contains("Jahresabschluss"));
    let (_, page) = w.get(ACCOUNTS, "/projects").await;
    assert!(page.contains("Jahresabschluss") && page.contains("project-lock"), "lock icon on restricted projects");
    let (_, page) = w.get(ACCOUNTS, &format!("/projects/{abschluss}")).await;
    assert!(page.contains("Only for: Buchhaltung") && page.contains("name=\"group_10\" value=\"1\" checked"), "{page}");
    let listed = w.mcp(OTHER, "list_tasks", json!({})).await;
    assert!(listed.contains("Relaunch") && !listed.contains("Bilanz"), "{listed}");
    assert!(!w.mcp(OTHER, "read_project", json!({"project_id": abschluss})).await.contains("Bilanz"));
    assert!(w.mcp(GUEST, "read_project", json!({"project_id": abschluss})).await.contains("Bilanz"));

    // The CRM's linked tasks: as the user, through the client.
    let as_user = |t: &str| tiny_projects_client::TinyProjectsClient::new(&w.base).with_user_token(t);
    let params = tiny_projects_client::api::ListTasksParams { crm_contact_id: Some(7), ..Default::default() };
    let linked = |v: Vec<tiny_projects_client::api::TaskWithCrm>| {
        let mut t: Vec<String> = v.into_iter().map(|t| t.title).collect();
        t.sort();
        t
    };
    assert_eq!(linked(as_user(OTHER).list_tasks(&params).await.unwrap()), ["Lose geheim", "Relaunch geheim"]);
    assert_eq!(linked(as_user(STACK).list_tasks(&params).await.unwrap()).len(), 4, "other apps see all");

    // Guests: tasks in shared projects only; no projects, no deleting.
    assert_eq!(w.post(GUEST, "/api/v1/projects", json!({"name": "Gast"})).await.0, 403);
    assert_eq!(w.post(GUEST, "/api/v1/tasks", json!({"title": "Lose"})).await.0, 400);
    let (s, _) = w.post(GUEST, "/api/v1/tasks", json!({"title": "Belege nachreichen", "project_id": abschluss})).await;
    assert_eq!(s, 200);
    assert_eq!(w.post(GUEST, &format!("/api/v1/tasks/{bilanz}/status"), json!({"status": "doing"})).await.0, 200);
    assert_eq!(w.send(GUEST, reqwest::Method::DELETE, &format!("/api/v1/tasks/{bilanz}"), json!({})).await.0, 403);
    let (_, page) = w.get(GUEST, &format!("/projects/{abschluss}")).await;
    assert!(!page.contains("/access\"") && !page.contains("/delete\""), "no access or delete controls for guests");
    let (_, form) = w.get(GUEST, "/tasks/new").await;
    assert!(form.contains("Jahresabschluss") && !form.contains(">no project<"), "guests get no 'no project' option");
    let (_, form) = w.get(OTHER, "/tasks/new").await;
    assert!(form.contains(">no project<"));

    // Deleting a restricted project takes its tasks along.
    assert_eq!(w.send(ADMIN, reqwest::Method::DELETE, &format!("/api/v1/projects/{kampagne}"), json!({})).await.0, 204);
    assert_eq!(w.get(ADMIN, &format!("/api/v1/tasks/{plakat}")).await.0, 404);
    assert!(!names(&tasks(OTHER).await, "title").contains(&"Plakat geheim".to_string()));

    // Lifting the restriction opens the project to every member.
    assert_eq!(w.access(ADMIN, abschluss, &[]).await.0, 200);
    assert_eq!(w.get(OTHER, &format!("/api/v1/tasks/{bilanz}")).await.0, 200);
    assert_eq!(w.get(GUEST, &format!("/api/v1/tasks/{bilanz}")).await.0, 404, "nothing shared with the guest any more");
    let _ = std::fs::remove_file(&db);
}

/// The search bar's commands (ADR 48) follow the same rules: guests may
/// add tasks but not projects; labels come in the asked language with
/// keywords in every language.
#[tokio::test]
async fn commands_follow_the_callers_rights() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-projects-commands-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_projects::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let crm = tiny_projects::crm::CrmLink::new("http://127.0.0.1:1");
    let (addr, _h) = tiny_projects::spawn_ephemeral_with_auth(pool, crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let ids =
        |v: &Value| -> Vec<String> { v["commands"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect() };

    let member = w.json(OTHER, "/api/v1/commands?lang=de").await;
    assert_eq!(ids(&member), ["task.new", "project.new", "go.projects", "go.tasks"]);
    let task = &member["commands"][0];
    assert_eq!(task["label"], "Neue Aufgabe");
    assert!(task["keywords"].as_array().unwrap().iter().any(|k| k == "New task"));
    assert_eq!(task["arg"]["param"], "project_id");
    assert_eq!(task["arg"]["required"], true);

    let guest = w.json(GUEST, "/api/v1/commands?lang=en").await;
    assert_eq!(ids(&guest), ["task.new", "go.projects", "go.tasks"]);
    assert_eq!(guest["commands"][1]["label"], "Go to Projects");
}

/// A CRM that answers everyone who asks (as the real one answers the
/// stack secret): health, contacts, deals and companies.
async fn fake_crm() -> String {
    use axum::routing::get;
    let contact = json!([{"id": 7, "company_id": 1, "company_name": "Geheim GmbH", "name": "Greta Geheim", "email": "greta@example.com",
        "phone": "", "notes": "", "created_at": "2026-01-01T00:00:00Z"}]);
    let deal = json!([{"id": 3, "contact_id": 7, "title": "Geheimer Auftrag", "value_cents": 100, "currency": "EUR", "stage": "lead",
        "created_at": "2026-01-01T00:00:00Z"}]);
    let company = json!([{"id": 1, "name": "Geheim GmbH", "website": "", "notes": "", "created_at": "2026-01-01T00:00:00Z"}]);
    let app = axum::Router::new()
        .route("/api/v1/health", get(|| async { axum::Json(json!({"status": "ok", "app": "tiny-crm"})) }))
        .route("/api/v1/contacts", get(move || async move { axum::Json(contact) }))
        .route("/api/v1/deals", get(move || async move { axum::Json(deal) }))
        .route("/api/v1/companies", get(move || async move { axum::Json(company) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

/// The CRM is closed to guests (ADR 37), and tiny-projects reads it
/// with the stack secret. So a guest gets no pickers, no names behind
/// a task's CRM links, and can't set or change a link, on the web
/// pages, the REST API and MCP. Members are not affected.
#[tokio::test]
async fn guests_see_no_crm_data() {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-projects-guest-crm-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_projects::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let crm = tiny_projects::crm::CrmLink::new(fake_crm().await);
    let (addr, _h) = tiny_projects::spawn_ephemeral_with_auth(pool, crm, auth).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let id = |v: &Value| v["id"].as_i64().unwrap();

    // A project shared with the guest's group, with a customer and a
    // task linked to a contact and a deal.
    let (_, project) = w.post(ADMIN, "/api/v1/projects", json!({"name": "Jahresabschluss", "crm_company_id": 1})).await;
    let project = id(&project);
    assert_eq!(w.access(ADMIN, project, &[10]).await.0, 200);
    let (s, task) =
        w.post(ADMIN, "/api/v1/tasks", json!({"title": "Bilanz", "project_id": project, "crm_contact_id": 7, "crm_deal_id": 3})).await;
    assert_eq!(s, 200, "{task}");
    let task = id(&task);

    // Members get names and pickers.
    let seen = w.json(ACCOUNTS, &format!("/api/v1/tasks/{task}")).await;
    assert_eq!((seen["crm_contact_name"].as_str(), seen["crm_deal_title"].as_str()), (Some("Greta Geheim"), Some("Geheimer Auftrag")));
    let (_, form) = w.get(ACCOUNTS, &format!("/tasks/{task}/edit")).await;
    assert!(form.contains("Greta Geheim") && form.contains("Geheimer Auftrag"), "members pick from the CRM");

    // Guests get neither, anywhere.
    let secrets = ["Greta", "Geheimer Auftrag", "Geheim GmbH"];
    let leaks = |text: &str| secrets.iter().filter(|s| text.contains(**s)).map(|s| s.to_string()).collect::<Vec<_>>();
    for path in [
        format!("/api/v1/tasks/{task}"),
        "/api/v1/tasks".to_string(),
        format!("/api/v1/projects/{project}/tasks"),
        format!("/tasks/{task}/edit"),
        "/tasks/new".to_string(),
        "/tasks".to_string(),
        "/".to_string(),
        format!("/projects/{project}"),
    ] {
        let (s, body) = w.get(GUEST, &path).await;
        assert_eq!(s, 200, "{path}");
        assert_eq!(leaks(&body), Vec::<String>::new(), "guest sees CRM data on {path}");
    }
    assert_eq!(leaks(&w.mcp(GUEST, "list_tasks", json!({})).await), Vec::<String>::new());
    assert_eq!(leaks(&w.mcp(GUEST, "read_project", json!({"project_id": project})).await), Vec::<String>::new());

    // Guests can't set a link on a new task ...
    let linked = json!({"title": "Probe", "project_id": project, "crm_contact_id": 7});
    let (s, body) = w.post(GUEST, "/api/v1/tasks", linked.clone()).await;
    assert_eq!(s, 400, "{body}");
    assert!(w.mcp(GUEST, "create_task", linked).await.contains("CRM links"), "MCP refuses too");
    assert_eq!(
        w.post_form(GUEST, "/tasks/new", &format!("title=Probe&project_id={project}&status=todo&priority=normal&crm_deal_id=3")).await,
        400
    );
    assert_eq!(names(&w.json(ADMIN, "/api/v1/tasks").await, "title"), ["Bilanz"], "nothing was created");

    // ... nor change or clear one; the task keeps its links when a
    // guest saves it, with the ids sent back or left out.
    let task_path = format!("/api/v1/tasks/{task}");
    let put = |body: Value| w.send(GUEST, reqwest::Method::PUT, &task_path, body);
    let base = json!({"title": "Bilanz 2026", "project_id": project, "status": "doing", "priority": "normal", "notes": ""});
    let mut other = base.clone();
    other["crm_contact_id"] = json!(8);
    assert_eq!(put(other).await.0, 400);
    let (s, saved) = put(base).await;
    assert_eq!(s, 200, "{saved}");
    assert_eq!((saved["crm_contact_id"].as_i64(), saved["crm_deal_id"].as_i64()), (Some(7), Some(3)), "links kept");
    assert_eq!(saved["crm_contact_name"], Value::Null);
    let form = format!("title=Bilanz&project_id={project}&status=done&priority=normal&notes=&crm_contact_id=7&crm_deal_id=3");
    assert_eq!(w.post_form(GUEST, &format!("/tasks/{task}/edit"), &form).await, 303);
    let after = w.json(ADMIN, &format!("/api/v1/tasks/{task}")).await;
    assert_eq!(
        (after["status"].as_str(), after["crm_contact_id"].as_i64(), after["crm_deal_id"].as_i64()),
        (Some("done"), Some(7), Some(3))
    );

    // Members still change links.
    let mut cleared = json!({"title": "Bilanz", "project_id": project, "status": "done", "priority": "normal", "notes": ""});
    cleared["crm_deal_id"] = json!(3);
    let (s, saved) = w.send(ACCOUNTS, reqwest::Method::PUT, &format!("/api/v1/tasks/{task}"), cleared).await;
    assert_eq!((s, saved["crm_contact_id"].clone(), saved["crm_deal_id"].as_i64()), (200, Value::Null, Some(3)));
    let _ = std::fs::remove_file(&db);
}
