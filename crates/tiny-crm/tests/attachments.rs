//! The "Attachments" panel on CRM records (plan files.md step 2, ADR 45):
//! boot tiny-crm and tiny-files, attach files to a contact, a deal and
//! a ticket, and check the CRM pages load the panel from tiny-files over
//! real HTTP; with tiny-files down the panel is simply not there.

use tiny_crm::orders::OrdersLink;
use tiny_crm::projects::ProjectsLink;
use tiny_crm_client::api::{CreateContact, CreateDeal, CreateTicket};
use tiny_crm_client::TinyCrmClient;
use tiny_files_client::api::Target;
use tiny_files_client::TinyFilesClient;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-crm-attachments-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

#[tokio::test]
async fn crm_records_show_their_files() {
    // tiny-files with a local-folder store and a quota.
    let files_db = temp("files.db");
    let files_pool = tiny_core::db::init_pool(&format!("sqlite:{}", files_db.display()), tiny_files::migrator()).await.unwrap();
    let store = tiny_files::BlobStore::local(temp("blobs")).unwrap();
    let limits = tiny_files::Limits { max_file_bytes: 1_000_000, quota_bytes: Some(10_000_000), trash_days: 30, guest_uploads: false };
    let (files_addr, _f) = tiny_files::spawn_ephemeral(tiny_files::AppState::new(files_pool, store, limits)).await.unwrap();
    let files_url = format!("http://{files_addr}");

    let crm_db = temp("crm.db");
    let crm_pool = tiny_core::db::init_pool(&format!("sqlite:{}", crm_db.display()), tiny_crm::migrator()).await.unwrap();
    let (crm_addr, _c) =
        tiny_crm::spawn_ephemeral(crm_pool, ProjectsLink::new("http://127.0.0.1:1"), OrdersLink::new("http://127.0.0.1:1")).await.unwrap();
    let crm_url = format!("http://{crm_addr}");
    std::env::set_var("TINY_FILES_URL", &files_url);
    std::env::set_var("TINY_CRM_URL", &crm_url);

    let crm = TinyCrmClient::new(&crm_url);
    let contact = crm
        .create_contact(&CreateContact {
            name: "Anna Lindqvist".into(),
            email: "anna@example.com".into(),
            phone: String::new(),
            notes: String::new(),
            company_id: None,
        })
        .await
        .unwrap();
    let deal = crm
        .create_deal(&CreateDeal {
            title: "Rahmenvertrag".into(),
            contact_id: Some(contact.id),
            value_cents: 0,
            currency: String::new(),
            stage: "lead".into(),
        })
        .await
        .unwrap();
    let ticket = crm
        .create_ticket(&CreateTicket { subject: "Rückfrage".into(), contact_id: Some(contact.id), priority: None, category_id: None })
        .await
        .unwrap();

    let files = TinyFilesClient::new(&files_url);
    files.upload_attachment(&Target::new("crm", "contact", contact.id), "Vertrag Lindqvist.pdf", b"%PDF-1.7\nx".to_vec()).await.unwrap();
    files.upload_attachment(&Target::new("crm", "deal", deal.id), "Angebot.txt", b"offer".to_vec()).await.unwrap();

    // The record pages load the panel lazily.
    let http = reqwest::Client::new();
    let get = |path: String| {
        let http = http.clone();
        async move { http.get(path).send().await.unwrap().text().await.unwrap() }
    };
    for (page, target) in [
        (format!("{crm_url}/contacts/{}", contact.id), format!("crm:contact:{}", contact.id)),
        (format!("{crm_url}/deals/{}/edit", deal.id), format!("crm:deal:{}", deal.id)),
        (format!("{crm_url}/tickets/{}", ticket.id), format!("crm:ticket:{}", ticket.id)),
    ] {
        let html = get(page.clone()).await;
        assert!(html.contains(&format!("hx-get=\"/web/attachments?target={target}\"")), "{page}: {html}");
    }
    // A new deal has no record yet: no panel.
    assert!(!get(format!("{crm_url}/deals/new")).await.contains("/web/attachments"));

    // The panel: the record's files, linked to tiny-files, and an upload
    // that posts straight to tiny-files and comes back to this page.
    let page = format!("{crm_url}/contacts/{}", contact.id);
    let panel = |current: String| {
        let http = http.clone();
        let target = format!("crm:contact:{}", contact.id);
        let crm_url = crm_url.clone();
        async move {
            http.get(format!("{crm_url}/web/attachments?target={target}"))
                .header("hx-current-url", current)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap()
        }
    };
    let html = panel(page.clone()).await;
    assert!(html.contains("Vertrag Lindqvist.pdf") && !html.contains("Angebot.txt"), "{html}");
    assert!(html.contains(&format!("action=\"{files_url}/attach/upload\"")), "{html}");
    assert!(html.contains(&format!("name=\"return_to\" value=\"{page}\"")), "{html}");
    assert!(html.contains(&format!("name=\"target\" value=\"crm:contact:{}\"", contact.id)), "{html}");
    assert!(html.contains("/attach/") && html.contains("/detach"), "{html}");
    assert!(html.contains(&format!("{files_url}/attach/pick?target=crm%3Acontact%3A{}", contact.id)), "{html}");
    // Sent back with a refusal: the panel says why, the page URL is clean.
    let html = panel(format!("{page}?files_error=upload-over-quota")).await;
    assert!(html.contains("not enough storage") && html.contains(&format!("value=\"{page}\"")), "{html}");
    let html = panel(format!("{page}?files_error=upload-too-large")).await;
    assert!(html.contains("1.0 MB"), "{html}");

    // An unknown target, and tiny-files down: no panel at all.
    assert!(get(format!("{crm_url}/web/attachments?target=crm:user:1")).await.is_empty());
    std::env::set_var("TINY_FILES_URL", "http://127.0.0.1:1");
    assert!(panel(page.clone()).await.is_empty(), "hidden while tiny-files is down");
    let html = get(page).await;
    assert!(html.contains("Anna Lindqvist"), "the contact page itself still works");

    let _ = std::fs::remove_file(&files_db);
    let _ = std::fs::remove_file(&crm_db);
}
