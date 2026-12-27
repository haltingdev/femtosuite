//! tiny-ui's shared routes in tiny-auth: the ones the sign-in page uses
//! are open to everyone, the ones that work on a user's behalf (search,
//! commands, the panels of a record) need a session like the pages do.

use tiny_auth::mailer::Mailer;
use tiny_auth::{db, AuthConfig};

fn config() -> AuthConfig {
    AuthConfig {
        admin_email: None,
        public_url: "http://auth.test".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: None,
        stack_secret_previous: None,
    }
}

/// Without their parameters, so that a signed-in request ends at the
/// handler's door (400 or an empty answer) and asks no other app.
const SIGNED_IN_ONLY: [&str; 6] =
    ["/web/search?q=", "/web/commands/pick", "/web/wiki-mentions", "/web/time-hours", "/web/attachments", "/web/linked-events"];

#[tokio::test]
async fn shared_routes_need_a_session_except_what_the_sign_in_page_uses() {
    let path = std::env::temp_dir().join(format!("tiny-auth-shared-routes-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let (addr, _h) = tiny_auth::spawn_ephemeral(pool.clone(), Mailer::dev(), config(), tiny_ui::DevToolbar::disabled()).await.unwrap();
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let url = |p: &str| format!("http://{addr}{p}");

    // Not signed in: the sign-in page and all it loads still work.
    for p in ["/login", "/static/suite.css", "/static/icons.svg", "/static/nav.js", "/static/htmx.js", "/static/licences.txt"] {
        assert_eq!(http.get(url(p)).send().await.unwrap().status(), 200, "{p}");
    }
    for p in ["/web/lang-picker", "/web/lang-picker/close", "/web/app-picker?current=auth", "/web/app-picker/close"] {
        assert_eq!(http.get(url(p)).header("hx-request", "true").send().await.unwrap().status(), 200, "{p}");
    }
    let switched =
        http.post(url("/web/lang/de")).header("origin", format!("http://{addr}")).header("referer", url("/login")).send().await.unwrap();
    assert_eq!(switched.status(), 303, "language switch");
    assert!(switched.headers().get("set-cookie").is_some(), "language switch sets its cookie");

    // Not signed in, or with a made-up cookie: the rest sends to sign-in.
    for p in SIGNED_IN_ONLY {
        let res = http.get(url(p)).send().await.unwrap();
        assert_eq!(res.status(), 303, "{p}");
        assert_eq!(res.headers()["location"], "/login", "{p}");
        // HTMX would swap a followed redirect into the page; it is told to leave instead.
        let res = http.get(url(p)).header("hx-request", "true").send().await.unwrap();
        assert_eq!(res.headers()["hx-redirect"], "/login", "{p}");
        assert!(res.text().await.unwrap().is_empty(), "{p}");
        let cookie = format!("{}=made-up", tiny_auth_api::SESSION_COOKIE);
        assert_eq!(http.get(url(p)).header("cookie", cookie).send().await.unwrap().status(), 303, "{p} with a made-up cookie");
    }

    // Signed in: they answer (the handlers decide what; none redirects).
    let user = db::create_user(&pool, "m@x.test", "M", "member").await.unwrap();
    let token = tiny_core::web::random_token();
    db::create_session(&pool, &tiny_auth::tokens::sha256_hex(&token), user.id, "+1 day").await.unwrap();
    let cookie = format!("{}={token}", tiny_auth_api::SESSION_COOKIE);
    for p in SIGNED_IN_ONLY {
        let res = http.get(url(p)).header("cookie", &cookie).header("hx-request", "true").send().await.unwrap();
        assert!(!res.status().is_redirection() && res.headers().get("hx-redirect").is_none(), "{p}: {}", res.status());
    }
}
