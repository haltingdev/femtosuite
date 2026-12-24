//! Runtime pseudo-locale guard (i18n plan step 8): with
//! `TINY_PSEUDO_LOCALE=1` every catalog message renders wrapped in
//! `[!! … !!]`. Any visible text NOT wrapped is untranslated — this
//! catches hardcoded strings in templates AND Rust-constructed UI
//! text that the static scans cannot see. Own test binary because
//! the env var is process-wide.

use tiny_core::i18n::html_text_nodes;

/// Words that are deliberately not catalog messages: brands, neutral
/// tokens, currency codes. Everything else visible must be wrapped.
const WHITELIST: &[&str] = &["tiny", "auth", "API", "EN", "DE"];

/// Strip all `[!! … !!]` segments, then collect the remaining visible
/// words (tags, entities, code blocks and Askama markers removed by
/// html_text_nodes). What remains is untranslated text.
fn unwrapped_words(html: &str) -> Vec<String> {
    let mut rest = html;
    let mut out = String::with_capacity(html.len());
    while let Some(start) = rest.find("[!! ") {
        out.push_str(&rest[..start]);
        match rest[start..].find(" !!]") {
            Some(end) => rest = &rest[start + end + 4..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    html_text_nodes(&out).into_iter().filter(|w| !WHITELIST.contains(&w.as_str())).collect()
}

// Only /login: the admin/settings pages need a session, and service-
// level error messages (redeem failures etc.) are deliberately still
// English (documented step-5 follow-up) — scanning those pages would
// enshrine that follow-up instead of guarding the catalog.
const PATHS: &[&str] = &["/login"];

async fn boot() -> String {
    let path = std::env::temp_dir().join(format!("tiny-auth-pseudo-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_auth::migrator()).await.unwrap();
    let config = tiny_auth::AuthConfig {
        admin_email: None,
        public_url: "http://127.0.0.1:3003".to_string(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: None,
        stack_secret_previous: None,
    };
    let (addr, _server) =
        tiny_auth::spawn_ephemeral(pool, tiny_auth::mailer::Mailer::dev(), config, tiny_ui::DevToolbar::disabled()).await.unwrap();
    format!("http://{addr}")
}

#[tokio::test]
async fn pseudo_locale_exposes_untranslated_text() {
    std::env::set_var("TINY_PSEUDO_LOCALE", "1");
    std::env::set_var("TINY_DEV", "1"); // the pseudo-locale only works in dev mode
    let base = boot().await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    for path in PATHS {
        let html = http.get(format!("{base}{path}")).send().await.unwrap().text().await.unwrap();
        assert!(html.contains("[!! "), "no pseudo markers on {path} — pseudo locale not active?");
        let words = unwrapped_words(&tiny_core::i18n::strip_dev_toolbar(&html));
        assert!(words.is_empty(), "untranslated text on {path}: {words:?}");
    }
    std::env::remove_var("TINY_PSEUDO_LOCALE");
    std::env::remove_var("TINY_DEV");
}
