//! End-to-end: a real tiny-crm and a real tiny-wiki in-process (auth
//! off, as in dev). Pages link to CRM records, names resolve over HTTP,
//! backlinks answer for the CRM, concurrent edits conflict, share links
//! are public and show nothing from the CRM, and search finds pages.

use tiny_core::config::SuiteApp;
use tiny_core::search::SearchParams;
use tiny_crm_client::api::CreateContact;
use tiny_crm_client::TinyCrmClient;
use tiny_wiki::links::SuiteLinks;
use tiny_wiki_client::api::*;
use tiny_wiki_client::TinyWikiClient;

fn temp_db(tag: &str) -> String {
    let path = std::env::temp_dir().join(format!("tiny-wiki-test-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    format!("sqlite:{}", path.display())
}

fn app(id: &'static str, url: &str) -> SuiteApp {
    SuiteApp { id, name: id, url: url.to_string(), public_url: url.to_string(), icon: "i-grid" }
}

#[tokio::test]
async fn wiki_end_to_end() {
    // A CRM with one contact.
    let crm_pool = tiny_core::db::init_pool(&temp_db("crm"), tiny_crm::migrator()).await.unwrap();
    let (crm_addr, _crm) = tiny_crm::spawn_ephemeral(
        crm_pool,
        tiny_crm::projects::ProjectsLink::new("http://127.0.0.1:1"),
        tiny_crm::orders::OrdersLink::new("http://127.0.0.1:1"),
    )
    .await
    .unwrap();
    let crm_url = format!("http://{crm_addr}");
    let crm = TinyCrmClient::new(&crm_url);
    let jane = crm
        .create_contact(&CreateContact {
            name: "Jane Doe".into(),
            email: "jane@example.com".into(),
            phone: String::new(),
            notes: String::new(),
            company_id: None,
        })
        .await
        .unwrap();

    // The wiki, linking into that CRM.
    let pool = tiny_core::db::init_pool(&temp_db("wiki"), tiny_wiki::migrator()).await.unwrap();
    let links = SuiteLinks::from_registry(vec![app("crm", &crm_url), app("projects", "http://127.0.0.1:1")]);
    let (addr, _wiki) = tiny_wiki::spawn_ephemeral(pool, links).await.unwrap();
    let base = format!("http://{addr}");
    let wiki = TinyWikiClient::new(&base);
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();

    // Create a page that links to the contact, a missing page and a task
    // in an app that is down.
    let body = format!(
        "# Onboarding\n\nCall [[crm:contact:{}]] first. See [[Pricing]] and [[projects:task:9]].\n\n`[[crm:contact:999]]` is code.",
        jane.id
    );
    let page = wiki.create_page(&CreatePage { title: "Customer onboarding".into(), body, ..Default::default() }).await.unwrap();
    assert_eq!(page.slug, "customer-onboarding");

    // Reading resolves the contact's name; the missing page links to
    // "create"; the task of the down app keeps its id.
    let html = http.get(format!("{base}/p/{}-{}", page.id, page.slug)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains(&format!(r#"href="{crm_url}/contacts/{}""#, jane.id)), "contact link: {html}");
    assert!(html.contains(">Jane Doe</a>"), "contact name resolved");
    assert!(html.contains(r#"href="/new?title=Pricing""#), "missing page link");
    assert!(html.contains("projects:task:9"), "unresolved link keeps its id");
    assert!(html.contains(&format!("/web/attachments?target=wiki:page:{}", page.id)), "attachments panel (ADR 45)");
    assert!(html.contains("<code>[[crm:contact:999]]</code>"), "no links in code");

    // Old slugs and bare ids redirect to the canonical URL.
    let r = http.get(format!("{base}/p/{}", page.id)).send().await.unwrap();
    assert_eq!(r.status(), 307);
    assert_eq!(r.headers()["location"], format!("/p/{}-customer-onboarding", page.id));

    // Backlinks for the CRM record.
    let back = wiki.backlinks(&format!("crm:contact:{}", jane.id)).await.unwrap();
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].page_id, page.id);
    assert!(wiki.backlinks("crm:contact:999").await.unwrap().is_empty(), "links in code don't count");

    // A second page under the first, linking back by title.
    let child = wiki
        .create_page(&CreatePage {
            title: "Pricing".into(),
            body: "Back to [[customer onboarding]].".into(),
            parent_id: Some(page.id),
            ..Default::default()
        })
        .await
        .unwrap();
    let back = wiki.backlinks(&format!("wiki:page:{}", page.id)).await.unwrap();
    assert_eq!(back.iter().map(|b| b.page_id).collect::<Vec<_>>(), vec![child.id], "title links count");
    // The parent can't move under its own child.
    let err = wiki
        .update_page(
            page.id,
            &UpdatePage {
                title: page.title.clone(),
                body: page.body.clone(),
                parent_id: Some(child.id),
                base_revision_id: page.revision_id,
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("400"), "{err}");

    // Concurrent edits: the second save from the same base is refused.
    let edit = |text: &str| UpdatePage {
        title: page.title.clone(),
        body: format!("{}\n\n{text}", page.body),
        base_revision_id: page.revision_id,
        ..Default::default()
    };
    let saved = wiki.update_page(page.id, &edit("first")).await.unwrap();
    assert_ne!(saved.revision_id, page.revision_id);
    let err = wiki.update_page(page.id, &edit("second")).await.unwrap_err();
    assert!(err.to_string().contains("409"), "{err}");
    // Appending never conflicts.
    let appended = wiki.append_to_page(page.id, &AppendToPage { text: "Appended note.".into(), note: String::new() }).await.unwrap();
    assert!(appended.body.ends_with("Appended note."));
    assert_eq!(wiki.list_revisions(page.id).await.unwrap().len(), 3);

    // Share links: public, no sign-in, nothing resolved from the CRM.
    let link: ShareLink = http
        .post(format!("{base}/api/v1/pages/{}/share-links", page.id))
        .json(&CreateShareLink::default())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let token = link.token.expect("the token, this once");
    let public = http.get(format!("{base}/s/{token}")).send().await.unwrap();
    assert_eq!(public.status(), 200);
    assert_eq!(public.headers()["x-robots-tag"], "noindex");
    let public = public.text().await.unwrap();
    assert!(public.contains("Customer onboarding"));
    assert!(!public.contains("Jane Doe"), "no CRM names on public pages");
    assert!(!public.contains(&crm_url), "no links into the suite");
    assert!(public.contains("internal link"));
    assert_eq!(http.get(format!("{base}/s/nope")).send().await.unwrap().status(), 404);
    // Revoked links stop working.
    http.delete(format!("{base}/api/v1/pages/{}/share-links/{}", page.id, link.id)).send().await.unwrap();
    assert_eq!(http.get(format!("{base}/s/{token}")).send().await.unwrap().status(), 404);

    // Search: title and body, diacritics folded, deleted pages gone.
    let hits = wiki.search(&SearchParams { q: "onboard".into(), ..Default::default() }).await.unwrap();
    assert_eq!(hits.app, "wiki");
    assert_eq!(hits.hits[0].id, page.id);
    assert_eq!(hits.hits[0].path, format!("/p/{}", page.id));
    let hits = wiki.search(&SearchParams { q: "appended".into(), ..Default::default() }).await.unwrap();
    assert_eq!(hits.hits.len(), 1);
    assert!(hits.hits[0].snippet.iter().any(|p| p.hit));
    http.delete(format!("{base}/api/v1/pages/{}", child.id)).send().await.unwrap();
    let hits = wiki.search(&SearchParams { q: "pricing".into(), ..Default::default() }).await.unwrap();
    assert!(hits.hits.iter().all(|h| h.id != child.id), "trashed pages are not found");

    // The web UI pages render.
    for path in ["/", "/pages", "/new", "/new?template=starter:meeting-notes", "/trash"] {
        let r = http.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
    }
    for suffix in ["/edit", "/history", "/share"] {
        let r = http.get(format!("{base}/p/{}{suffix}", page.id)).send().await.unwrap();
        assert_eq!(r.status(), 200, "{suffix}");
    }
}

/// Share tokens are credentials: shown once, stored hashed (ADR 68).
#[tokio::test]
async fn share_tokens_are_shown_once_and_stored_hashed() {
    let pool = tiny_core::db::init_pool(&temp_db("share-tokens"), tiny_wiki::migrator()).await.unwrap();
    let (addr, _wiki) = tiny_wiki::spawn_ephemeral(pool.clone(), SuiteLinks::from_registry(vec![])).await.unwrap();
    let base = format!("http://{addr}");
    let http = reqwest::Client::new();
    let page = sqlx::query_scalar::<_, i64>("INSERT INTO pages (title, slug) VALUES ('Shared', 'shared') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let status = |token: String| {
        let req = http.get(format!("{base}/s/{token}"));
        async move { req.send().await.unwrap().status().as_u16() }
    };

    // Created on the page: the answer shows the address, the list doesn't.
    let share = format!("{base}/p/{page}/share");
    let html = http
        .post(&share)
        .header("content-type", "application/x-www-form-urlencoded")
        .body("expires_on=")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let token: String = html.split("/s/").nth(1).expect("the address").chars().take_while(char::is_ascii_hexdigit).collect();
    assert_eq!(status(token.clone()).await, 200);
    let list = http.get(&share).send().await.unwrap().text().await.unwrap();
    assert!(list.contains("/revoke\"") && !list.contains(&token) && !list.contains("/s/"), "{list}");
    let api = http.get(format!("{base}/api/v1/pages/{page}/share-links")).send().await.unwrap().text().await.unwrap();
    assert!(!api.contains("token") && !api.contains(&token), "{api}");

    // What the database holds opens nothing.
    let stored: String = sqlx::query_scalar("SELECT token FROM share_links").fetch_one(&pool).await.unwrap();
    assert!(stored.starts_with("sha256:") && !stored.contains(&token));
    assert_eq!(status(stored).await, 404);

    // A link of an earlier release works before and after it is hashed.
    let old = tiny_core::web::random_token();
    sqlx::query("INSERT INTO share_links (page_id, token, created_by) VALUES (?, ?, 'x')")
        .bind(page)
        .bind(&old)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(status(old.clone()).await, 200);
    assert_eq!(tiny_wiki::db::hash_plain_share_tokens(&pool).await.unwrap(), 1);
    assert_eq!(tiny_wiki::db::hash_plain_share_tokens(&pool).await.unwrap(), 0);
    let plain: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM share_links WHERE token = ?").bind(&old).fetch_one(&pool).await.unwrap();
    assert_eq!(plain, 0);
    assert_eq!(status(old).await, 200);
}

#[tokio::test]
async fn links_find_titles_with_umlauts() {
    let pool = tiny_core::db::init_pool(&temp_db("umlaut"), tiny_wiki::migrator()).await.unwrap();
    let (addr, _wiki) = tiny_wiki::spawn_ephemeral(pool, SuiteLinks::from_registry(vec![])).await.unwrap();
    let base = format!("http://{addr}");
    let wiki = TinyWikiClient::new(&base);
    let page = |title: &str, body: &str| CreatePage { title: title.into(), body: body.into(), ..Default::default() };
    let to = wiki.create_page(&page("Übergabe", "")).await.unwrap();
    let from = wiki.create_page(&page("Start", "See [[Übergabe]] and [[übergabe]].")).await.unwrap();
    let http = reqwest::Client::new();
    let html = http.get(format!("{base}/p/{}-{}", from.id, from.slug)).send().await.unwrap().text().await.unwrap();
    assert!(!html.contains("/new?title="), "{html}");
    assert!(html.contains(&format!("href=\"/p/{}-{}\"", to.id, to.slug)), "{html}");
}
