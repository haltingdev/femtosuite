//! The search bar across apps (plan search.md): one app's `/web/search`
//! asks every app in the registry, groups the hits, and names the apps
//! it could not reach. Own test binary: it sets the registry's
//! `TINY_*_URL` variables for the whole process.

use tiny_core::config::SuiteApp;
use tiny_crm_client::api::CreateContact;
use tiny_crm_client::TinyCrmClient;
use tiny_wiki::links::SuiteLinks;
use tiny_wiki_client::api::CreatePage;
use tiny_wiki_client::TinyWikiClient;

fn temp_db(tag: &str) -> String {
    let path = std::env::temp_dir().join(format!("tiny-search-test-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    format!("sqlite:{}", path.display())
}

#[tokio::test]
async fn search_bar_asks_every_app() {
    let crm_pool = tiny_core::db::init_pool(&temp_db("crm"), tiny_crm::migrator()).await.unwrap();
    let (crm_addr, _crm) = tiny_crm::spawn_ephemeral(
        crm_pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let crm_url = format!("http://{crm_addr}");
    let wiki_pool = tiny_core::db::init_pool(&temp_db("wiki"), tiny_wiki::migrator()).await.unwrap();
    let crm_app = SuiteApp { id: "crm", name: "CRM", url: crm_url.clone(), public_url: crm_url.clone(), icon: "i-users" };
    let (wiki_addr, _wiki) = tiny_wiki::spawn_ephemeral(wiki_pool, SuiteLinks::from_registry(vec![crm_app])).await.unwrap();
    let wiki_url = format!("http://{wiki_addr}");

    // The registry: CRM and wiki up, projects and orders down.
    std::env::set_var("TINY_CRM_URL", &crm_url);
    std::env::set_var("TINY_WIKI_URL", &wiki_url);
    std::env::set_var("TINY_PROJECTS_URL", "http://127.0.0.1:1");
    std::env::set_var("TINY_ORDERS_URL", "http://127.0.0.1:1");

    TinyCrmClient::new(&crm_url)
        .create_contact(&CreateContact {
            name: "Anna Lindqvist".into(),
            email: "anna@example.com".into(),
            phone: String::new(),
            notes: String::new(),
            company_id: None,
        })
        .await
        .unwrap();
    TinyWikiClient::new(&wiki_url)
        .create_page(&CreatePage {
            title: "Onboarding Lindqvist".into(),
            body: "Kick-off with [[crm:contact:1]].".into(),
            ..Default::default()
        })
        .await
        .unwrap();

    let http = reqwest::Client::new();
    // The dropdown, asked from the wiki.
    let html = http.get(format!("{wiki_url}/web/search?q=lindq")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(&format!(r#"href="{crm_url}/contacts/1""#)), "CRM hit: {html}");
    assert!(html.contains(&format!(r#"href="{wiki_url}/p/1""#)), "wiki hit: {html}");
    assert!(html.contains("<mark>Lindqvist</mark>"), "marked: {html}");
    assert!(html.contains("Projects, Orders"), "unreachable apps named: {html}");
    assert!(!html.contains("Auth"), "auth is not searched: {html}");
    assert!(html.contains("/search?q=lindq"), "link to all results");

    // Too short: nothing at all.
    let html = http.get(format!("{wiki_url}/web/search?q=l")).send().await.unwrap().text().await.unwrap();
    assert!(html.is_empty());

    // The full results page, served by the CRM this time.
    let html = http.get(format!("{crm_url}/search?q=lindqvist")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("2 results."), "{html}");
    assert!(html.contains("suite-search-input"), "the bar is in the navbar");

    // "In the wiki" on the CRM contact.
    let html = http.get(format!("{crm_url}/web/wiki-mentions?target=crm:contact:1")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("Onboarding Lindqvist"), "{html}");
    assert!(html.contains(&format!("{wiki_url}/p/1-onboarding-lindqvist")), "{html}");
    let html = http.get(format!("{crm_url}/web/wiki-mentions?target=crm:contact:2")).send().await.unwrap().text().await.unwrap();
    assert!(html.is_empty(), "nothing when no page links the record");

    // The rich editor's link picker: records from every app, as wiki link targets.
    let found: serde_json::Value = http.get(format!("{wiki_url}/web/link-search?q=lindqvist")).send().await.unwrap().json().await.unwrap();
    let targets: Vec<&str> = found.as_array().unwrap().iter().map(|f| f["target"].as_str().unwrap()).collect();
    assert!(targets.contains(&"crm:contact:1"), "{found}");
    assert!(targets.contains(&"wiki:page:1"), "{found}");
    assert_eq!(found[0]["title"], "Anna Lindqvist", "{found}");

    // Chip labels: same names and states as the rendered page.
    let labels: serde_json::Value = http
        .post(format!("{wiki_url}/web/link-labels"))
        .json(&serde_json::json!({ "links": ["crm:contact:1", "crm:contact:99", "Onboarding Lindqvist", "No such page", "crm:contact:1|Anna"] }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(labels["crm:contact:1"]["text"], "Anna Lindqvist");
    assert_eq!(labels["crm:contact:1"]["class"], "suite");
    assert_eq!(labels["crm:contact:99"]["class"], "unresolved");
    assert_eq!(labels["Onboarding Lindqvist"]["class"], "wiki");
    assert_eq!(labels["No such page"]["class"], "missing");
    assert_eq!(labels["crm:contact:1|Anna"]["text"], "Anna");

    // The edit page loads the editor with its labels; the bundle is served.
    let html = http.get(format!("{wiki_url}/p/1/edit")).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("data-rich-editor"), "the textarea stays the field");
    assert!(html.contains(r#"id="wiki-editor-config""#) && html.contains("block.bulletList"), "labels");
    let js = http.get(format!("{wiki_url}/static/editor.js")).send().await.unwrap();
    assert_eq!(js.status(), 200);
    assert!(js.headers()["cache-control"].to_str().unwrap().contains("immutable"));
}
