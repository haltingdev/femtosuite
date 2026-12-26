//! The call button on contacts (plan integrations.md, step 1): shown
//! only while the integration is on, opens the person's own link, and
//! mails it to the contact from a mailbox the person may see.
//! tiny-auth is faked by a local server (session check).

use std::sync::Arc;

use axum::http::HeaderMap;
use serde_json::{json, Value};
use tiny_crm::mail::{mailboxes, MailSettings};
use tiny_crm_api::MailboxInput;

const WITH_LINK: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const NO_LINK: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const BAD_LINK: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

async fn fake_auth() -> String {
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, axum::http::StatusCode> {
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ").to_string();
        let (id, link) = match token.as_str() {
            WITH_LINK => (1, json!("https://zoom.us/j/1?pwd=x")),
            NO_LINK => (2, Value::Null),
            BAD_LINK => (3, json!("javascript:alert(1)")),
            _ => return Err(axum::http::StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": "Mia Member", "role": "member",
            "locale": "en", "meeting_url": link, "created_at": "2026-01-01T00:00:00Z"}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = axum::Router::new().route("/api/v1/session", axum::routing::get(session));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

fn mailbox(name: &str, visibility: &str) -> MailboxInput {
    MailboxInput {
        name: name.into(),
        address: format!("{}@example.com", name.to_lowercase()),
        enabled: true,
        auth_kind: "password".into(),
        imap_host: "localhost".into(),
        imap_port: Some(143),
        imap_tls: "none".into(),
        imap_user: "support".into(),
        imap_password: Some("pw".into()),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        smtp_host: "localhost".into(),
        smtp_port: Some(25),
        smtp_tls: "none".into(),
        visibility: visibility.into(),
        member_ids: Some(vec![]),
        ..Default::default()
    }
}

fn switch(on: bool) {
    let ids = if on { vec!["meeting_links".to_string()] } else { vec![] };
    tiny_core::org::set(Some(tiny_core::org::OrgDefaults::parse("en", "UTC", "EUR").with_integrations(ids)));
}

#[tokio::test]
async fn call_opens_the_own_link_and_mails_it_to_the_contact() {
    let dir = std::env::temp_dir().join(format!("tiny-crm-meeting-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
    let fake = tiny_mail_core::FakeBackend::new();
    fake.add_account("support", "pw");
    let settings = MailSettings::for_tests(dir.join("mail")).with_backend(Arc::new(fake.clone()));
    let key = settings.secret_key.clone();
    let hidden = mailboxes::create(&pool, key.as_ref(), &mailbox("Board", "members")).await.unwrap().id;
    let open = mailboxes::create(&pool, key.as_ref(), &mailbox("Support", "everyone")).await.unwrap().id;
    let ada = sqlx::query("INSERT INTO contacts (name, email) VALUES ('Ada', 'ada@customer.test')")
        .execute(&pool)
        .await
        .unwrap()
        .last_insert_rowid();
    let bob = sqlx::query("INSERT INTO contacts (name, email) VALUES ('Bob', '')").execute(&pool).await.unwrap().last_insert_rowid();
    let auth_url = fake_auth().await;
    let auth = tiny_auth_client::AuthClient::new(&auth_url, "https://auth.example.com");
    let (addr, _h) = tiny_crm::spawn_ephemeral_with_auth(pool.clone(), settings, auth).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let get = |token: &str, path: String| {
        let r = http.get(format!("http://{addr}{path}")).bearer_auth(token);
        async move {
            let r = r.send().await.unwrap();
            (r.status().as_u16(), r.text().await.unwrap())
        }
    };
    let send = |token: &str, contact: i64, mailbox: i64, subject: &str| {
        let form = [
            ("mailbox_id", mailbox.to_string()),
            ("subject", subject.into()),
            ("body", "Hi\r\nhttps://zoom.us/j/1".into()),
            ("to", "evil@x.test".into()),
        ];
        let r = http.post(format!("http://{addr}/contacts/{contact}/meeting-link")).bearer_auth(token).form(&form);
        async move { r.send().await.unwrap() }
    };

    // Off: no button, no page, nothing sent.
    switch(false);
    let (_, html) = get(WITH_LINK, format!("/contacts/{ada}")).await;
    assert!(!html.contains("zoom.us") && !html.contains("meeting-link"), "{html}");
    assert_eq!(get(WITH_LINK, format!("/contacts/{ada}/meeting-link")).await.0, 404);
    assert_eq!(send(WITH_LINK, ada, open, "Call").await.status(), 404);

    // On: the own link in a new tab; without one, the way to the setting.
    switch(true);
    let (_, html) = get(WITH_LINK, format!("/contacts/{ada}")).await;
    assert!(html.contains("href=\"https://zoom.us/j/1?pwd=x\" target=\"_blank\" rel=\"noopener noreferrer\""), "{html}");
    assert!(html.contains(&format!("/contacts/{ada}/meeting-link")), "{html}");
    let (_, html) = get(WITH_LINK, format!("/contacts/{bob}")).await;
    assert!(html.contains("zoom.us") && !html.contains("/meeting-link\""), "no address, no mail: {html}");
    for token in [NO_LINK, BAD_LINK] {
        let (_, html) = get(token, format!("/contacts/{ada}")).await;
        assert!(html.contains("href=\"https://auth.example.com/settings#preferences\"") && !html.contains("javascript:"), "{html}");
        // The mail page has nothing to send: it leads to the setting too.
        let r = http.get(format!("http://{addr}/contacts/{ada}/meeting-link")).bearer_auth(token).send().await.unwrap();
        assert_eq!(r.status(), 303);
        assert_eq!(r.headers()["location"], "https://auth.example.com/settings#preferences");
        assert_eq!(send(token, ada, open, "Call").await.status(), 404);
    }

    // The mail to check: filled in, only from mailboxes they may see.
    let (status, html) = get(WITH_LINK, format!("/contacts/{ada}/meeting-link")).await;
    assert_eq!(status, 200);
    assert!(html.contains("Hello Ada,") && html.contains("https://zoom.us/j/1?pwd=x") && html.contains("Mia Member"), "{html}");
    assert!(html.contains("support@example.com") && !html.contains("board@example.com"), "{html}");

    // A hidden mailbox and an empty subject are refused, the text stays.
    let html = send(WITH_LINK, ada, hidden, "Call").await.text().await.unwrap();
    assert!(html.contains("send from this mailbox right now") && html.contains("https://zoom.us/j/1"), "{html}");
    assert_eq!(send(WITH_LINK, ada, open, " ").await.status(), 200);
    assert!(fake.sent().is_empty());

    // Sent to the contact, whatever the form says.
    let res = send(WITH_LINK, ada, open, "Our call").await;
    assert_eq!(res.status(), 303);
    assert_eq!(res.headers()["location"], format!("/contacts/{ada}?done=meeting-link-sent").as_str());
    let sent = fake.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].1.to.clone(), sent[0].1.subject.as_str()), (vec!["ada@customer.test".to_string()], "Our call"));
    assert_eq!(sent[0].1.body, "Hi\nhttps://zoom.us/j/1");
    assert!(sent[0].1.from.contains("support@example.com"));
    let (_, html) = get(WITH_LINK, format!("/contacts/{ada}?done=meeting-link-sent")).await;
    assert!(html.contains("The meeting link has been sent."), "{html}");

    // A failed send says so and keeps the text.
    fake.fail_next_sends(vec![tiny_mail_core::MailError::Rejected("no such user".into())]);
    let html = send(WITH_LINK, ada, open, "Again").await.text().await.unwrap();
    assert!(html.contains("The mail was not sent") && html.contains("value=\"Again\""), "{html}");

    let _ = std::fs::remove_dir_all(&dir);
}
