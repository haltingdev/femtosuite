//! The limits on guessing a sign-in code and on asking for links hold
//! when the requests arrive at the same moment (ADR 22, ADR 68): each
//! check and its write are one write transaction, so a burst is counted
//! one by one.

use tiny_auth::mailer::Mailer;
use tiny_auth::{service, AppState, AuthConfig};
use tiny_auth_api::{RedeemInput, ROLE_MEMBER};
use tiny_core::i18n::Locale;

const EMAIL: &str = "person@example.com";

/// A state on a fresh database file with one member account. A file,
/// not memory: the requests must run on several connections.
async fn state(tag: &str) -> AppState {
    let path = std::env::temp_dir().join(format!("tiny-auth-races-{tag}-{}.db", std::process::id()));
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.expect("init pool");
    tiny_auth::db::create_user(&pool, EMAIL, "P", ROLE_MEMBER).await.unwrap();
    AppState {
        pool,
        mailer: Mailer::dev(),
        config: AuthConfig {
            admin_email: None,
            public_url: "http://127.0.0.1:3003".to_string(),
            cookie_secure: false,
            cookie_domain: None,
            session_ttl_days: 30,
            token_ttl_minutes: 15,
            invite_ttl_hours: 72,
            stack_secret: None,
            stack_secret_previous: None,
        },
        dev_toolbar: tiny_ui::DevToolbar::disabled(),
    }
}

/// The 6-digit code of a dev-mode mail body.
fn mail_code(body: &str) -> String {
    body.lines()
        .filter(|l| !l.starts_with("http"))
        .find_map(|l| l.split(|c: char| !c.is_ascii_digit()).find(|tok| tok.len() == 6).map(str::to_string))
        .expect("mail contains a code")
}

fn by_code(code: &str) -> RedeemInput {
    RedeemInput { token: None, email: Some(EMAIL.to_string()), code: Some(code.to_string()) }
}

async fn count(state: &AppState, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&state.pool).await.unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_burst_of_wrong_codes_gets_no_more_guesses_than_the_limits_allow() {
    let state = state("codes").await;
    let mail = service::request_link(&state, EMAIL, None, "login", "", Locale::En).await.unwrap().expect("mail sent");
    let code = mail_code(&mail.body);
    let wrong = if code == "000000" { "000001" } else { "000000" };

    let guesses: Vec<_> = (0..50)
        .map(|_| {
            let (state, input) = (state.clone(), by_code(wrong));
            tokio::spawn(async move {
                let refusal = service::redeem(&state, &input).await.expect_err("a wrong code signs nobody in");
                refusal.code().map(str::to_string).unwrap_or_else(|| refusal.to_string())
            })
        })
        .collect();
    let mut answers = Vec::new();
    for guess in guesses {
        answers.push(guess.await.unwrap());
    }

    // Every guess saw the failures before it: the cap per email was
    // reached, not passed, and the rest were refused unchecked.
    assert_eq!(count(&state, "SELECT COUNT(*) FROM code_failures").await, service::MAX_CODE_FAILURES);
    assert_eq!(count(&state, "SELECT attempts FROM magic_tokens").await, service::MAX_CODE_FAILURES);
    let checked = answers.iter().filter(|a| *a == "link-invalid").count();
    let refused = answers.iter().filter(|a| *a == "code-attempts-exceeded").count();
    assert_eq!((checked as i64, refused as i64), (service::MAX_CODE_FAILURES, 50 - service::MAX_CODE_FAILURES), "{answers:?}");

    // The right code no longer signs in.
    assert!(service::redeem(&state, &by_code(&code)).await.is_err());
    assert_eq!(count(&state, "SELECT COUNT(*) FROM sessions").await, 0);
}

/// The same code sent many times at once signs in once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_code_sent_many_times_at_once_signs_in_once() {
    let state = state("once").await;
    let mail = service::request_link(&state, EMAIL, None, "login", "", Locale::En).await.unwrap().expect("mail sent");
    let code = mail_code(&mail.body);

    let tries: Vec<_> = (0..20)
        .map(|_| {
            let (state, input) = (state.clone(), by_code(&code));
            tokio::spawn(async move { service::redeem(&state, &input).await.is_ok() })
        })
        .collect();
    let mut signed_in = 0;
    for t in tries {
        signed_in += i64::from(t.await.unwrap());
    }
    assert_eq!(signed_in, 1);
    assert_eq!(count(&state, "SELECT COUNT(*) FROM sessions").await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn link_requests_at_once_leave_one_live_code() {
    let state = state("links").await;

    let requests: Vec<_> = (0..30)
        .map(|_| {
            let state = state.clone();
            tokio::spawn(async move { service::request_sign_in_link(&state, "192.0.2.1", EMAIL, None, Locale::En).await.unwrap() })
        })
        .collect();
    let mut sent = 0;
    for request in requests {
        sent += i64::from(request.await.unwrap().is_some());
    }

    // The limit per client and email held, and each new link retired
    // the one before it.
    assert_eq!(sent, service::MAX_LINK_REQUESTS);
    assert_eq!(count(&state, "SELECT COUNT(*) FROM magic_tokens").await, service::MAX_LINK_REQUESTS);
    assert_eq!(count(&state, "SELECT COUNT(*) FROM magic_tokens WHERE used_at IS NULL").await, 1);
}
