//! Plan files.md steps 2 and 3 (ADR 45) against a local-folder store
//! (auth off): attachments to records, files uploaded to a record only,
//! versions, the trash and its purge, thumbnails, and the forms the
//! attachments panel on other apps' pages posts to.

use std::io::Cursor;

use tiny_files::{AppState, BlobStore, Limits};
use tiny_files_client::api::*;
use tiny_files_client::TinyFilesClient;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-files-att-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

fn blob_count(dir: &std::path::Path, prefix: &str) -> usize {
    fn walk(d: &std::path::Path) -> usize {
        std::fs::read_dir(d).map(|it| it.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()).unwrap_or(0)
    }
    walk(&dir.join(prefix))
}

async fn boot(tag: &str, limits: Limits) -> (String, AppState, std::path::PathBuf) {
    let db = temp(&format!("{tag}.db"));
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let dir = temp(&format!("{tag}-blobs"));
    let state = AppState::new(pool, BlobStore::local(&dir).unwrap(), limits);
    let (addr, _h) = tiny_files::spawn_ephemeral(state.clone()).await.unwrap();
    (format!("http://{addr}"), state, dir)
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgb8(img).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

#[tokio::test]
async fn attachments_on_records() {
    let (url, _state, _dir) = boot("attach", Limits::with_max_bytes(1_000_000)).await;
    let files = TinyFilesClient::new(&url);
    let deal = Target::new("crm", "deal", 4);
    let contact = Target::new("crm", "contact", 9);

    // A document from a folder, attached to two records.
    let folder = files.create_folder(&CreateFolder { name: "Angebote".into(), parent_id: None }).await.unwrap();
    let offer = files.upload(Some(folder.id), "Angebot.pdf", b"%PDF-1.7\noffer".to_vec()).await.unwrap();
    let a = files.attach(offer.id, &deal).await.unwrap();
    assert_eq!((a.target.clone(), a.file.id), (deal.clone(), offer.id));
    files.attach(offer.id, &deal).await.unwrap(); // twice: still one link
    files.attach(offer.id, &contact).await.unwrap();
    assert_eq!(files.attachments(&deal).await.unwrap().len(), 1);
    assert_eq!(files.file_targets(offer.id).await.unwrap(), [deal.clone(), contact.clone()]);

    // Uploaded to the record: attached, but not listed in the folders.
    let scan = files.upload_attachment(&deal, "Lieferschein.txt", b"delivery note".to_vec()).await.unwrap();

    // The suite search finds documents, not files uploaded to a record:
    // those are reached through the record's page only.
    let search = |q: &'static str| {
        let url = format!("{url}/api/v1/search?q={q}");
        async move {
            let v: serde_json::Value = reqwest::get(url).await.unwrap().json().await.unwrap();
            v["hits"].as_array().unwrap().iter().map(|h| h["title"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        }
    };
    assert!(search("Angebot").await.contains(&"Angebot.pdf".to_string()), "documents are found");
    assert_eq!(search("Lieferschein").await, Vec::<String>::new(), "a record's upload is not in the search");
    assert!(scan.attachment_only);
    assert_eq!(
        files.attachments(&deal).await.unwrap().iter().map(|a| a.file.name.as_str()).collect::<Vec<_>>(),
        ["Angebot.pdf", "Lieferschein.txt"]
    );
    assert!(files.list(None).await.unwrap().files.is_empty());
    assert!(files.attachments(&Target::new("crm", "deal", 5)).await.unwrap().is_empty());

    // Unknown targets are refused.
    let http = reqwest::Client::new();
    let r = http.get(format!("{url}/api/v1/attachments?target=crm:user:1")).send().await.unwrap();
    assert_eq!(r.status(), 400);
    let form = reqwest::multipart::Form::new()
        .text("target", "nope:x:1")
        .part("file", reqwest::multipart::Part::bytes(b"x".to_vec()).file_name("x.txt"));
    let r = http.post(format!("{url}/api/v1/files")).multipart(form).send().await.unwrap();
    assert_eq!(r.status(), 400);
    assert!(r.text().await.unwrap().contains("target-invalid"));

    // Detach: a document stays in its folder; a file uploaded only to
    // the record goes to the trash with its last attachment.
    files.detach(offer.id, &deal).await.unwrap();
    assert!(files.get(offer.id).await.is_ok());
    assert_eq!(files.file_targets(offer.id).await.unwrap(), std::slice::from_ref(&contact));
    files.detach(scan.id, &deal).await.unwrap();
    assert!(files.get(scan.id).await.is_err());
    assert_eq!(files.trash().await.unwrap().iter().map(|t| t.file.id).collect::<Vec<_>>(), [scan.id]);
    assert!(files.detach(scan.id, &deal).await.is_err(), "not attached any more");
    // Restored, it is back on the deal: without a record nobody but an
    // admin could reach it (ADR 62).
    files.restore(scan.id).await.unwrap();
    assert_eq!(files.attachments(&deal).await.unwrap().iter().map(|a| a.file.id).collect::<Vec<_>>(), [scan.id]);

    // The file page lists where it is attached, with links into the app.
    let page = http.get(format!("{url}/files/{}", offer.id)).send().await.unwrap().text().await.unwrap();
    assert!(page.contains("crm:contact:9") && page.contains("/contacts/9"), "{page}");
}

#[tokio::test]
async fn moving_files() {
    let (url, _state, _dir) = boot("move", Limits::with_max_bytes(1_000_000)).await;
    let files = TinyFilesClient::new(&url);
    let a = files.create_folder(&CreateFolder { name: "Kunden".into(), parent_id: None }).await.unwrap();
    let b = files.create_folder(&CreateFolder { name: "2027".into(), parent_id: Some(a.id) }).await.unwrap();
    let doc = files.upload(Some(a.id), "Vertrag.pdf", b"%PDF-1.7\nc".to_vec()).await.unwrap();

    let moved = files.move_file(doc.id, Some(b.id)).await.unwrap();
    assert_eq!(moved.folder_id, Some(b.id));
    assert!(files.list(Some(a.id)).await.unwrap().files.is_empty());
    assert_eq!(files.list(Some(b.id)).await.unwrap().files.len(), 1);
    files.move_file(doc.id, None).await.unwrap();
    assert_eq!(files.list(None).await.unwrap().files.len(), 1);
    assert!(files.move_file(doc.id, Some(999)).await.unwrap_err().to_string().contains("404"));
    assert!(files.move_file(999, None).await.unwrap_err().to_string().contains("404"));

    // A file uploaded to a record becomes a document there; it stays attached.
    let deal = Target::new("crm", "deal", 1);
    let scan = files.upload_attachment(&deal, "Scan.txt", b"scan".to_vec()).await.unwrap();
    let page = reqwest::get(format!("{url}/files/{}", scan.id)).await.unwrap().text().await.unwrap();
    assert!(page.contains("action=\"/files/") && page.contains("Kunden / 2027"), "{page}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let r = http.post(format!("{url}/files/{}/move", scan.id)).form(&[("folder_id", b.id.to_string())]).send().await.unwrap();
    assert_eq!((r.status().as_u16(), r.headers()["location"].to_str().unwrap()), (303, format!("/files/{}", scan.id).as_str()));
    let scan = files.get(scan.id).await.unwrap();
    assert!(!scan.attachment_only && scan.folder_id == Some(b.id));
    assert_eq!(files.attachments(&deal).await.unwrap().len(), 1);
    // Detached now, it stays: it is a document.
    files.detach(scan.id, &deal).await.unwrap();
    assert!(files.get(scan.id).await.is_ok());
}

#[tokio::test]
async fn versions_trash_and_purge() {
    let (url, state, dir) =
        boot("versions", Limits { max_file_bytes: 1_000_000, quota_bytes: Some(1000), trash_days: 30, guest_uploads: false }).await;
    let files = TinyFilesClient::new(&url);

    let v1 = files.upload(None, "Vertrag.txt", vec![b'1'; 100]).await.unwrap();
    assert_eq!(v1.version, 1);
    let v2 = files.upload_version(v1.id, vec![b'2'; 200]).await.unwrap();
    assert_eq!((v2.id, v2.version, v2.size, v2.name.as_str()), (v1.id, 2, 200, "Vertrag.txt"));
    let err = files.upload_version(v1.id, vec![b'2'; 200]).await.unwrap_err();
    assert!(err.to_string().contains("409") && err.to_string().contains("version-unchanged"), "{err}");
    let versions = files.versions(v1.id).await.unwrap();
    assert_eq!(versions.iter().map(|v| (v.number, v.size)).collect::<Vec<_>>(), [(2, 200), (1, 100)]);
    assert_eq!(files.download(v1.id).await.unwrap(), vec![b'2'; 200]);
    assert_eq!(files.download_version(v1.id, 1).await.unwrap(), vec![b'1'; 100]);
    assert!(files.download_version(v1.id, 3).await.is_err());
    // An old version made current again: a new version with its
    // content, no new blob; the current one can't be "restored".
    let http = reqwest::Client::new();
    let r = http.post(format!("{url}/api/v1/files/{}/versions/2/restore", v1.id)).send().await.unwrap();
    assert_eq!(r.status(), 409);
    let r = http.post(format!("{url}/api/v1/files/{}/versions/1/restore", v1.id)).send().await.unwrap();
    let v3: FileMeta = r.json().await.unwrap();
    assert_eq!((v3.version, v3.size, v3.sha256.clone()), (3, 100, v1.sha256.clone()));
    assert_eq!(files.download(v1.id).await.unwrap(), vec![b'1'; 100]);
    let v3 = files.upload_version(v1.id, vec![b'2'; 200]).await.unwrap(); // back to v2's content
    assert_eq!(v3.version, 4);
    // Old versions count against the quota.
    assert_eq!(files.usage().await.unwrap().used_bytes, 300);
    let err = files.upload_version(v1.id, vec![b'3'; 800]).await.unwrap_err();
    assert!(err.to_string().contains("upload-over-quota"), "{err}");

    // A second file shares version 1's content.
    let other = files.upload(None, "Kopie.txt", vec![b'1'; 100]).await.unwrap();
    assert_eq!(blob_count(&dir, "sha256"), 2);

    // Trash: hidden from listings, search and reads; restorable.
    files.delete(v1.id).await.unwrap();
    assert!(files.get(v1.id).await.is_err());
    assert!(files.versions(v1.id).await.is_err());
    assert_eq!(files.list(None).await.unwrap().files.len(), 1);
    let found = files.search(&tiny_core::search::SearchParams { q: "vertrag".into(), ..Default::default() }).await.unwrap();
    assert!(found.hits.is_empty(), "{:?}", found.hits);
    let trash = files.trash().await.unwrap();
    assert_eq!(trash.len(), 1);
    assert_eq!(trash[0].purge_on.len(), 10);
    files.restore(v1.id).await.unwrap();
    let found = files.search(&tiny_core::search::SearchParams { q: "vertrag".into(), ..Default::default() }).await.unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(files.restore(v1.id).await.is_err(), "not in the trash");

    // Expiry: nothing is old enough yet; with 0 days everything is.
    files.delete(v1.id).await.unwrap();
    assert_eq!(tiny_files::service::purge_expired(&state).await.unwrap(), 0);
    let now = AppState { limits: Limits { trash_days: 0, ..state.limits }, ..state.clone() };
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    // Another process on this database is purging: this one leaves it.
    let elsewhere = tiny_core::lease::acquire(&state.pool, "trash.purge").await.unwrap().expect("free");
    assert_eq!(tiny_files::service::purge_expired(&now).await.unwrap(), 0);
    elsewhere.release().await;
    assert_eq!(tiny_files::service::purge_expired(&now).await.unwrap(), 1);
    assert!(files.trash().await.unwrap().is_empty());
    // Version 2's blob went; version 1's content stays for the copy.
    assert_eq!(blob_count(&dir, "sha256"), 1);
    assert_eq!(files.download(other.id).await.unwrap(), vec![b'1'; 100]);
    assert_eq!(files.usage().await.unwrap().used_bytes, 100);
}

#[tokio::test]
async fn thumbnails() {
    let (url, _state, dir) = boot("thumbs", Limits::with_max_bytes(5_000_000)).await;
    let files = TinyFilesClient::new(&url);
    let photo = files.upload(None, "Foto.png", png(600, 300)).await.unwrap();
    let thumb = files.thumbnail(photo.id).await.unwrap();
    let img = image::load_from_memory(&thumb).unwrap();
    assert_eq!((img.width(), img.height()), (256, 128));
    assert_eq!(blob_count(&dir, "thumb"), 1, "kept next to the blob");
    assert_eq!(files.thumbnail(photo.id).await.unwrap(), thumb, "served from the store");
    let r = reqwest::get(format!("{url}/t/{}", photo.id)).await.unwrap();
    assert_eq!(r.headers()["content-type"], "image/jpeg");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");

    // Asked for again each time, and sent only when it changed.
    assert_eq!(r.headers()["cache-control"], "private, no-cache");
    let etag = r.headers()["etag"].clone();
    let again = |etag: &reqwest::header::HeaderValue| {
        reqwest::Client::new().get(format!("{url}/t/{}", photo.id)).header("if-none-match", etag.clone()).send()
    };
    let same = again(&etag).await.unwrap();
    assert_eq!((same.status().as_u16(), &same.headers()["etag"]), (304, &etag));
    assert!(same.bytes().await.unwrap().is_empty());
    let other = again(&"\"other\"".parse().unwrap()).await.unwrap();
    assert_eq!(other.status(), 200);

    // Other types, and broken pictures, get none.
    let text = files.upload(None, "a.txt", b"hello".to_vec()).await.unwrap();
    assert!(files.thumbnail(text.id).await.unwrap_err().to_string().contains("404"));
    let mut broken = png(10, 10);
    broken.truncate(40);
    let broken = files.upload(None, "kaputt.png", broken).await.unwrap();
    assert!(files.thumbnail(broken.id).await.is_err());

    // The listing shows the thumbnail instead of the icon.
    let html = reqwest::get(format!("{url}/")).await.unwrap().text().await.unwrap();
    assert!(html.contains(&format!("src=\"/t/{}\"", photo.id)), "{html}");

    // Removed for good: the thumbnail goes with the blob.
    files.delete(photo.id).await.unwrap();
    files.purge(photo.id).await.unwrap();
    assert_eq!(blob_count(&dir, "thumb"), 0);
}

#[tokio::test]
async fn panel_forms_send_the_browser_back() {
    let (url, _state, _dir) = boot("forms", Limits::with_max_bytes(1000)).await;
    let files = TinyFilesClient::new(&url);
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    // The registry's CRM (default URL) is a suite origin.
    let back = "http://127.0.0.1:3000/deals/4/edit";
    let form = |return_to: &str, size: usize| {
        reqwest::multipart::Form::new()
            .text("return_to", return_to.to_string())
            .text("target", "crm:deal:4")
            .part("file", reqwest::multipart::Part::bytes(vec![b'x'; size]).file_name("notiz.txt"))
    };

    let r = http.post(format!("{url}/attach/upload")).multipart(form(back, 10)).send().await.unwrap();
    assert_eq!(r.status(), 303);
    assert_eq!(r.headers()["location"], format!("{back}#attachments"));
    let on_deal = files.attachments(&Target::new("crm", "deal", 4)).await.unwrap();
    assert_eq!(on_deal.len(), 1);

    // Too large: back with the reason for the panel.
    let r = http.post(format!("{url}/attach/upload")).multipart(form(back, 2000)).send().await.unwrap();
    assert_eq!(r.headers()["location"], format!("{back}?files_error=upload-too-large#attachments"));
    // Somewhere outside the suite: not followed.
    let r = http.post(format!("{url}/attach/upload")).multipart(form("https://evil.example/x", 10)).send().await.unwrap();
    assert_eq!(r.headers()["location"], "/#attachments");

    // Remove from the record.
    let id = on_deal[0].file.id;
    let r = http.post(format!("{url}/attach/{id}/detach")).form(&[("target", "crm:deal:4"), ("return_to", back)]).send().await.unwrap();
    assert_eq!(r.headers()["location"], format!("{back}#attachments"));
    assert!(files.attachments(&Target::new("crm", "deal", 4)).await.unwrap().iter().all(|a| a.file.id != id));

    // "From documents": the picker lists stored documents (not files
    // uploaded to records) and attaches one, back to the record.
    let doc = files.upload(None, "Preisliste 2027.pdf", b"%PDF-1.7\nprices".to_vec()).await.unwrap();
    let html = reqwest::get(format!("{url}/attach/pick?target=crm:deal:4&return_to={}&q=preis", tiny_core::web::urlencode(back)))
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("Preisliste 2027.pdf") && html.contains(&format!("/attach/{}/attach", doc.id)), "{html}");
    assert!(!html.contains("notiz.txt"), "attachment-only files are not offered");
    let r =
        http.post(format!("{url}/attach/{}/attach", doc.id)).form(&[("target", "crm:deal:4"), ("return_to", back)]).send().await.unwrap();
    assert_eq!(r.headers()["location"], format!("{back}#attachments"));
    assert!(files.attachments(&Target::new("crm", "deal", 4)).await.unwrap().iter().any(|a| a.file.id == doc.id));

    // The trash page lists it, with restore.
    let html = reqwest::get(format!("{url}/trash")).await.unwrap().text().await.unwrap();
    assert!(html.contains("notiz.txt") && html.contains(&format!("/trash/{id}/restore")), "{html}");
}

#[tokio::test]
async fn names_are_found_whatever_the_case_of_an_umlaut() {
    let (url, _state, _dir) = boot("umlaut", Limits::with_max_bytes(1000)).await;
    let files = TinyFilesClient::new(&url);
    files.upload(None, "Übersicht 2026.txt", b"x".to_vec()).await.unwrap();
    files.upload(None, "100%.txt", b"x".to_vec()).await.unwrap();
    for (q, found) in [("übersicht", true), ("ÜBERSICHT", true), ("bersicht 2027", false)] {
        let page = reqwest::Client::new()
            .get(format!("{url}/attach/pick"))
            .query(&[("target", "crm:deal:4"), ("q", q)])
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert_eq!(page.contains("Übersicht 2026.txt"), found, "{q}");
    }
}
