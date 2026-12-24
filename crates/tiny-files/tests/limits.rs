//! What a request may cost in memory: forms and JSON keep axum's small
//! body limit, only the upload routes take large bodies, text fields of
//! an upload are short, and thumbnails have a pixel budget.

use std::io::Cursor;

use reqwest::multipart::{Form, Part};
use tiny_files::{AppState, BlobStore, Limits};
use tiny_files_client::TinyFilesClient;

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-files-limits-{tag}-{}", std::process::id()));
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

async fn boot(tag: &str, limits: Limits) -> (String, std::path::PathBuf) {
    let db = temp(&format!("{tag}.db"));
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_files::migrator()).await.unwrap();
    let dir = temp(&format!("{tag}-blobs"));
    let state = AppState::new(pool, BlobStore::local(&dir).unwrap(), limits);
    let (addr, _h) = tiny_files::spawn_ephemeral(state).await.unwrap();
    (format!("http://{addr}"), dir)
}

fn file(size: usize, fill: u8) -> Form {
    Form::new().part("file", Part::bytes(vec![fill; size]).file_name("big.bin"))
}

const MB: usize = 1_000_000;

/// Sends a request the server must refuse as too large. It answers 413
/// as soon as it has seen enough and closes the connection; when that
/// happens while the client is still writing the body, the client sees
/// a broken connection and no answer. Both are a refusal.
async fn refused(req: reqwest::RequestBuilder) -> Option<reqwest::Response> {
    match req.send().await {
        Ok(r) => {
            assert_eq!(r.status(), 413);
            Some(r)
        }
        Err(e) => {
            assert!(e.is_request() || e.is_body(), "{e:?}");
            None
        }
    }
}

#[tokio::test]
async fn only_upload_routes_take_large_bodies() {
    // A per-file limit far above axum's default of 2 MB.
    let (url, _dir) = boot("bodies", Limits::with_max_bytes(5_000_000)).await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let long = "x".repeat(3 * MB);

    // JSON and forms are read into memory whole: refused over 2 MB.
    refused(http.post(format!("{url}/api/v1/folders")).json(&serde_json::json!({ "name": long }))).await;
    refused(http.put(format!("{url}/api/v1/folders/1/access")).json(&serde_json::json!({ "group_ids": [], "pad": long }))).await;
    refused(http.post(format!("{url}/folders")).form(&[("name", long.as_str())])).await;
    refused(http.post(format!("{url}/attach/1/detach")).form(&[("target", long.as_str())])).await;

    // Every upload route still takes a file over 2 MB.
    let r = http.post(format!("{url}/api/v1/files")).multipart(file(3 * MB, b'a')).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let uploaded: serde_json::Value = r.json().await.unwrap();
    let (id, size) = (uploaded[0]["id"].as_i64().unwrap(), uploaded[0]["size"].as_i64().unwrap());
    assert_eq!(size, 3 * MB as i64);
    let r = http.post(format!("{url}/api/v1/files/{id}/versions")).multipart(file(3 * MB, b'b')).send().await.unwrap();
    assert_eq!(r.status(), 200);
    let r = http.post(format!("{url}/upload")).multipart(file(3 * MB, b'c')).send().await.unwrap();
    assert_eq!(r.status(), 303);
    let r = http.post(format!("{url}/files/{id}/versions")).multipart(file(3 * MB, b'd')).send().await.unwrap();
    assert_eq!(r.status(), 303);
    let form = file(3 * MB, b'e').text("target", "crm:deal:4");
    let r = http.post(format!("{url}/attach/upload")).multipart(form).send().await.unwrap();
    assert_eq!(r.headers()["location"], "/#attachments");

    // The per-file limit holds as before.
    if let Some(r) = refused(http.post(format!("{url}/api/v1/files")).multipart(file(6 * MB, b'f'))).await {
        let body: serde_json::Value = r.json().await.unwrap();
        assert_eq!(body["code"], "upload-too-large");
    }
}

#[tokio::test]
async fn long_text_fields_of_an_upload_are_refused() {
    let (url, dir) = boot("fields", Limits::with_max_bytes(5_000_000)).await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let long = "1".repeat(100_000);
    let part = || Part::bytes(b"hello".to_vec()).file_name("a.txt");

    for name in ["folder_id", "target", "return_to"] {
        let form = Form::new().text(name, long.clone()).part("file", part());
        let r = http.post(format!("{url}/api/v1/files")).multipart(form).send().await.unwrap();
        assert_eq!(r.status(), 400, "{name}");
        let body: serde_json::Value = r.json().await.unwrap();
        assert_eq!(body["code"], "upload-broken", "{name}");
    }
    // The panel's form: back with the reason, the file not taken.
    let form = Form::new().text("return_to", long.clone()).text("target", "crm:deal:4").part("file", part());
    let r = http.post(format!("{url}/attach/upload")).multipart(form).send().await.unwrap();
    assert_eq!(r.headers()["location"], "/?files_error=upload-broken#attachments");
    assert_eq!(blob_count(&dir), 0);

    // A field of ordinary length is taken.
    let form = Form::new().text("return_to", "/".repeat(2000)).text("target", "crm:deal:4").part("file", part());
    let r = http.post(format!("{url}/attach/upload")).multipart(form).send().await.unwrap();
    assert_eq!(r.headers()["location"], "/#attachments");
    assert_eq!(blob_count(&dir), 1);
}

fn gray_png(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(image::GrayImage::new(w, h)).write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

#[tokio::test]
async fn thumbnails_have_a_pixel_budget_and_are_made_once() {
    let (url, dir) = boot("thumbs", Limits::with_max_bytes(5_000_000)).await;
    let files = TinyFilesClient::new(&url);

    // A small file that decodes to more than 40 megapixels: none.
    let huge = files.upload(None, "huge.png", gray_png(8000, 5001)).await.unwrap();
    assert!(huge.size < 1_000_000, "{}", huge.size);
    assert!(files.thumbnail(huge.id).await.unwrap_err().to_string().contains("404"));
    assert!(files.thumbnail(huge.id).await.is_err(), "not tried again");
    assert!(!dir.join("thumb").exists() || blob_count(&dir.join("thumb")) == 0);

    // Many requests for one picture at once: the same thumbnail, stored once.
    let photo = files.upload(None, "photo.png", gray_png(3000, 2000)).await.unwrap();
    let asked = (0..12).map(|_| files.thumbnail(photo.id));
    let thumbs: Vec<Vec<u8>> = futures::future::join_all(asked).await.into_iter().map(Result::unwrap).collect();
    assert!(thumbs.iter().all(|t| *t == thumbs[0]));
    assert_eq!(blob_count(&dir.join("thumb")), 1);
}
