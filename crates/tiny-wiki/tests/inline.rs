//! Editing in place (page view) and the sidebar: autosave folds one
//! person's quick saves into one revision, still detects conflicts, and
//! the page tree opens the path to the current page.

use tiny_wiki::links::SuiteLinks;
use tiny_wiki_client::api::*;
use tiny_wiki_client::TinyWikiClient;

fn temp_db(tag: &str) -> String {
    let path = std::env::temp_dir().join(format!("tiny-inline-test-{tag}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    format!("sqlite:{}", path.display())
}

#[tokio::test]
async fn autosave_and_sidebar() {
    let pool = tiny_core::db::init_pool(&temp_db("wiki"), tiny_wiki::migrator()).await.unwrap();
    let (addr, _wiki) = tiny_wiki::spawn_ephemeral(pool, SuiteLinks::from_registry(vec![])).await.unwrap();
    let url = format!("http://{addr}");
    let wiki = TinyWikiClient::new(&url);
    let http = reqwest::Client::new();

    let root = wiki.create_page(&CreatePage { title: "Handbook".into(), body: "Start".into(), ..Default::default() }).await.unwrap();
    let child = wiki
        .create_page(&CreatePage { title: "Holidays".into(), body: "".into(), parent_id: Some(root.id), ..Default::default() })
        .await
        .unwrap();
    let grandchild = wiki
        .create_page(&CreatePage { title: "Public holidays".into(), body: "".into(), parent_id: Some(child.id), ..Default::default() })
        .await
        .unwrap();
    let other = wiki.create_page(&CreatePage { title: "Zebra".into(), body: "".into(), ..Default::default() }).await.unwrap();
    let other_child = wiki
        .create_page(&CreatePage { title: "Stripes".into(), body: "".into(), parent_id: Some(other.id), ..Default::default() })
        .await
        .unwrap();

    let autosave = |id: i64, title: &str, body: &str, base: i64| {
        let http = http.clone();
        let url = format!("{url}/p/{id}/autosave");
        let payload = serde_json::json!({ "title": title, "body": body, "base_revision_id": base });
        async move {
            let r = http.post(url).json(&payload).send().await.unwrap();
            let status = r.status().as_u16();
            (status, r.json::<serde_json::Value>().await.unwrap())
        }
    };

    // The page view carries what the in-place editor needs.
    let html = http.get(format!("{url}/p/{}", root.id)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("data-inline-page"), "{html}");
    assert!(html.contains(&format!("data-revision=\"{}\"", root.revision_id)));
    assert!(html.contains("id=\"wiki-page-source\""));
    assert!(html.contains("id=\"wiki-editor-config\""));
    assert!(html.contains(&format!("/web/sidebar?current={}", root.id)));

    // Two quick saves: two changes, one new revision on top of the first.
    let (s, j) = autosave(root.id, "Handbook", "Start here", root.revision_id).await;
    assert_eq!(s, 200, "{j}");
    let first = j["revision_id"].as_i64().unwrap();
    assert!(first > root.revision_id);
    let (s, j) = autosave(root.id, "Team handbook", "Start here, then read on", first).await;
    assert_eq!(s, 200, "{j}");
    let second = j["revision_id"].as_i64().unwrap();
    assert_ne!(second, first, "a folded save still gets a new revision id");
    assert_eq!(j["path"], format!("/p/{}-team-handbook", root.id));
    let revisions = wiki.list_revisions(root.id).await.unwrap();
    assert_eq!(revisions.len(), 2, "created + one folded autosave: {revisions:?}");
    let page = wiki.get_page(root.id).await.unwrap();
    assert_eq!(page.title, "Team handbook");
    assert_eq!(page.body, "Start here, then read on");

    // Nothing changed: no revision, same id.
    let (s, j) = autosave(root.id, "Team handbook", "Start here, then read on", second).await;
    assert_eq!(s, 200);
    assert_eq!(j["revision_id"].as_i64(), Some(second));

    // A save with a note (the edit form) is kept: the next autosave adds one.
    let noted = wiki
        .update_page(
            root.id,
            &UpdatePage {
                title: "Team handbook".into(),
                body: "Reviewed".into(),
                parent_id: None,
                is_template: false,
                note: "review".into(),
                base_revision_id: second,
            },
        )
        .await
        .unwrap();
    let (s, j) = autosave(root.id, "Team handbook", "Reviewed and extended", noted.revision_id).await;
    assert_eq!(s, 200, "{j}");
    assert_eq!(wiki.list_revisions(root.id).await.unwrap().len(), 4);

    // A stale base is a conflict, and nothing is saved.
    let (s, j) = autosave(root.id, "Team handbook", "Lost?", second).await;
    assert_eq!(s, 409, "{j}");
    let current = wiki.get_page(root.id).await.unwrap();
    assert_eq!(j["revision_id"].as_i64(), Some(current.revision_id), "names the revision to build on");
    assert!(j["error"].as_str().unwrap().len() > 10);
    assert_eq!(wiki.get_page(root.id).await.unwrap().body, "Reviewed and extended");

    // An empty title is refused with a message.
    let base = wiki.get_page(root.id).await.unwrap().revision_id;
    let (s, j) = autosave(root.id, "  ", "x", base).await;
    assert_eq!(s, 422, "{j}");
    assert!(j["error"].is_string());

    // Autosave keeps the parent and template flag.
    let (s, _) = autosave(child.id, "Holidays", "Ask first", child.revision_id).await;
    assert_eq!(s, 200);
    assert_eq!(wiki.get_page(child.id).await.unwrap().parent_id, Some(root.id));

    // Sidebar: every page is sent; the path to the current page is open,
    // other branches are closed (their children hidden).
    let side = http.get(format!("{url}/web/sidebar?current={}", grandchild.id)).send().await.unwrap().text().await.unwrap();
    let row = |id: i64| {
        let start = side.find(&format!("data-id=\"{id}\"")).unwrap_or_else(|| panic!("row {id} missing: {side}"));
        let start = side[..start].rfind("<li").unwrap();
        let end = start + side[start..].find("</li>").unwrap();
        side[start..end].to_string()
    };
    assert!(row(root.id).contains("aria-expanded=\"true\""), "{}", row(root.id));
    assert!(row(child.id).contains("aria-expanded=\"true\""));
    assert!(row(grandchild.id).contains("is-current") && row(grandchild.id).contains("aria-current=\"page\""));
    assert!(!row(grandchild.id).contains(" hidden"));
    assert!(row(other.id).contains("aria-expanded=\"false\""));
    assert!(row(other_child.id).contains(" hidden"), "{}", row(other_child.id));
    assert!(row(other_child.id).contains("--depth: 1"));
    assert!(row(other.id).contains("draggable=\"true\""));

    // Sidebar actions: move a page (no revision), refuse its own subtree,
    // move it back to the top, and offer it as a template.
    let post = |path: String, payload: serde_json::Value| {
        let http = http.clone();
        let url = format!("{url}{path}");
        async move {
            let r = http.post(url).json(&payload).send().await.unwrap();
            (r.status().as_u16(), r.json::<serde_json::Value>().await.unwrap_or_default())
        }
    };
    let revisions_before = wiki.list_revisions(other.id).await.unwrap().len();
    let (s, j) = post(format!("/p/{}/move", other.id), serde_json::json!({ "parent_id": root.id })).await;
    assert_eq!(s, 200, "{j}");
    assert_eq!(wiki.get_page(other.id).await.unwrap().parent_id, Some(root.id));
    assert_eq!(wiki.list_revisions(other.id).await.unwrap().len(), revisions_before);
    let (s, j) = post(format!("/p/{}/move", root.id), serde_json::json!({ "parent_id": other_child.id })).await;
    assert_eq!(s, 422, "a page cannot go under its own subpage: {j}");
    assert!(j["error"].is_string());
    assert_eq!(wiki.get_page(root.id).await.unwrap().parent_id, None);
    let (s, _) = post(format!("/p/{}/move", other.id), serde_json::json!({ "parent_id": null })).await;
    assert_eq!(s, 200);
    assert_eq!(wiki.get_page(other.id).await.unwrap().parent_id, None);
    let (s, _) = post(format!("/p/{}/move", 9999), serde_json::json!({ "parent_id": null })).await;
    assert_eq!(s, 404);
    let (s, _) = post(format!("/p/{}/template", other.id), serde_json::json!({ "is_template": true })).await;
    assert_eq!(s, 200);
    assert!(wiki.get_page(other.id).await.unwrap().is_template);
    let side = http.get(format!("{url}/web/sidebar?current={}", other.id)).send().await.unwrap().text().await.unwrap();
    assert!(
        side.contains(&format!("data-id=\"{}\" data-depth=\"0\" data-path=\"/p/{}-zebra\" data-template=\"true\"", other.id, other.id)),
        "{side}"
    );
    let (s, _) = post(format!("/p/{}/template", other.id), serde_json::json!({ "is_template": false })).await;
    assert_eq!(s, 200);
    assert!(!wiki.get_page(other.id).await.unwrap().is_template);

    // Other screens: no current page, roots open to nothing.
    let side = http.get(format!("{url}/web/sidebar?current=")).send().await.unwrap();
    assert_eq!(side.status(), 200);
    let side = side.text().await.unwrap();
    assert!(!side.contains("is-current"));
}
