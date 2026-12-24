//! End-to-end against a local-folder blob store (auth off, as in dev):
//! upload and download, dedupe, safe headers, size limit and quota,
//! folders, delete, search, and the web pages.

use tiny_core::search::SearchParams;
use tiny_files::{AppState, BlobStore, Limits};
use tiny_files_client::api::*;
use tiny_files_client::TinyFilesClient;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-files-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

fn blob_count(dir: &std::path::Path) -> usize {
    fn walk(d: &std::path::Path) -> usize {
        std::fs::read_dir(d).map(|it| it.flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { 1 }).sum()).unwrap_or(0)
    }
    walk(dir)
}

async fn boot(tag: &str, limits: Limits) -> (String, std::path::PathBuf, tokio::task::JoinHandle<()>) {
    let db = temp(&format!("{tag}.db"));
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let dir = temp(&format!("{tag}-blobs"));
    let store = BlobStore::local(&dir).unwrap();
    let (addr, handle) = tiny_files::spawn_ephemeral(AppState::new(pool, store, limits)).await.unwrap();
    (format!("http://{addr}"), dir, handle)
}

#[tokio::test]
async fn files_end_to_end() {
    let (url, blobs, _h) = boot("e2e", Limits { max_file_bytes: 1_000_000, quota_bytes: None, trash_days: 30, guest_uploads: false }).await;
    let files = TinyFilesClient::new(&url);
    let http = reqwest::Client::new();

    // Folders: a tree, with the path to a folder.
    let contracts = files.create_folder(&CreateFolder { name: "Contracts".into(), parent_id: None }).await.unwrap();
    let y2027 = files.create_folder(&CreateFolder { name: "2027".into(), parent_id: Some(contracts.id) }).await.unwrap();
    let bad = files.create_folder(&CreateFolder { name: "a/b".into(), parent_id: None }).await.unwrap_err();
    assert!(bad.to_string().contains("400"), "{bad}");

    // Upload: the type comes from the content, the name is cleaned.
    let pdf = files.upload(Some(y2027.id), "..\\Angebot Müller.pdf", b"%PDF-1.7\nhello".to_vec()).await.unwrap();
    assert_eq!(pdf.name, "Angebot Müller.pdf");
    assert_eq!(pdf.content_type, "application/pdf");
    assert_eq!(pdf.size, 14);
    let svg =
        files.upload(None, "logo.svg", b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>".to_vec()).await.unwrap();
    assert_eq!(svg.content_type, "text/plain", "SVG is never rendered");

    // Same content twice: two files, one blob, counted once.
    let copy = files.upload(None, "copy.pdf", b"%PDF-1.7\nhello".to_vec()).await.unwrap();
    assert_eq!(copy.sha256, pdf.sha256);
    assert_eq!(blob_count(&blobs), 2);
    let usage = files.usage().await.unwrap();
    assert_eq!(usage.used_bytes, 14 + svg.size);
    assert_eq!(usage.quota_bytes, None);

    // Listing.
    let l = files.list(Some(y2027.id)).await.unwrap();
    assert_eq!(l.ancestors.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Contracts"]);
    assert_eq!(l.files.len(), 1);
    let top = files.list(None).await.unwrap();
    assert_eq!(top.folders.len(), 1);
    assert_eq!(top.files.len(), 2);

    // Download: the bytes, and headers that keep the browser from
    // running anything.
    assert_eq!(files.download(pdf.id).await.unwrap(), b"%PDF-1.7\nhello");
    let r = http.get(format!("{url}/api/v1/files/{}/content", pdf.id)).send().await.unwrap();
    let h = r.headers();
    assert!(h["content-disposition"].to_str().unwrap().starts_with("attachment;"));
    assert!(h["content-disposition"].to_str().unwrap().contains("filename*=UTF-8''Angebot%20M%C3%BCller.pdf"));
    assert_eq!(h["x-content-type-options"], "nosniff");
    assert!(h["content-security-policy"].to_str().unwrap().contains("sandbox"));
    // In the browser: PDFs open inline, text files are downloaded.
    let r = http.get(format!("{url}/d/{}", pdf.id)).send().await.unwrap();
    assert!(r.headers()["content-disposition"].to_str().unwrap().starts_with("inline;"));
    assert_eq!(r.headers()["content-type"], "application/pdf");
    let r = http.get(format!("{url}/d/{}", svg.id)).send().await.unwrap();
    assert!(r.headers()["content-disposition"].to_str().unwrap().starts_with("attachment;"));
    assert_eq!(r.headers()["content-type"], "text/plain");

    // Too large: refused while streaming, nothing stored.
    let err = files.upload(None, "big.bin", vec![7u8; 1_000_001]).await.unwrap_err();
    assert!(err.to_string().contains("413"), "{err}");
    assert_eq!(blob_count(&blobs), 2);
    assert_eq!(files.list(None).await.unwrap().files.len(), 2);

    // A folder with something in it is not deleted.
    let r = http.delete(format!("{url}/api/v1/folders/{}", contracts.id)).send().await.unwrap();
    assert_eq!(r.status(), 409);

    // Delete: to the trash first; the blob stays while anything uses it.
    let r = http.delete(format!("{url}/api/v1/files/{}", pdf.id)).send().await.unwrap();
    assert_eq!(r.status(), 204);
    assert!(files.get(pdf.id).await.is_err());
    assert_eq!(files.trash().await.unwrap().len(), 1);
    // A folder holding a file in the trash is not empty yet.
    assert_eq!(http.delete(format!("{url}/api/v1/folders/{}", y2027.id)).send().await.unwrap().status(), 409);
    files.purge(pdf.id).await.unwrap();
    assert_eq!(blob_count(&blobs), 2);
    files.delete(copy.id).await.unwrap();
    assert_eq!(blob_count(&blobs), 2, "the trash keeps the content");
    files.purge(copy.id).await.unwrap();
    assert_eq!(blob_count(&blobs), 1);
    assert!(files.get(copy.id).await.is_err());
    assert!(files.trash().await.unwrap().is_empty());
    // Now empty: the folders can go, child first.
    assert_eq!(http.delete(format!("{url}/api/v1/folders/{}", y2027.id)).send().await.unwrap().status(), 204);
    assert_eq!(http.delete(format!("{url}/api/v1/folders/{}", contracts.id)).send().await.unwrap().status(), 204);

    // Search by name: files and folders.
    let invoices = files.create_folder(&CreateFolder { name: "Rechnungen".into(), parent_id: None }).await.unwrap();
    files.upload(Some(invoices.id), "Rechnung Mai.txt", b"Betrag: 12 EUR".to_vec()).await.unwrap();
    let res = files.search(&SearchParams { q: "rechnung".into(), ..Default::default() }).await.unwrap();
    assert_eq!(res.app, "files");
    let kinds: Vec<_> = res.hits.iter().map(|h| (h.kind.as_str(), h.path.as_str())).collect();
    assert!(kinds.iter().any(|(k, p)| *k == "folder" && *p == format!("/f/{}", invoices.id)), "{kinds:?}");
    assert!(kinds.iter().any(|(k, p)| *k == "file" && p.starts_with("/d/")), "{kinds:?}");

    // Web: the folder pages and the upload form.
    let html = http.get(format!("{url}/f/{}", invoices.id)).send().await.unwrap().text().await.unwrap();
    assert!(html.contains("Rechnung Mai.txt") && html.contains("enctype=\"multipart/form-data\""), "{html}");
    let form = reqwest::multipart::Form::new()
        .text("folder_id", invoices.id.to_string())
        .part("file", reqwest::multipart::Part::bytes(b"web".to_vec()).file_name("web.txt"));
    let r = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .post(format!("{url}/upload"))
        .multipart(form)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 303);
    assert_eq!(r.headers()["location"], format!("/f/{}", invoices.id));
    // A folder form with a bad name answers with the page and the reason.
    let r = http.post(format!("{url}/folders")).form(&[("name", ".."), ("parent_id", "")]).send().await.unwrap();
    assert_eq!(r.status(), 422);
}

#[tokio::test]
async fn quota_refuses_new_content_only() {
    let (url, _blobs, _h) =
        boot("quota", Limits { max_file_bytes: 1_000_000, quota_bytes: Some(100), trash_days: 30, guest_uploads: false }).await;
    let files = TinyFilesClient::new(&url);
    let a = files.upload(None, "a.txt", vec![b'a'; 80]).await.unwrap();
    // Over the quota: refused.
    let err = files.upload(None, "b.txt", vec![b'b'; 30]).await.unwrap_err();
    assert!(err.to_string().contains("413") && err.to_string().contains("upload-over-quota"), "{err}");
    // The refusal names the quota and the setting that changes it.
    assert!(err.to_string().contains("100 B") && err.to_string().contains("TINY_FILES_QUOTA_GB"), "{err}");
    // The same content again costs nothing, so it is allowed.
    let again = files.upload(None, "a copy.txt", vec![b'a'; 80]).await.unwrap();
    assert_eq!(again.sha256, a.sha256);
    let usage = files.usage().await.unwrap();
    assert_eq!((usage.used_bytes, usage.quota_bytes), (80, Some(100)));
    let html = reqwest::get(format!("{url}/")).await.unwrap().text().await.unwrap();
    assert!(html.contains("<progress class=\"files-meter\" max=\"100\" value=\"80\""), "{html}");
}

/// `TINY_FILES_QUOTA_GB=0`: no quota, and the page shows no meter.
#[tokio::test]
async fn zero_means_no_quota() {
    let limits = Limits::from_lookup(|k| (k == "TINY_FILES_QUOTA_GB").then(|| "0".to_string()));
    assert_eq!(limits.quota_bytes, None);
    let (url, _blobs, _h) = boot("no-quota", Limits { max_file_bytes: 1_000_000, ..limits }).await;
    let files = TinyFilesClient::new(&url);
    files.upload(None, "a.txt", vec![b'a'; 80]).await.unwrap();
    files.upload(None, "b.txt", vec![b'b'; 30]).await.unwrap();
    assert_eq!(files.usage().await.unwrap().quota_bytes, None);
    let html = reqwest::get(format!("{url}/")).await.unwrap().text().await.unwrap();
    assert!(!html.contains("<progress class=\"files-meter\" max"), "{html}");
}

/// Out of the box: 50 GB in all, 1 GB per file, and the pages say so.
#[tokio::test]
async fn the_default_limits_are_shown() {
    let limits = Limits::from_lookup(|_| None);
    assert_eq!((limits.quota_bytes, limits.max_file_bytes, limits.guest_uploads), (Some(50_000_000_000), 1_000_000_000, false));
    let (url, _blobs, _h) = boot("defaults", limits).await;
    let usage = TinyFilesClient::new(&url).usage().await.unwrap();
    assert_eq!((usage.quota_bytes, usage.max_file_bytes), (Some(50_000_000_000), 1_000_000_000));
    let page = |lang: &'static str| {
        let url = url.clone();
        async move { reqwest::Client::new().get(format!("{url}/")).header("accept-language", lang).send().await.unwrap().text().await.unwrap() }
    };
    let en = page("en").await;
    assert!(en.contains("Up to 1.0 GB per file") && en.contains("of 50.0 GB used"), "{en}");
    let de = page("de").await;
    assert!(de.contains("Bis 1,0 GB pro Datei") && de.contains("von 50,0 GB belegt"), "{de}");
}

/// The same flow on S3, when a test bucket is configured, e.g. RustFS:
///
/// ```sh
/// docker run -d -p 9000:9000 -e RUSTFS_ACCESS_KEY=dev -e RUSTFS_SECRET_KEY=devsecret rustfs/rustfs
/// # create the bucket "tiny-files-test", then:
/// TINY_FILES_TEST_S3_ENDPOINT=http://127.0.0.1:9000 TINY_DEV=1 cargo test -p tiny-files s3
/// ```
#[tokio::test]
async fn s3_round_trip() {
    let Ok(endpoint) = std::env::var("TINY_FILES_TEST_S3_ENDPOINT") else {
        eprintln!("skipped: TINY_FILES_TEST_S3_ENDPOINT not set");
        return;
    };
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.to_string());
    let store = BlobStore::s3(&tiny_files::store::S3Config {
        bucket: env("TINY_FILES_TEST_S3_BUCKET", "tiny-files-test"),
        endpoint: Some(endpoint),
        region: "us-east-1".into(),
        access_key_id: Some(env("TINY_FILES_TEST_S3_ACCESS_KEY_ID", "dev")),
        secret_access_key: Some(env("TINY_FILES_TEST_S3_SECRET_ACCESS_KEY", "devsecret")),
    })
    .unwrap();
    let db = temp("s3.db");
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let (addr, _h) = tiny_files::spawn_ephemeral(AppState::new(
        pool,
        store.clone(),
        Limits { max_file_bytes: 30_000_000, quota_bytes: None, trash_days: 30, guest_uploads: false },
    ))
    .await
    .unwrap();
    let files = TinyFilesClient::new(format!("http://{addr}"));

    // Larger than one multipart part (8 MiB), with a unique content.
    let mut big = vec![0u8; 20_000_000];
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    for (i, b) in big.iter_mut().enumerate() {
        *b = ((i as u128 * 31 + seed) % 251) as u8;
    }
    let f = files.upload(None, "big.bin", big.clone()).await.unwrap();
    assert!(store.exists(&f.sha256).await.unwrap());
    assert_eq!(files.download(f.id).await.unwrap(), big);
    let http = reqwest::Client::new();
    assert_eq!(http.delete(format!("http://{addr}/api/v1/files/{}", f.id)).send().await.unwrap().status(), 204);
    assert!(store.exists(&f.sha256).await.unwrap(), "the trash keeps the content");
    files.purge(f.id).await.unwrap();
    assert!(!store.exists(&f.sha256).await.unwrap(), "the last file's blob is removed");
}
