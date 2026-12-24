//! Runtime pseudo-locale guard (i18n plan step 8): with
//! `TINY_PSEUDO_LOCALE=1` every catalog message renders wrapped in
//! `[!! … !!]`. Any visible text NOT wrapped is untranslated — this
//! catches hardcoded strings in templates AND Rust-constructed UI
//! text that the static scans cannot see. Own test binary because
//! the env var is process-wide.

use tiny_core::i18n::html_text_nodes;

/// Words that are deliberately not catalog messages: brands, neutral
/// tokens, currency codes. Everything else visible must be wrapped.
const WHITELIST: &[&str] = &["tiny", "Tiny", "crm", "CRM", "API", "EN", "DE", "EUR", "USD", "GBP", "CHF", "CAD", "AUD"]; // ISO 4217 codes = neutral data (COMMON_CURRENCIES)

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

const PATHS: &[&str] = &["/", "/contacts", "/contacts/new", "/companies", "/deals", "/deals/new", "/tickets", "/tickets/new"];

async fn boot() -> String {
    let path = std::env::temp_dir().join(format!("tiny-crm-pseudo-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), tiny_crm::migrator()).await.unwrap();
    let (addr, _server) = tiny_crm::spawn_ephemeral(
        pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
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
