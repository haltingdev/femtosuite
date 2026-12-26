//! `POST /api/v1/admin-notice` (ADR 77): another app's notice reaches
//! every admin in their own language, and only the stack may send one.

use serde_json::json;
use tiny_auth::mailer::Mailer;
use tiny_auth::AuthConfig;

const STACK: &str = "test-stack-secret-0123456789-0123456789";

async fn boot(tag: &str, mailer: Mailer) -> (String, sqlx::SqlitePool) {
    let path = std::env::temp_dir().join(format!("tiny-auth-notice-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    for (email, role, locale) in
        [("a@example.com", "admin", Some("de")), ("b@example.com", "admin", None), ("c@example.com", "member", None)]
    {
        sqlx::query("INSERT INTO users (email, name, role, locale) VALUES (?, '', ?, ?)")
            .bind(email)
            .bind(role)
            .bind(locale)
            .execute(&pool)
            .await
            .unwrap();
    }
    let config = AuthConfig {
        admin_email: None,
        public_url: "http://127.0.0.1:3003".into(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(STACK.into()),
        stack_secret_previous: None,
    };
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), mailer, config, tiny_ui::DevToolbar::disabled()).await.unwrap();
    (format!("http://{addr}"), pool)
}

fn notice() -> tiny_auth_api::AdminNotice {
    let text = |locale: &str, subject: &str| tiny_auth_api::NoticeText { locale: locale.into(), subject: subject.into(), body: "x".into() };
    tiny_auth_api::AdminNotice { texts: vec![text("en", "Hello"), text("de", "Hallo")] }
}

#[tokio::test]
async fn a_notice_reaches_the_admins() {
    let (base, _pool) = boot("sent", Mailer::dev()).await;
    let auth = tiny_auth_client::AuthClient::new(&base, &base).with_stack_secret(STACK);
    assert_eq!(auth.notify_admins(&notice()).await.unwrap(), Some(2), "both admins, not the member");
    assert_eq!(notice().text_for("de").unwrap().subject, "Hallo");
    assert_eq!(notice().text_for("fr").unwrap().subject, "Hello");
}

#[tokio::test]
async fn nobody_else_may_send_one() {
    let (base, _pool) = boot("refused", Mailer::dev()).await;
    let http = reqwest::Client::new();
    let url = format!("{base}/api/v1/admin-notice");
    assert_eq!(http.post(&url).json(&notice()).send().await.unwrap().status(), 401);
    assert_eq!(http.post(&url).bearer_auth("wrong").json(&notice()).send().await.unwrap().status(), 401);
    for bad in [json!({"texts": []}), json!({"texts": [{"locale": "en", "subject": "a\r\nBcc: x@example.com", "body": "x"}]})] {
        assert_eq!(http.post(&url).bearer_auth(STACK).json(&bad).send().await.unwrap().status(), 400);
    }
}

#[tokio::test]
async fn a_notice_that_reached_nobody_is_an_error() {
    let (base, _pool) = boot("failed", Mailer::disabled()).await;
    let auth = tiny_auth_client::AuthClient::new(&base, &base).with_stack_secret(STACK);
    assert!(auth.notify_admins(&notice()).await.is_err(), "the asking app has to try again");
}

#[tokio::test]
async fn a_notice_to_one_person_goes_to_members_only() {
    let (base, pool) = boot("user", Mailer::dev()).await;
    let auth = tiny_auth_client::AuthClient::new(&base, &base).with_stack_secret(STACK);
    let to = |user_id: i64| tiny_auth_api::UserNotice { user_id, notice: notice() };
    assert_eq!(auth.notify_user(&to(3)).await.unwrap(), Some(1));
    assert_eq!(auth.notify_user(&to(99)).await.unwrap_err().status(), Some(404));
    sqlx::query("UPDATE users SET role = 'guest' WHERE id = 3").execute(&pool).await.unwrap();
    assert_eq!(auth.notify_user(&to(3)).await.unwrap_err().status(), Some(404));
    assert!(auth.list_users().await.unwrap().unwrap().iter().any(|u| u.id == 3 && u.guest));

    let url = format!("{base}/api/v1/user-notice");
    assert_eq!(reqwest::Client::new().post(&url).json(&to(1)).send().await.unwrap().status(), 401);
}
