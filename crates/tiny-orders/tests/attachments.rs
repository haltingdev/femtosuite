//! The "Attachments" panel on invoices (plan files.md, ADR 45): boot
//! tiny-orders and tiny-files, attach a file to an invoice, and check
//! the invoice page loads the panel from tiny-files over real HTTP, for
//! a draft and for an issued invoice.

use serde_json::{json, Value};
use tiny_files_client::api::Target;
use tiny_files_client::TinyFilesClient;
use tiny_orders::crm::CrmLink;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-orders-attachments-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

#[tokio::test]
async fn invoices_show_their_files() {
    let files_db = temp("files.db");
    let files_pool = tiny_core::db::init_pool(&format!("sqlite:{}", files_db.display()), tiny_files::migrator()).await.unwrap();
    let store = tiny_files::BlobStore::local(temp("blobs")).unwrap();
    let limits = tiny_files::Limits { max_file_bytes: 1_000_000, quota_bytes: None, trash_days: 30, guest_uploads: false };
    let (files_addr, _f) = tiny_files::spawn_ephemeral(tiny_files::AppState::new(files_pool, store, limits)).await.unwrap();
    let files_url = format!("http://{files_addr}");

    let orders_db = temp("orders.db");
    let orders_pool = tiny_core::db::init_pool(&format!("sqlite:{}", orders_db.display()), tiny_orders::migrator()).await.unwrap();
    let (orders_addr, _o) = tiny_orders::spawn_ephemeral(orders_pool.clone(), CrmLink::new("http://127.0.0.1:1")).await.unwrap();
    let orders_url = format!("http://{orders_addr}");
    std::env::set_var("TINY_FILES_URL", &files_url);
    std::env::set_var("TINY_ORDERS_URL", &orders_url);

    let http = reqwest::Client::new();
    let invoice: Value = http
        .post(format!("{orders_url}/api/v1/invoices"))
        .json(&json!({ "amount_cents": 12_000, "crm_contact_id": 1 }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = invoice["id"].as_i64().expect("invoice id");
    let target = format!("orders:invoice:{id}");

    let files = TinyFilesClient::new(&files_url);
    files.upload_attachment(&Target::new("orders", "invoice", id), "Lieferschein.pdf", b"%PDF-1.7\nx".to_vec()).await.unwrap();

    let page = format!("{orders_url}/invoices/{id}");
    let get = |url: String| {
        let http = http.clone();
        async move { http.get(url).send().await.unwrap().text().await.unwrap() }
    };
    // The draft page loads the panel lazily, outside the editor's form.
    let html = get(page.clone()).await;
    let include = format!("hx-get=\"/web/attachments?target={target}\"");
    assert!(html.contains(&include), "{html}");
    let form_end = html.rfind("</form>").expect("editor form");
    assert!(html.find(&include).unwrap() > form_end, "the panel's upload form must not nest in the editor");

    // The panel lists the file and uploads straight to tiny-files.
    let panel = http
        .get(format!("{orders_url}/web/attachments?target={target}"))
        .header("hx-current-url", &page)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(panel.contains("Lieferschein.pdf"), "{panel}");
    assert!(panel.contains(&format!("action=\"{files_url}/attach/upload\"")), "{panel}");
    assert!(panel.contains(&format!("name=\"target\" value=\"{target}\"")), "{panel}");

    // Issued invoices (the read-only page) keep the panel. Issuing for
    // real needs seller details; only the page's mode matters here.
    sqlx::query("UPDATE invoices SET status = 'sent' WHERE id = ?").bind(id).execute(&orders_pool).await.unwrap();
    let html = get(page.clone()).await;
    assert!(!html.contains("class=\"invoice-editor\"") && html.contains(&include), "{html}");

    // tiny-files down: no panel, the invoice page still works.
    std::env::set_var("TINY_FILES_URL", "http://127.0.0.1:1");
    let panel = get(format!("{orders_url}/web/attachments?target={target}")).await;
    assert!(panel.is_empty(), "{panel}");

    let _ = std::fs::remove_file(&files_db);
    let _ = std::fs::remove_file(&orders_db);
}
