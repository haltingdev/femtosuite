//! The Brevo setup (plan integrations.md, step 3) against a stand-in for
//! Brevo's API: key, list and fields, preview, confirmation. The
//! stand-in only answers reads and counts anything else, so the test
//! also shows that the setup sends nothing.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use tiny_crm::integrations::brevo::{self, Brevo};
use tiny_crm::integrations::Integrations;
use tiny_crm::mail::MailSettings;

const KEY: &str = "xkeysib-first-account-1";
const KEY_ROTATED: &str = "xkeysib-first-account-2";
const KEY_OTHER: &str = "xkeysib-second-account";
const MEMBER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn refuse(status: u16, message: &str) -> (StatusCode, Json<Value>) {
    (StatusCode::from_u16(status).unwrap(), Json(json!({"code": "unauthorized", "message": message})))
}

type Answer = Result<Json<Value>, (StatusCode, Json<Value>)>;

fn check(headers: &HeaderMap) -> Result<&str, (StatusCode, Json<Value>)> {
    match headers.get("api-key").and_then(|v| v.to_str().ok()).unwrap_or("") {
        k @ (KEY | KEY_ROTATED | KEY_OTHER) => Ok(k),
        "blocked" => Err(refuse(401, "We have detected you are using an unrecognised IP address 203.0.113.7.")),
        "limited" => Err(refuse(429, "Too many")),
        "broken" => Err(refuse(502, "")),
        _ => Err(refuse(401, "Key not found")),
    }
}

/// 60 lists, so there is a second page; the attributes of a German
/// account, with some that can't hold text.
async fn fake_brevo(writes: Arc<AtomicUsize>) -> String {
    async fn account(headers: HeaderMap) -> Answer {
        let org = if check(&headers)? == KEY_OTHER { "org-2" } else { "org-1" };
        Ok(Json(
            json!({"organization_id": org, "user_id": 1, "companyName": format!("Kollektiv {org}"), "email": "post@kollektiv.test", "plan": []}),
        ))
    }
    async fn lists(headers: HeaderMap, Query(q): Query<std::collections::HashMap<String, usize>>) -> Answer {
        check(&headers)?;
        let lists: Vec<Value> =
            (1..=60).skip(q["offset"]).take(q["limit"]).map(|i| json!({"id": i, "name": format!("Liste {i}")})).collect();
        Ok(Json(json!({"count": 60, "lists": lists})))
    }
    async fn attributes(headers: HeaderMap) -> Answer {
        check(&headers)?;
        let a = |name: &str, category: &str, kind: &str| json!({"name": name, "category": category, "type": kind});
        Ok(Json(json!({"attributes": [
            a("NACHNAME", "normal", "text"), a("VORNAME", "normal", "text"), a("FIRMA", "normal", "text"), a("TELEFON", "normal", "text"),
            a("SMS", "normal", "text"), a("GEBURTSTAG", "normal", "date"), {"name": "ART", "category": "category", "enumeration": []},
        ]})))
    }
    let count = |State(w): State<Arc<AtomicUsize>>| async move {
        w.fetch_add(1, Ordering::SeqCst);
        StatusCode::NOT_FOUND
    };
    let app = Router::new()
        .route("/v3/account", get(|h: HeaderMap| account(h)))
        .route(
            "/v3/contacts/lists",
            get(|h: HeaderMap, q: Query<std::collections::HashMap<String, String>>| async move {
                let n = |k: &str| q.0.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
                lists(h, Query([("limit".to_string(), n("limit")), ("offset".to_string(), n("offset"))].into())).await
            }),
        )
        .route("/v3/contacts/attributes", get(|h: HeaderMap| attributes(h)))
        .fallback(count)
        .method_not_allowed_fallback(count)
        .with_state(writes);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v3", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
        if !headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").ends_with(MEMBER) {
            return Err(StatusCode::UNAUTHORIZED);
        }
        Ok(Json(json!({"user": {"id": 1, "email": "m@example.com", "name": "Mia", "role": "member", "locale": "en",
            "created_at": "2026-01-01T00:00:00Z"}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route("/api/v1/session", get(session));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn switch(on: bool) {
    let ids = if on { vec!["brevo".to_string()] } else { vec![] };
    tiny_core::org::set(Some(tiny_core::org::OrgDefaults::parse("en", "UTC", "EUR").with_integrations(ids)));
}

struct Web {
    http: reqwest::Client,
    base: String,
}

impl Web {
    async fn get(&self, path: &str) -> String {
        let r = self.http.get(format!("{}{path}", self.base)).send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
        r.text().await.unwrap()
    }

    /// Where a post leads: the redirect, or the page shown again.
    async fn post(&self, path: &str, form: &[(&str, &str)]) -> Result<String, String> {
        let r = self.http.post(format!("{}{path}", self.base)).form(form).send().await.unwrap();
        match r.headers().get("location") {
            Some(l) => Ok(l.to_str().unwrap().to_string()),
            None => Err(r.text().await.unwrap()),
        }
    }
}

// One test: the integration switch is process-wide.
#[tokio::test]
async fn key_list_fields_preview_and_confirmation() {
    let dir = std::env::temp_dir().join(format!("tiny-crm-brevo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let writes = Arc::new(AtomicUsize::new(0));
    let settings = MailSettings::for_tests(dir.join("mail"));
    let module = Brevo::for_tests(fake_brevo(writes.clone()).await, &settings);
    let modules = Integrations::new(vec![Arc::new(module.clone())]);
    let secret = settings.secret_key.clone();
    sqlx::query("INSERT INTO companies (id, name) VALUES (1, 'Druckerei')").execute(&pool).await.unwrap();
    for (name, email, consent) in [
        ("Ada van der Berg", "ada@x.test", "agreed"),
        ("Bob", "bob@x.test", "unknown"),
        ("Cem", "cem@x.test", "unsubscribed"),
        ("<b>Dana</b>", "", "unknown"),
    ] {
        sqlx::query(
            "INSERT INTO contacts (name, email, marketing_consent, company_id, notes, phone) VALUES (?, ?, ?, 1, 'secret note', '030 1')",
        )
        .bind(name)
        .bind(email)
        .bind(consent)
        .execute(&pool)
        .await
        .unwrap();
    }
    let auth = tiny_auth_client::AuthClient::disabled();
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_integrations(pool.clone(), settings.clone(), modules.clone(), auth).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let web = Web { http: http.clone(), base: format!("http://{addr}") };

    // Off: no page, no link.
    switch(false);
    let r = http.get(format!("{}/settings/brevo", web.base)).send().await.unwrap();
    assert_eq!(r.status(), 404);
    assert!(r.text().await.unwrap().contains("takes up to a minute"));
    assert_eq!(http.get(format!("{}/settings/brevo/key", web.base)).send().await.unwrap().status(), 404);
    assert_eq!(http.post(format!("{}/settings/brevo/key", web.base)).form(&[("api_key", KEY)]).send().await.unwrap().status(), 404);
    assert!(!web.get("/settings").await.contains("/settings/brevo"));
    switch(true);
    assert!(web.get("/settings").await.contains("/settings/brevo"));

    // Members without the capability can't open or change it.
    let auth = tiny_auth_client::AuthClient::new(fake_auth().await, "http://auth.test");
    let (addr, _h2) = tiny_crm::spawn_ephemeral_with_integrations(pool.clone(), settings.clone(), modules.clone(), auth).await.unwrap();
    for path in ["", "/key", "/list", "/preview"] {
        let r = http.get(format!("http://{addr}/settings/brevo{path}")).bearer_auth(MEMBER).send().await.unwrap();
        assert_eq!(r.status(), 403, "{path}");
    }
    for path in ["/key", "/list", "/confirm", "/disconnect"] {
        let r = http.post(format!("http://{addr}/settings/brevo{path}")).bearer_auth(MEMBER).form(&[("revision", "1")]).send().await;
        assert_eq!(r.unwrap().status(), 403, "{path}");
    }

    // Step 1: each refusal has its reason, and nothing is stored.
    assert!(web.get("/settings/brevo").await.contains("Step 1 of 3"));
    assert_eq!(web.post("/settings/brevo/list", &[("revision", "0")]).await.unwrap(), "/settings/brevo");
    for (key, says) in [
        (" ", "Enter the API key"),
        ("xsmtpsib-abc", "SMTP key"),
        ("wrong", "accept this key"),
        ("two words", "accept this key"),
        ("blocked", "blocks the address"),
        ("limited", "too many requests"),
        ("broken", "unexpected answer"),
    ] {
        let html = web.post("/settings/brevo/key", &[("api_key", key)]).await.unwrap_err();
        assert!(html.contains(says), "{key}: {html}");
        assert!(key == " " || !html.contains(&format!("value=\"{key}\"")), "the key isn't echoed");
    }
    assert!(brevo::connection(&pool).await.unwrap().is_none());
    assert!(brevo::startup_secret_guard(&pool, None).await.is_ok());

    assert_eq!(web.post("/settings/brevo/key", &[("api_key", &format!(" {KEY}\n"))]).await.unwrap(), "/settings/brevo/list");
    let stored: String = sqlx::query_scalar("SELECT api_key_enc FROM brevo_connection").fetch_one(&pool).await.unwrap();
    assert!(stored.starts_with("v1:") && !stored.contains(KEY));
    assert_eq!(brevo::api_key(&pool, secret.as_ref()).await.unwrap().unwrap(), KEY);
    assert!(brevo::startup_secret_guard(&pool, secret.as_ref()).await.is_ok());
    assert!(brevo::startup_secret_guard(&pool, None).await.is_err());
    let html = web.get("/settings/brevo").await;
    assert!(html.contains("Kollektiv org-1") && !html.contains(KEY));

    // Step 2: all lists, text attributes only, a suggestion.
    let html = web.get("/settings/brevo/list").await;
    assert!(html.contains(">Liste 1<") && html.contains(">Liste 60<"), "both pages");
    assert!(html.contains("<option value=\"VORNAME\" selected>") && html.contains("<option value=\"FIRMA\" selected>"));
    assert!(!html.contains("GEBURTSTAG") && !html.contains("\"SMS\"") && !html.contains("\"ART\""));
    let revision = || async { brevo::connection(&pool).await.unwrap().unwrap().revision.to_string() };
    let rev = revision().await;
    let choose = |rev: &str, list: &str, fields: &[(&str, &str)]| {
        let mut form = vec![("revision".to_string(), rev.to_string()), ("list".to_string(), list.to_string())];
        form.extend(fields.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let web = &web;
        async move { web.post("/settings/brevo/list", &form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>()).await }
    };
    assert!(choose(&rev, "999", &[]).await.unwrap_err().contains("Choose a list."));
    let twice = [("field_name", "FIRMA"), ("field_company", "FIRMA")];
    assert!(choose(&rev, "60", &twice).await.unwrap_err().contains("Two fields go to"));
    assert!(choose(&rev, "60", &[("field_name", "SMS")]).await.unwrap_err().contains("no longer exists"));
    assert!(choose("99", "60", &[]).await.unwrap_err().contains("in the meantime"));
    assert_eq!(web.post("/settings/brevo/confirm", &[("revision", &rev)]).await.unwrap(), "/settings/brevo/preview?done=changed");
    // A field that doesn't exist here is ignored: notes can't be sent.
    let fields = [("field_first_name", "VORNAME"), ("field_last_name", "NACHNAME"), ("field_notes", "FIRMA"), ("field_phone", "")];
    assert_eq!(choose(&rev, "60", &fields).await.unwrap(), "/settings/brevo/preview");

    // Step 3: who goes, who doesn't and why.
    let html = web.get("/settings/brevo/preview").await;
    assert!(html.contains("Liste 60") && html.contains("ada@x.test") && html.contains("<td>van der Berg</td>"), "{html}");
    for reason in ["No marketing consent recorded", "Unsubscribed", "No email address"] {
        assert!(html.contains(reason), "{reason}");
    }
    assert!(!html.contains("bob@x.test") && !html.contains("secret note") && !html.contains("030 1") && !html.contains("Druckerei"));
    assert!(!html.contains("<b>Dana"), "names are escaped");

    // Confirming counts only for the setup that was shown.
    let state = || async { brevo::connection(&pool).await.unwrap().unwrap().confirmed_at.is_some() };
    assert_eq!(web.post("/settings/brevo/confirm", &[("revision", &rev)]).await.unwrap(), "/settings/brevo/preview?done=changed");
    assert!(!state().await);
    let rev = revision().await;
    for _ in 0..2 {
        assert_eq!(web.post("/settings/brevo/confirm", &[("revision", &rev)]).await.unwrap(), "/settings/brevo?done=confirmed");
    }
    assert!(state().await);
    assert!(web.get("/settings/brevo").await.contains("Confirmed on"));

    // Saving the same choice keeps the confirmation, another list takes
    // it back.
    choose(&rev, "60", &fields).await.unwrap();
    assert!(state().await);
    choose(&rev, "59", &fields).await.unwrap();
    assert!(!state().await);
    let rev = revision().await;
    web.post("/settings/brevo/confirm", &[("revision", &rev)]).await.unwrap();

    // A new key for the same account keeps everything; another account
    // starts over.
    assert_eq!(web.post("/settings/brevo/key", &[("api_key", KEY_ROTATED)]).await.unwrap(), "/settings/brevo?done=key");
    assert!(state().await);
    assert_eq!(brevo::api_key(&pool, secret.as_ref()).await.unwrap().unwrap(), KEY_ROTATED);
    assert_eq!(web.post("/settings/brevo/key", &[("api_key", KEY_OTHER)]).await.unwrap(), "/settings/brevo/list");
    let c = brevo::connection(&pool).await.unwrap().unwrap();
    assert!(c.list_id.is_none() && c.confirmed_at.is_none() && brevo::mapping(&pool).await.unwrap().is_empty());

    // Disconnected: the key is gone, and an old form can't confirm the
    // next setup.
    assert_eq!(web.post("/settings/brevo/disconnect", &[]).await.unwrap(), "/settings/brevo");
    assert!(brevo::connection(&pool).await.unwrap().is_none());
    let stored: String = sqlx::query_scalar("SELECT api_key_enc FROM brevo_connection").fetch_one(&pool).await.unwrap();
    assert_eq!(stored, "");
    web.post("/settings/brevo/key", &[("api_key", KEY)]).await.unwrap();
    assert!(revision().await.parse::<i64>().unwrap() > c.revision);

    // Set up, but switched off: no run, whatever is due.
    let c = brevo::connection(&pool).await.unwrap().unwrap();
    let list = brevo::client::List { id: 60, name: "Liste 60".into() };
    assert!(brevo::choose(&pool, c.revision, &list, &Default::default()).await.unwrap());
    assert!(brevo::confirm(&pool, c.revision + 1, "test").await.unwrap());
    let state = || async {
        let r = http.get(format!("{}/api/v1/integrations/brevo", web.base)).send().await.unwrap();
        r.json::<Value>().await.unwrap()["state"].as_str().unwrap().to_string()
    };
    assert_eq!(state().await, "on");
    switch(false);
    assert_eq!(state().await, "off");
    assert!(brevo::sync::run_due(&pool, &module).await.unwrap().is_none());

    assert_eq!(writes.load(Ordering::SeqCst), 0, "the setup only reads from Brevo");
    let _ = std::fs::remove_dir_all(&dir);
}
