//! Passwords for programs that can't sign in with a link (ADR 92).

use tiny_auth::mailer::Mailer;
use tiny_auth::AuthConfig;
use tiny_auth_api::{NewAppPassword, SCOPE_CALENDAR};
use tiny_auth_client::AuthClient;
use tiny_core::http::ApiError;

const STACK: &str = "test-stack-secret-0123456789-0123456789";
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";

struct World {
    base: String,
    pool: sqlx::SqlitePool,
}

impl World {
    async fn start(tag: &str) -> World {
        let path = std::env::temp_dir().join(format!("tiny-auth-app-passwords-{tag}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
        for (id, email, role, token) in [(1, "mara@example.com", "admin", MARA), (2, "ole@example.com", "member", OLE)] {
            sqlx::query("INSERT INTO users (id, email, name, role) VALUES (?, ?, 'X', ?)")
                .bind(id)
                .bind(email)
                .bind(role)
                .execute(&pool)
                .await
                .unwrap();
            sqlx::query("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, '2099-01-01T00:00:00Z')")
                .bind(tiny_auth::tokens::sha256_hex(token))
                .bind(id)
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
        let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config, tiny_ui::DevToolbar::disabled()).await.unwrap();
        World { base: format!("http://{addr}"), pool }
    }

    /// Another app; each time without what it remembered.
    fn app(&self) -> AuthClient {
        AuthClient::new(&self.base, &self.base).with_stack_secret(STACK)
    }

    async fn who(&self, email: &str, password: &str) -> Option<i64> {
        self.app().check_app_password(email, password, SCOPE_CALENDAR).await.unwrap().map(|u| u.id)
    }
}

fn phone() -> NewAppPassword {
    NewAppPassword { name: " Phone ".into(), scope: SCOPE_CALENDAR.into() }
}

#[tokio::test]
async fn it_opens_one_scope_for_one_person() {
    let w = World::start("scope").await;
    let made = w.app().create_app_password(OLE, &phone()).await.unwrap();
    assert_eq!((made.entry.name.as_str(), made.entry.used_at.as_deref()), ("Phone", None));

    assert_eq!(w.who("ole@example.com", &made.password).await, Some(2));
    assert_eq!(w.who(" Ole@Example.com ", &made.password.replace('-', " ").to_uppercase()).await, Some(2), "as people type it");
    assert_eq!(w.who("mara@example.com", &made.password).await, None, "someone else's");
    assert_eq!(w.who("ole@example.com", "abcd-efgh-ijkm-npqr-2345").await, None);
    assert_eq!(w.who("ole@example.com", OLE).await, None, "a session is no app password");
    assert_eq!(w.app().check_app_password("ole@example.com", &made.password, "mail").await.unwrap().map(|u| u.id), None, "another scope");
    // And it is no session.
    assert!(w.app().app_passwords(&made.password).await.is_err());

    let list = w.app().app_passwords(OLE).await.unwrap();
    assert!(list.len() == 1 && list[0].used_at.is_some());
    assert_eq!(w.app().app_passwords(MARA).await.unwrap(), []);
    let stored: String = sqlx::query_scalar("SELECT secret_hash FROM app_passwords").fetch_one(&w.pool).await.unwrap();
    assert!(!stored.contains(&made.password.replace('-', "")), "only a hash is stored");
}

#[tokio::test]
async fn it_ends_when_it_is_removed_signed_out_or_the_person_leaves() {
    let w = World::start("ends").await;
    let app = w.app();
    let made = app.create_app_password(OLE, &phone()).await.unwrap();
    assert!(app.check_app_password("ole@example.com", &made.password, SCOPE_CALENDAR).await.unwrap().is_some());
    assert!(app.remove_app_password(MARA, made.entry.id).await.is_err(), "not somebody else's");
    app.remove_app_password(OLE, made.entry.id).await.unwrap();
    assert!(
        app.check_app_password("ole@example.com", &made.password, SCOPE_CALENDAR).await.unwrap().is_none(),
        "at once, where it was removed"
    );

    let http = reqwest::Client::new();
    let made = app.create_app_password(OLE, &phone()).await.unwrap();
    let out = http.post(format!("{}/api/v1/admin/users/2/revoke-sessions", w.base)).bearer_auth(MARA).send().await.unwrap();
    assert!(out.status().is_success());
    assert_eq!(w.who("ole@example.com", &made.password).await, None, "signed out everywhere");

    let made = app.create_app_password(MARA, &phone()).await.unwrap();
    sqlx::query("DELETE FROM users WHERE id = 1").execute(&w.pool).await.unwrap();
    assert_eq!(w.who("mara@example.com", &made.password).await, None);
}

#[tokio::test]
async fn only_people_make_them_and_only_apps_ask() {
    let w = World::start("who").await;
    let is = |r: Result<_, ApiError>, status: u16| matches!(r, Err(ApiError::Status { status: s, .. }) if s == status);
    assert!(is(w.app().create_app_password(STACK, &phone()).await, 401), "an app can't make one for somebody");
    assert!(is(w.app().create_app_password(OLE, &NewAppPassword { name: "  ".into(), ..phone() }).await, 400));
    assert!(is(w.app().create_app_password(OLE, &NewAppPassword { scope: "everything".into(), ..phone() }).await, 400));

    let made = w.app().create_app_password(OLE, &phone()).await.unwrap();
    // Not knowing is an error, which is not the same as a wrong password.
    let stranger = AuthClient::new(&w.base, &w.base).with_stack_secret("wrong-secret-0123456789-0123456789-01");
    assert!(stranger.check_app_password("ole@example.com", &made.password, SCOPE_CALENDAR).await.is_err());
    let nobody = AuthClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").with_stack_secret(STACK);
    assert!(nobody.check_app_password("ole@example.com", &made.password, SCOPE_CALENDAR).await.is_err());
}

#[tokio::test]
async fn the_settings_list_the_devices_and_remove_them() {
    let w = World::start("page").await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let page = || async {
        let r = http.get(format!("{}/settings", w.base)).header("cookie", format!("tiny_session={OLE}")).send().await.unwrap();
        r.text().await.unwrap()
    };
    assert!(!page().await.contains("Connected devices"), "nothing to say yet");
    let made = w.app().create_app_password(OLE, &NewAppPassword { name: "<b>Phone".into(), ..phone() }).await.unwrap();
    let text = page().await;
    assert!(text.contains("Connected devices") && text.contains("Phone") && !text.contains("<b>Phone") && !text.contains(&made.password));
    let remove = http
        .post(format!("{}/settings/app-passwords/{}/delete", w.base, made.entry.id))
        .header("cookie", format!("tiny_session={OLE}"))
        .header("origin", &w.base);
    assert_eq!(remove.send().await.unwrap().status(), 303);
    assert!(!page().await.contains("Connected devices"));
}
