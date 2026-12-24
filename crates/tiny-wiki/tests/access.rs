//! Page access (plan permissions.md step 3, ADR 37): a page restricted
//! to groups is hidden, with everything below it, on every read path —
//! lists, the page, history, share links, search, backlinks, rendered
//! links, "missing pages", MCP — and writes to hidden pages are 404.
//! Guests see only what is shared with their groups. tiny-auth is
//! faked by a local server.

use axum::http::HeaderMap;
use serde_json::{json, Value};
use tiny_wiki::links::SuiteLinks;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of group 10 (Buchhaltung).
const ACCOUNTS: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
/// Member in no group.
const OTHER: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
/// Guest in group 10.
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
/// Member of groups 10 and 30 who may delete pages.
const DELETER: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const STACK: &str = "stack-secret-for-wiki-access-tests";

async fn fake_auth() -> String {
    use axum::routing::get;
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ");
        let (id, role, groups, capabilities) = match token {
            ADMIN => (1, "admin", vec![], vec![]),
            ACCOUNTS => (2, "member", vec![10], vec![]),
            OTHER => (3, "member", vec![], vec![]),
            GUEST => (4, "guest", vec![10], vec![]),
            DELETER => (5, "member", vec![10, 30], vec!["wiki.pages.delete"]),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"),
            "role": role, "created_at": "2026-01-01T00:00:00Z", "groups": groups, "capabilities": capabilities},
            "expires_at": "2099-01-01T00:00:00Z"})))
    }
    async fn groups(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some(&format!("Bearer {STACK}")) {
            return Err(axum::http::StatusCode::UNAUTHORIZED);
        }
        Ok(axum::Json(json!([{"id": 10, "name": "Buchhaltung"}, {"id": 20, "name": "Vertrieb"}, {"id": 30, "name": "Lager"}])))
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
    async fn create(&self, token: &str, title: &str, body: &str, parent: Option<i64>) -> i64 {
        let (s, page) =
            self.send(token, reqwest::Method::POST, "/api/v1/pages", json!({"title": title, "body": body, "parent_id": parent})).await;
        assert_eq!(s, 200, "{title}: {page}");
        page["id"].as_i64().unwrap()
    }
    async fn access(&self, token: &str, page: i64, groups: &[i64]) -> (u16, Value) {
        self.send(token, reqwest::Method::PUT, &format!("/api/v1/pages/{page}/access"), json!({"group_ids": groups})).await
    }
    async fn post_form(&self, token: &str, path: &str, body: &str) -> u16 {
        self.post_form_page(token, path, body).await.0
    }
    /// A form post with the page it answers and where it redirects to.
    async fn post_form_page(&self, token: &str, path: &str, body: &str) -> (u16, String, String) {
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let r = client
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(body.to_string())
            .send()
            .await
            .unwrap();
        let location = r.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
        (r.status().as_u16(), r.text().await.unwrap(), location)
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

/// A wiki on a fresh database (the file is the caller's to remove).
async fn world(name: &str) -> (World, std::path::PathBuf) {
    let auth_url = fake_auth().await;
    let db = std::env::temp_dir().join(format!("tiny-wiki-{name}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_wiki::migrator()).await.unwrap();
    let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK).with_guests();
    let (addr, _h) = tiny_wiki::spawn_ephemeral_with_auth(pool, SuiteLinks::from_registry(vec![]), auth).await.unwrap();
    (World { base: format!("http://{addr}"), http: reqwest::Client::new() }, db)
}

fn titles(v: &Value) -> Vec<String> {
    let mut t: Vec<String> = v.as_array().unwrap().iter().map(|p| p["title"].as_str().unwrap().to_string()).collect();
    t.sort();
    t
}

#[tokio::test]
async fn restricted_pages_on_every_read_path() {
    let (w, db) = world("access").await;

    // Handbuch (open) links Finanzen; Finanzen [10] links Handbuch and a
    // missing Steuerplan; Löhne [20] below Finanzen; Kunden (open) with
    // Kanzlei [10] below it.
    let handbuch = w.create(ADMIN, "Handbuch", "See [[Finanzen]].", None).await;
    let finanzen = w.create(ADMIN, "Finanzen", "Bilanz geheim. Back to [[Handbuch]], plan in [[Steuerplan]].", None).await;
    let loehne = w.create(ADMIN, "Löhne", "Gehalt geheim.", Some(finanzen)).await;
    let kunden = w.create(ADMIN, "Kunden", "Open.", None).await;
    let kanzlei = w.create(ADMIN, "Kanzlei", "Steuerkanzlei notes.", Some(kunden)).await;

    // Who may restrict what.
    let (s, body) = w.access(OTHER, finanzen, &[10]).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("access-keep-own-group")), "{body}");
    assert_eq!(w.access(GUEST, handbuch, &[10]).await.0, 404, "guests see nothing yet");
    let (s, body) = w.access(ADMIN, finanzen, &[10, 99]).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("access-group-unknown")));
    let (s, body) = w.access(ACCOUNTS, finanzen, &[10]).await;
    assert_eq!((s, body["group_ids"].clone()), (200, json!([10])), "{body}");
    assert_eq!(w.access(ADMIN, loehne, &[20]).await.0, 200);
    // The web form, as a member of the group.
    assert_eq!(w.post_form(ACCOUNTS, &format!("/p/{kanzlei}/access"), "group_10=1").await, 303);
    assert_eq!(w.access(GUEST, kanzlei, &[]).await.0, 403, "guests can't change access");

    // Lists.
    assert_eq!(titles(&w.json(ADMIN, "/api/v1/pages").await), ["Finanzen", "Handbuch", "Kanzlei", "Kunden", "Löhne"]);
    assert_eq!(titles(&w.json(ACCOUNTS, "/api/v1/pages").await), ["Finanzen", "Handbuch", "Kanzlei", "Kunden"]);
    assert_eq!(titles(&w.json(OTHER, "/api/v1/pages").await), ["Handbuch", "Kunden"]);
    let guest_pages = w.json(GUEST, "/api/v1/pages").await;
    assert_eq!(titles(&guest_pages), ["Finanzen", "Kanzlei"]);
    let kanzlei_row = guest_pages.as_array().unwrap().iter().find(|p| p["title"] == "Kanzlei").unwrap();
    assert_eq!(kanzlei_row["parent_id"], Value::Null, "a guest's shared page shows at the top");

    // Hidden = 404, on reads and writes.
    for (token, path) in [
        (OTHER, format!("/api/v1/pages/{finanzen}")),
        (OTHER, format!("/api/v1/pages/{finanzen}/revisions")),
        (OTHER, format!("/api/v1/pages/{finanzen}/share-links")),
        (OTHER, format!("/p/{finanzen}")),
        (OTHER, format!("/p/{finanzen}/edit")),
        (OTHER, format!("/p/{finanzen}/history")),
        (OTHER, format!("/p/{finanzen}/share")),
        (ACCOUNTS, format!("/api/v1/pages/{loehne}")),
        (ACCOUNTS, format!("/p/{loehne}")),
        (GUEST, format!("/api/v1/pages/{handbuch}")),
        (GUEST, format!("/p/{kunden}")),
    ] {
        assert_eq!(w.get(token, &path).await.0, 404, "{token:.4} {path}");
    }
    for (token, path) in [
        (ACCOUNTS, format!("/api/v1/pages/{finanzen}")),
        (GUEST, format!("/api/v1/pages/{kanzlei}")),
        (ADMIN, format!("/api/v1/pages/{loehne}")),
    ] {
        assert_eq!(w.get(token, &path).await.0, 200, "{token:.4} {path}");
    }
    let (s, _) = w
        .send(OTHER, reqwest::Method::PUT, &format!("/api/v1/pages/{finanzen}"), json!({"title": "x", "body": "x", "base_revision_id": 1}))
        .await;
    assert_eq!(s, 404);
    assert_eq!(w.send(OTHER, reqwest::Method::POST, &format!("/api/v1/pages/{finanzen}/append"), json!({"text": "x"})).await.0, 404);
    assert_eq!(w.send(OTHER, reqwest::Method::POST, "/api/v1/pages", json!({"title": "x", "parent_id": finanzen})).await.0, 404);
    let page = w.json(OTHER, &format!("/api/v1/pages/{handbuch}")).await;
    let (s, _) = w
        .send(
            OTHER,
            reqwest::Method::PUT,
            &format!("/api/v1/pages/{handbuch}"),
            json!({"title": "Handbuch", "body": page["body"], "parent_id": finanzen, "base_revision_id": page["revision_id"]}),
        )
        .await;
    assert_eq!(s, 404, "can't move a page under one you don't see");

    // Search, backlinks, rendered links, missing pages.
    let hits = |v: Value| v["hits"].as_array().unwrap().len();
    assert_eq!(hits(w.json(ADMIN, "/api/v1/search?q=geheim").await), 2);
    assert_eq!(hits(w.json(ACCOUNTS, "/api/v1/search?q=geheim").await), 1);
    assert_eq!(hits(w.json(OTHER, "/api/v1/search?q=geheim").await), 0);
    let back_path = format!("/api/v1/backlinks?target=wiki:page:{handbuch}");
    assert_eq!(titles(&w.json(ACCOUNTS, &back_path).await), ["Finanzen"]);
    assert!(titles(&w.json(OTHER, &back_path).await).is_empty());
    let (_, page) = w.get(OTHER, &format!("/p/{handbuch}")).await;
    assert!(page.contains("Finanzen") && !page.contains(&format!("/p/{finanzen}")) && !page.contains("/new?title=Finanzen"), "{page}");
    let (_, page) = w.get(ACCOUNTS, &format!("/p/{handbuch}")).await;
    assert!(page.contains(&format!("/p/{finanzen}-finanzen")), "{page}");
    let (_, home) = w.get(OTHER, "/").await;
    assert!(!home.contains("steuerplan") && !home.contains("Finanzen"), "missing pages and lists");
    let (_, home) = w.get(ACCOUNTS, "/").await;
    assert!(home.contains("steuerplan"));

    // MCP.
    let listed = w.mcp(OTHER, "list_pages", json!({})).await;
    assert!(listed.contains("Handbuch") && !listed.contains("Finanzen"), "{listed}");
    assert!(!w.mcp(OTHER, "read_page", json!({"page_id": finanzen})).await.contains("Bilanz"));
    assert!(!w.mcp(OTHER, "search_wiki", json!({"q": "geheim"})).await.contains("Finanzen"));
    assert!(w.mcp(ACCOUNTS, "read_page", json!({"page_id": finanzen})).await.contains("Bilanz"));

    // Guests: write below shared pages, never at the top; no share links.
    assert_eq!(w.send(GUEST, reqwest::Method::POST, "/api/v1/pages", json!({"title": "Gast oben"})).await.0, 404);
    w.create(GUEST, "Gast-Notiz", "From the tax office.", Some(kanzlei)).await;
    let client = reqwest::Client::new();
    let r = client
        .post(format!("{}/new", w.base))
        .bearer_auth(GUEST)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("title=Oben&body=x")
        .send()
        .await
        .unwrap();
    let html = r.text().await.unwrap();
    assert!(html.contains("Choose the page this one goes under."), "the web form says why");
    assert_eq!(w.send(GUEST, reqwest::Method::POST, &format!("/api/v1/pages/{kanzlei}/share-links"), json!({})).await.0, 403);
    assert_eq!(w.get(GUEST, &format!("/api/v1/pages/{kanzlei}/share-links")).await.0, 403, "nor see who else can read the page");
    // Saving without the (hidden) parent keeps the page where it is.
    let k = w.json(GUEST, &format!("/api/v1/pages/{kanzlei}")).await;
    let (s, _) = w
        .send(
            GUEST,
            reqwest::Method::PUT,
            &format!("/api/v1/pages/{kanzlei}"),
            json!({"title": "Kanzlei", "body": "Edited by the guest.", "parent_id": null, "base_revision_id": k["revision_id"]}),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(w.json(ADMIN, &format!("/api/v1/pages/{kanzlei}")).await["parent_id"], json!(kunden));

    // The page shows who sees it; guests get no access or share buttons.
    let (_, page) = w.get(ACCOUNTS, &format!("/p/{finanzen}")).await;
    assert!(page.contains("Only for: Buchhaltung") && page.contains("name=\"group_10\" value=\"1\" checked"), "{page}");
    let (_, page) = w.get(ADMIN, &format!("/p/{loehne}")).await;
    assert!(page.contains("Restricted by page &quot;Finanzen&quot;: Buchhaltung"), "{page}");
    let (_, page) = w.get(GUEST, &format!("/p/{finanzen}")).await;
    assert!(!page.contains("/access\"") && !page.contains("/share\""), "{page}");

    // Lifting the restriction opens the page again.
    assert_eq!(w.access(ADMIN, finanzen, &[]).await.0, 200);
    assert_eq!(w.get(OTHER, &format!("/p/{finanzen}")).await.0, 200);
    assert_eq!(w.get(GUEST, &format!("/api/v1/pages/{finanzen}")).await.0, 404, "nothing shared with the guest any more");
    let _ = std::fs::remove_file(&db);
}

/// Trashing a restricted page moves its subpages up, and they keep its
/// restriction: nobody sees more than before.
#[tokio::test]
async fn trashing_a_restricted_page_keeps_its_subpages_restricted() {
    let (w, db) = world("trash-access").await;
    let hits = |v: Value| v["hits"].as_array().unwrap().len();

    // Personal [10] with Gehälter (no restriction of its own) and
    // Beurteilungen [10, 20] below it.
    let personal = w.create(ADMIN, "Personal", "People.", None).await;
    let gehaelter = w.create(ADMIN, "Gehälter", "Lohnliste geheim.", Some(personal)).await;
    let beurteilungen = w.create(ADMIN, "Beurteilungen", "Notizen geheim.", Some(personal)).await;
    assert_eq!(w.access(ADMIN, personal, &[10]).await.0, 200);
    assert_eq!(w.access(ADMIN, beurteilungen, &[10, 20]).await.0, 200);
    assert_eq!(hits(w.json(OTHER, "/api/v1/search?q=geheim").await), 0);

    assert_eq!(w.send(ADMIN, reqwest::Method::DELETE, &format!("/api/v1/pages/{personal}"), Value::Null).await.0, 204);

    // Moved up, with the page's groups; a subpage with its own keeps
    // the groups both name.
    let page = w.json(ADMIN, &format!("/api/v1/pages/{gehaelter}")).await;
    assert_eq!((page["parent_id"].clone(), page["group_ids"].clone()), (Value::Null, json!([10])), "{page}");
    assert_eq!(w.json(ADMIN, &format!("/api/v1/pages/{beurteilungen}")).await["group_ids"], json!([10]));

    // A member outside the group: no read, no search, no edit.
    assert!(titles(&w.json(OTHER, "/api/v1/pages").await).is_empty());
    assert_eq!(hits(w.json(OTHER, "/api/v1/search?q=geheim").await), 0);
    for id in [gehaelter, beurteilungen] {
        for path in [format!("/api/v1/pages/{id}"), format!("/api/v1/pages/{id}/revisions"), format!("/p/{id}"), format!("/p/{id}/edit")] {
            assert_eq!(w.get(OTHER, &path).await.0, 404, "{path}");
        }
        let (s, _) = w
            .send(OTHER, reqwest::Method::PUT, &format!("/api/v1/pages/{id}"), json!({"title": "x", "body": "x", "base_revision_id": 1}))
            .await;
        assert_eq!(s, 404);
        assert_eq!(w.send(OTHER, reqwest::Method::POST, &format!("/api/v1/pages/{id}/append"), json!({"text": "x"})).await.0, 404);
        assert_eq!(w.post_form(OTHER, &format!("/p/{id}/edit"), "title=x&body=x&base_revision_id=1").await, 404);
    }
    assert!(!w.mcp(OTHER, "search_wiki", json!({"q": "geheim"})).await.contains("Gehälter"));

    // The group, and its guest, still read them.
    assert_eq!(titles(&w.json(ACCOUNTS, "/api/v1/pages").await), ["Beurteilungen", "Gehälter"]);
    assert_eq!(hits(w.json(ACCOUNTS, "/api/v1/search?q=geheim").await), 2);
    assert_eq!(w.get(GUEST, &format!("/api/v1/pages/{gehaelter}")).await.0, 200);

    // Restoring the page changes nothing for the subpages.
    assert_eq!(w.send(ADMIN, reqwest::Method::POST, &format!("/api/v1/trash/{personal}/restore"), Value::Null).await.0, 200);
    assert_eq!(w.get(OTHER, &format!("/api/v1/pages/{gehaelter}")).await.0, 404);

    // Vorstand [10] with Vertrieb [20] below it: no restriction on
    // Vertrieb alone keeps both, so the page stays where it is.
    let vorstand = w.create(ADMIN, "Vorstand", "Board.", None).await;
    let vertrieb = w.create(ADMIN, "Vertrieb", "Vault.", Some(vorstand)).await;
    assert_eq!(w.access(ADMIN, vorstand, &[10]).await.0, 200);
    assert_eq!(w.access(ADMIN, vertrieb, &[20]).await.0, 200);
    let (s, body) = w.send(ADMIN, reqwest::Method::DELETE, &format!("/api/v1/pages/{vorstand}"), Value::Null).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("trash-subpage-access")), "{body}");
    assert_eq!(w.post_form(ADMIN, &format!("/p/{vorstand}/delete"), "").await, 400);
    assert_eq!(w.get(ADMIN, &format!("/api/v1/pages/{vorstand}")).await.0, 200);
    let page = w.json(ADMIN, &format!("/api/v1/pages/{vertrieb}")).await;
    assert_eq!((page["parent_id"].clone(), page["group_ids"].clone()), (json!(vorstand), json!([20])), "{page}");
    assert_eq!(w.get(ACCOUNTS, &format!("/api/v1/pages/{vertrieb}")).await.0, 404);
    let _ = std::fs::remove_file(&db);
}

/// A page the trash refuses is shown again with a notice that names
/// and links the subpages in the way, but only those the person sees.
#[tokio::test]
async fn a_refused_trash_names_the_subpages_the_person_sees() {
    let (w, db) = world("trash-notice").await;

    // Vorstand [10] with Tresor [20], Bestand [30] and Protokolle (no
    // restriction of its own) below it. The deleter is in 10 and 30.
    let vorstand = w.create(ADMIN, "Vorstand", "Board.", None).await;
    let tresor = w.create(ADMIN, "Tresor", "Vault.", Some(vorstand)).await;
    let bestand = w.create(ADMIN, "Bestand", "Stock.", Some(vorstand)).await;
    let protokolle = w.create(ADMIN, "Protokolle", "Minutes.", Some(vorstand)).await;
    assert_eq!(w.access(ADMIN, vorstand, &[10]).await.0, 200);
    assert_eq!(w.access(ADMIN, tresor, &[20]).await.0, 200);
    assert_eq!(w.access(ADMIN, bestand, &[30]).await.0, 200);
    assert_eq!(w.get(DELETER, &format!("/p/{tresor}")).await.0, 404);
    let link = |id: i64, slug: &str, title: &str| format!("<a href=\"/p/{id}-{slug}\">{title}</a>");
    let unchanged = || async {
        assert_eq!(w.get(ADMIN, &format!("/api/v1/pages/{vorstand}")).await.0, 200);
        assert!(!w.get(ADMIN, "/trash").await.1.contains("Vorstand"));
        for (id, groups) in [(tresor, json!([20])), (bestand, json!([30])), (protokolle, json!([]))] {
            let page = w.json(ADMIN, &format!("/api/v1/pages/{id}")).await;
            assert_eq!((page["parent_id"].clone(), page["group_ids"].clone()), (json!(vorstand), groups), "{page}");
        }
    };

    // The admin sees both subpages in the way, each with a link.
    let (s, page, _) = w.post_form_page(ADMIN, &format!("/p/{vorstand}/delete"), "").await;
    assert_eq!(s, 400);
    assert!(page.contains("This page was not moved to the trash.") && page.contains("id=\"page-title\">Vorstand</h1>"), "{page}");
    let notice = &page[page.find("role=\"alert\"").unwrap()..page.find("<article").unwrap()];
    assert!(notice.contains(&link(tresor, "tresor", "Tresor")) && notice.contains(&link(bestand, "bestand", "Bestand")), "{notice}");
    assert!(!notice.contains("Protokolle") && !notice.contains("no access to"), "{notice}");
    unchanged().await;

    // The deleter sees Bestand only: Tresor is in the way, unnamed.
    let (s, page, _) = w.post_form_page(DELETER, &format!("/p/{vorstand}/delete"), "").await;
    assert_eq!(s, 400);
    let notice = &page[page.find("role=\"alert\"").unwrap()..page.find("<article").unwrap()];
    assert!(notice.contains(&link(bestand, "bestand", "Bestand")), "{notice}");
    assert!(notice.contains("A subpage you have no access to is in the way as well. An admin can help."), "{notice}");
    assert!(!page.contains("Tresor") && !page.contains(&format!("/p/{tresor}")), "{page}");
    let (s, body) = w.send(DELETER, reqwest::Method::DELETE, &format!("/api/v1/pages/{vorstand}"), Value::Null).await;
    assert_eq!((s, body["code"].as_str()), (400, Some("trash-subpage-access")), "{body}");
    let message = body["error"].as_str().unwrap();
    assert!(message.contains(&format!("\"Bestand\" (id {bestand})")) && !message.contains("Tresor"), "{message}");
    unchanged().await;

    // In German too.
    let r = w
        .http
        .post(format!("{}/p/{vorstand}/delete", w.base))
        .bearer_auth(DELETER)
        .header("accept-language", "de")
        .header("content-type", "application/x-www-form-urlencoded")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 400);
    let page = r.text().await.unwrap();
    assert!(page.contains("Diese Seite wurde nicht in den Papierkorb verschoben.") && !page.contains("Tresor"), "{page}");

    // With Bestand moved away, only the hidden subpage is left: nothing
    // is named.
    let page = w.json(ADMIN, &format!("/api/v1/pages/{bestand}")).await;
    let (s, _) = w
        .send(
            ADMIN,
            reqwest::Method::PUT,
            &format!("/api/v1/pages/{bestand}"),
            json!({"title": "Bestand", "body": "Stock.", "parent_id": null, "base_revision_id": page["revision_id"]}),
        )
        .await;
    assert_eq!(s, 200);
    let (s, page, _) = w.post_form_page(DELETER, &format!("/p/{vorstand}/delete"), "").await;
    assert_eq!(s, 400);
    let notice = &page[page.find("role=\"alert\"").unwrap()..page.find("<article").unwrap()];
    assert!(
        notice.contains("A subpage you have no access to has its own restriction") && notice.contains("An admin can help."),
        "{notice}"
    );
    assert!(!notice.contains("<a ") && !page.contains("Tresor") && !page.contains("Bestand"), "{page}");
    // Reloading the refused address shows the page again, without the notice.
    let (s, page) = w.get(DELETER, &format!("/p/{vorstand}/delete")).await;
    assert!(s == 200 && page.contains("<article") && !page.contains("not moved to the trash"), "{s}");

    // A plain view of the page carries no notice.
    assert!(!w.get(DELETER, &format!("/p/{vorstand}-vorstand")).await.1.contains("not moved to the trash"));

    // Once the subpage shares a group, the trash takes the page.
    assert_eq!(w.access(ADMIN, tresor, &[10, 20]).await.0, 200);
    let (s, _, location) = w.post_form_page(DELETER, &format!("/p/{vorstand}/delete"), "").await;
    assert_eq!((s, location.as_str()), (303, "/"));
    assert_eq!(w.get(ADMIN, &format!("/api/v1/pages/{vorstand}")).await.0, 404);
    assert!(w.get(ADMIN, "/trash").await.1.contains("Vorstand"));
    assert_eq!(w.json(ADMIN, &format!("/api/v1/pages/{tresor}")).await["group_ids"], json!([10]));
    let _ = std::fs::remove_file(&db);
}

/// A page in the trash is nobody's parent: creating, saving or moving
/// a page below it is a 404, not a page at the top level.
#[tokio::test]
async fn nothing_goes_below_a_page_in_the_trash() {
    let (w, db) = world("trash-parent").await;
    let kanzlei = w.create(ADMIN, "Kanzlei", "Shared with the tax office.", None).await;
    assert_eq!(w.access(ADMIN, kanzlei, &[10]).await.0, 200);
    let notiz = w.create(ADMIN, "Notiz", "Open.", None).await;
    assert_eq!(w.send(ADMIN, reqwest::Method::DELETE, &format!("/api/v1/pages/{kanzlei}"), Value::Null).await.0, 204);

    for token in [ADMIN, ACCOUNTS, GUEST] {
        let (s, _) = w.send(token, reqwest::Method::POST, "/api/v1/pages", json!({"title": "Darunter", "parent_id": kanzlei})).await;
        assert_eq!(s, 404, "{token:.4}");
        assert_eq!(w.post_form(token, "/new", &format!("title=Darunter&body=x&parent_id={kanzlei}")).await, 404, "{token:.4}");
    }
    let _ = w.mcp(ACCOUNTS, "create_page", json!({"title": "Darunter", "parent_id": kanzlei})).await;

    let page = w.json(ADMIN, &format!("/api/v1/pages/{notiz}")).await;
    let (s, _) = w
        .send(
            ADMIN,
            reqwest::Method::PUT,
            &format!("/api/v1/pages/{notiz}"),
            json!({"title": "Notiz", "body": "Open.", "parent_id": kanzlei, "base_revision_id": page["revision_id"]}),
        )
        .await;
    assert_eq!(s, 404);
    assert_eq!(w.send(ADMIN, reqwest::Method::POST, &format!("/p/{notiz}/move"), json!({"parent_id": kanzlei})).await.0, 404);

    assert_eq!(titles(&w.json(ADMIN, "/api/v1/pages").await), ["Notiz"]);
    let _ = std::fs::remove_file(&db);
}

/// Edits over MCP are credited to the person whose token made the
/// request, like REST and the web UI; the stack secret is "stack" and
/// a wiki without auth "dev".
#[tokio::test]
async fn mcp_edits_are_credited_to_the_caller() {
    let (w, db) = world("mcp-author").await;
    let created = w.mcp(ACCOUNTS, "create_page", json!({"title": "Protokoll", "body": "Start."})).await;
    assert!(created.contains("Protokoll"), "{created}");
    let pages = w.json(ADMIN, "/api/v1/pages").await;
    let id = pages[0]["id"].as_i64().unwrap();
    assert_eq!(pages[0]["updated_by"], "u2@example.com");

    let appended = w.mcp(OTHER, "append_to_page", json!({"page_id": id, "text": "More."})).await;
    assert!(appended.contains("More."), "{appended}");
    let _ = w.mcp(STACK, "append_to_page", json!({"page_id": id, "text": "From another app."})).await;
    let revisions = w.json(ADMIN, &format!("/api/v1/pages/{id}/revisions")).await;
    let mut authors: Vec<&str> = revisions.as_array().unwrap().iter().map(|r| r["author"].as_str().unwrap()).collect();
    authors.sort_unstable();
    assert_eq!(authors, ["stack", "u2@example.com", "u3@example.com"]);
    let (_, history) = w.get(ADMIN, &format!("/p/{id}/history")).await;
    assert!(history.contains("u3@example.com") && !history.contains(">mcp<"), "{history}");
    let _ = std::fs::remove_file(&db);

    // Auth switched off (dev mode): there is no person to name.
    let db = std::env::temp_dir().join(format!("tiny-wiki-mcp-author-dev-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_wiki::migrator()).await.unwrap();
    let (addr, _h) = tiny_wiki::spawn_ephemeral(pool, SuiteLinks::from_registry(vec![])).await.unwrap();
    let w = World { base: format!("http://{addr}"), http: reqwest::Client::new() };
    let _ = w.mcp("none", "create_page", json!({"title": "Lokal"})).await;
    assert_eq!(w.json("none", "/api/v1/pages").await[0]["updated_by"], "dev");
    let _ = std::fs::remove_file(&db);
}
