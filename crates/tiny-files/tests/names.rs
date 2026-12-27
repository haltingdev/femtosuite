//! Names are unique in a folder (ADR 80), whichever way something gets
//! there: uploads and restores get a number, everything else is refused.
//! Renaming, and moving folders.

use tiny_core::http::ApiError;
use tiny_core::search::SearchParams;
use tiny_files::{AppState, BlobStore, Limits};
use tiny_files_client::api::{CreateFolder, FileMeta, Folder, Target};
use tiny_files_client::TinyFilesClient;

struct World {
    url: String,
    files: TinyFilesClient,
    state: AppState,
    http: reqwest::Client,
}

async fn boot(tag: &str) -> World {
    let base = std::env::temp_dir().join(format!("tiny-files-names-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", base.join("t.db").display()), tiny_files::migrator()).await.unwrap();
    let store = BlobStore::local(base.join("blobs")).unwrap();
    let state = AppState::new(pool, store, Limits::with_max_bytes(1_000_000));
    let (addr, _h) = tiny_files::spawn_ephemeral(state.clone()).await.unwrap();
    let url = format!("http://{addr}");
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    World { files: TinyFilesClient::new(&url), url, state, http }
}

impl World {
    async fn folder(&self, name: &str, parent_id: Option<i64>) -> Result<Folder, ApiError> {
        self.files.create_folder(&CreateFolder { name: name.into(), parent_id }).await
    }
    async fn upload(&self, folder: Option<i64>, name: &str) -> FileMeta {
        self.files.upload(folder, name, name.as_bytes().to_vec()).await.unwrap()
    }
    /// Folders, then files.
    async fn list(&self, folder: Option<i64>) -> Vec<String> {
        let l = self.files.list(folder).await.unwrap();
        l.folders.into_iter().map(|f| f.name).chain(l.files.into_iter().map(|f| f.name)).collect()
    }
    async fn form(&self, path: &str, fields: &[(&str, &str)]) -> (u16, String, String) {
        let r = self.http.post(format!("{}{path}", self.url)).form(fields).send().await.unwrap();
        let to = r.headers().get("location").map(|l| l.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), to, r.text().await.unwrap())
    }
    async fn page(&self, path: &str, lang: &str) -> String {
        let r = self.http.get(format!("{}{path}", self.url)).header("accept-language", lang).send().await.unwrap();
        assert_eq!(r.status(), 200, "{path}");
        r.text().await.unwrap()
    }
}

#[track_caller]
fn refused<T: std::fmt::Debug>(r: Result<T, ApiError>, status: u16, code: &str) {
    match r.unwrap_err() {
        ApiError::Status { status: s, body } => assert!(s == status && body.contains(code), "{s} {body}"),
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn a_name_is_there_once_per_folder() {
    let w = boot("unique").await;
    let a = w.folder("Offers", None).await.unwrap();
    // Folders: whatever the case, the Unicode form and the spaces around.
    refused(w.folder(" OFFERS ", None).await, 409, "name-taken");
    w.folder("Mu\u{308}ller", None).await.unwrap();
    refused(w.folder("M\u{fc}ller", None).await, 409, "name-taken");
    // Another folder is another place.
    let inner = w.folder("Offers", Some(a.id)).await.unwrap();

    // Uploads get a number instead: nobody is there to ask.
    assert_eq!(w.upload(Some(a.id), "offer.pdf").await.name, "offer.pdf");
    assert_eq!(w.upload(Some(a.id), "Offer.PDF").await.name, "Offer (2).PDF");
    assert_eq!(w.upload(Some(a.id), "offer.pdf").await.name, "offer (3).pdf");
    // Files and folders share the names.
    assert_eq!(w.upload(Some(a.id), "offers").await.name, "offers (2)");
    refused(w.folder("offer.pdf", Some(a.id)).await, 409, "name-taken");
    assert_eq!(w.upload(Some(inner.id), "offer.pdf").await.name, "offer.pdf");

    // Uploaded to a record only: in no folder, so no number.
    let deal = Target::new("crm", "deal", 4);
    for _ in 0..2 {
        assert_eq!(w.files.upload_attachment(&deal, "scan.pdf", b"scan".to_vec()).await.unwrap().name, "scan.pdf");
    }
}

#[tokio::test]
async fn at_the_same_time_only_one_gets_the_name() {
    let w = boot("race").await;
    let uploads = (0..12).map(|i| {
        let files = w.files.clone();
        tokio::spawn(async move { files.upload(None, "a.txt", vec![b'x'; i + 1]).await.unwrap().name })
    });
    let folders = (0..6).map(|_| {
        let files = w.files.clone();
        tokio::spawn(async move { files.create_folder(&CreateFolder { name: "Neu".into(), parent_id: None }).await.is_ok() })
    });
    let (uploads, folders): (Vec<_>, Vec<_>) = (uploads.collect(), folders.collect());
    let mut names = std::collections::HashSet::new();
    for u in uploads {
        names.insert(u.await.unwrap());
    }
    assert_eq!(names.len(), 12, "{names:?}");
    let mut made = 0;
    for f in folders {
        made += usize::from(f.await.unwrap());
    }
    assert_eq!(made, 1);
}

#[tokio::test]
async fn renaming_files_and_folders() {
    let w = boot("rename").await;
    let a = w.folder("Offers", None).await.unwrap();
    let f = w.upload(Some(a.id), "draft.txt").await;
    let other = w.upload(Some(a.id), "final.txt").await;

    let renamed = w.files.rename_file(f.id, " Offer 7.txt ").await.unwrap();
    assert_eq!((renamed.id, renamed.name.as_str(), renamed.version), (f.id, "Offer 7.txt", 1));
    // Only the case: that is its own name.
    assert_eq!(w.files.rename_file(f.id, "OFFER 7.txt").await.unwrap().name, "OFFER 7.txt");
    refused(w.files.rename_file(f.id, "Final.txt").await, 409, "name-taken");
    refused(w.files.rename_file(f.id, "a/b").await, 400, "name-invalid");
    refused(w.files.rename_file(9999, "x").await, 404, "");
    assert_eq!(w.files.get(f.id).await.unwrap().name, "OFFER 7.txt");
    // Search finds the new name, not the old one.
    let hits = |q: &str| {
        let (files, q) = (w.files.clone(), q.to_string());
        async move { files.search(&SearchParams { q, ..Default::default() }).await.unwrap().hits.len() }
    };
    assert_eq!((hits("offer 7").await, hits("draft").await), (1, 0));

    let b = w.folder("Contracts", None).await.unwrap();
    refused(w.files.rename_folder(b.id, "offers").await, 409, "name-taken");
    assert_eq!(w.files.rename_folder(b.id, "Agreements").await.unwrap().name, "Agreements");
    assert_eq!((hits("agreements").await, hits("contracts").await), (1, 0));

    // In the trash a file holds no name and can't be renamed.
    w.files.delete(other.id).await.unwrap();
    refused(w.files.rename_file(other.id, "x.txt").await, 404, "");
    assert_eq!(w.files.rename_file(f.id, "final.txt").await.unwrap().name, "final.txt");
    // Back from the trash it gets a number.
    assert_eq!(w.files.restore(other.id).await.unwrap().name, "final (2).txt");
}

#[tokio::test]
async fn moving_files_and_folders() {
    let w = boot("move").await;
    let a = w.folder("A", None).await.unwrap();
    let b = w.folder("B", Some(a.id)).await.unwrap();
    let c = w.folder("C", Some(b.id)).await.unwrap();
    let f = w.upload(Some(c.id), "inside.txt").await;

    for target in [a.id, b.id, c.id] {
        refused(w.files.move_folder(a.id, Some(target)).await, 409, "folder-into-itself");
    }
    refused(w.files.move_folder(b.id, Some(9999)).await, 404, "");
    refused(w.files.move_folder(9999, None).await, 404, "");

    // With everything in it.
    let moved = w.files.move_folder(b.id, None).await.unwrap();
    assert_eq!((moved.parent_id, moved.name.as_str()), (None, "B"));
    assert_eq!(w.list(None).await, ["A", "B"]);
    let inside = w.files.list(Some(c.id)).await.unwrap();
    assert_eq!(inside.ancestors.iter().map(|f| f.id).collect::<Vec<_>>(), [b.id]);
    assert_eq!(inside.files[0].id, f.id);
    // Where it already is: nothing to do.
    assert_eq!(w.files.move_folder(b.id, None).await.unwrap().parent_id, None);
    // Now the other way round is fine.
    assert_eq!(w.files.move_folder(a.id, Some(c.id)).await.unwrap().parent_id, Some(c.id));

    // Onto a name in use: refused, for folders and files alike.
    w.folder("a", None).await.unwrap();
    refused(w.files.move_folder(a.id, None).await, 409, "name-taken");
    w.upload(None, "INSIDE.txt").await;
    refused(w.files.move_file(f.id, None).await, 409, "name-taken");
    assert_eq!(w.files.get(f.id).await.unwrap().folder_id, Some(c.id));
    // The same for a file that was only on a record so far.
    let scan = w.files.upload_attachment(&Target::new("crm", "deal", 4), "inside.txt", b"scan".to_vec()).await.unwrap();
    refused(w.files.move_file(scan.id, Some(c.id)).await, 409, "name-taken");
    assert!(w.files.get(scan.id).await.unwrap().attachment_only);
}

/// Databases from before ADR 80 can hold a name twice.
#[tokio::test]
async fn names_from_before_get_a_number() {
    let w = boot("before").await;
    let a = w.folder("Offers", None).await.unwrap();
    let mut files = Vec::new();
    for i in 0..5 {
        files.push(w.upload(Some(a.id), &format!("{i}.pdf")).await.id);
    }
    let folder = w.folder("tmp", Some(a.id)).await.unwrap();
    let trashed = w.upload(Some(a.id), "gone.pdf").await;
    w.files.delete(trashed.id).await.unwrap();
    for (id, name) in files.iter().zip(["offer.pdf", "Offer.pdf", "offer (2).pdf", "offer.pdf", "notes"]) {
        sqlx::query("UPDATE files SET name = ? WHERE id = ?").bind(name).bind(id).execute(&w.state.pool).await.unwrap();
    }
    sqlx::query("UPDATE folders SET name = 'Notes' WHERE id = ?").bind(folder.id).execute(&w.state.pool).await.unwrap();
    sqlx::query("UPDATE files SET name = 'offer.pdf' WHERE id = ?").bind(trashed.id).execute(&w.state.pool).await.unwrap();

    assert_eq!(tiny_files::service::number_duplicates(&w.state).await.unwrap(), 3);
    let mut names = Vec::new();
    for id in files {
        names.push(w.files.get(id).await.unwrap().name);
    }
    // The oldest keeps its name, "offer (2).pdf" was never a duplicate,
    // and the folder goes before the file.
    assert_eq!(names, ["offer.pdf", "Offer (3).pdf", "offer (2).pdf", "offer (4).pdf", "notes (2)"]);
    assert_eq!(w.files.list(Some(a.id)).await.unwrap().folders[0].name, "Notes");
    assert_eq!(w.files.trash().await.unwrap()[0].file.name, "offer.pdf");
    assert_eq!(tiny_files::service::number_duplicates(&w.state).await.unwrap(), 0, "once is enough");
}

#[tokio::test]
async fn the_pages_say_what_happened() {
    let w = boot("web").await;
    let a = w.folder("Offers", None).await.unwrap();
    let b = w.folder("Archive", Some(a.id)).await.unwrap();
    let f = w.upload(Some(a.id), "offer.pdf").await;

    // An upload under a taken name: stored, and the page says how.
    let part = |name: &str| reqwest::multipart::Part::bytes(b"new".to_vec()).file_name(name.to_string());
    let form =
        reqwest::multipart::Form::new().text("folder_id", a.id.to_string()).part("file", part("offer.pdf")).part("file", part("other.pdf"));
    let r = w.http.post(format!("{}/upload", w.url)).multipart(form).send().await.unwrap();
    let to = r.headers()["location"].to_str().unwrap().to_string();
    assert!(to.starts_with(&format!("/f/{}?numbered=", a.id)) && !to.contains(','), "{to}");
    let en = w.page(&to, "en").await;
    assert!(en.contains("role=\"status\"") && en.contains("offer (2).pdf") && en.contains("nothing was replaced"), "{en}");
    let de = w.page(&to, "de").await;
    assert!(de.contains("„offer (2).pdf“ gespeichert") && de.contains("neue Version hoch"), "{de}");
    // Several at once are counted; ids of other folders are left out.
    let ids: Vec<String> = {
        let mut ids = Vec::new();
        for _ in 0..7 {
            ids.push(w.upload(Some(a.id), "many.txt").await.id.to_string());
        }
        ids
    };
    let en = w.page(&format!("/f/{}?numbered={}", a.id, ids.join(",")), "en").await;
    assert!(en.contains("7 of your uploads") && en.contains("and 2 more, and nothing"), "{en}");
    assert!(!w.page(&format!("/f/{}?numbered={},x", b.id, ids[0]), "en").await.contains("role=\"status\""));

    // Rename and move forms: back to the page, or the page with the reason.
    let (s, to, _) = w.form(&format!("/f/{}/rename", b.id), &[("name", "Old offers")]).await;
    assert_eq!((s, to), (303, format!("/f/{}", b.id)));
    let (s, _, page) = w.form(&format!("/f/{}/rename", b.id), &[("name", "Offer.pdf")]).await;
    assert!(s == 409 && page.contains("already in use"), "{s} {page}");
    let (s, _, page) = w.form(&format!("/f/{}/rename", b.id), &[("name", "..")]).await;
    assert!(s == 422 && page.contains("role=\"alert\""), "{s} {page}");
    let (s, _, page) = w.form("/folders", &[("name", "offers"), ("parent_id", "")]).await;
    assert!(s == 409 && page.contains("already in use"), "{s} {page}");
    let (s, _, page) = w.form(&format!("/f/{}/move", a.id), &[("folder_id", &b.id.to_string())]).await;
    assert!(s == 409 && page.contains("into itself"), "{s} {page}");
    let (s, _, page) = w.form(&format!("/files/{}/rename", f.id), &[("name", "MANY.txt")]).await;
    assert!(s == 409 && page.contains("already in use"), "{s} {page}");
    let (s, to, _) = w.form(&format!("/files/{}/rename", f.id), &[("name", "first.pdf")]).await;
    assert_eq!((s, to), (303, format!("/files/{}", f.id)));
    w.upload(None, "first.pdf").await;
    let (s, _, page) = w.form(&format!("/files/{}/move", f.id), &[("folder_id", "")]).await;
    assert!(s == 409 && page.contains("already in use"), "{s} {page}");

    // A folder's own menu doesn't offer itself or what is in it.
    let page = w.page(&format!("/f/{}", a.id), "en").await;
    assert!(page.contains(&format!("action=\"/f/{}/move\"", a.id)), "{page}");
    assert!(page.contains("<option value=\"\" selected>"), "at the top level now: {page}");
    assert!(!page.contains(&format!("<option value=\"{}\"", a.id)) && !page.contains(&format!("<option value=\"{}\"", b.id)), "{page}");
    let page = w.page(&format!("/f/{}", b.id), "en").await;
    assert!(page.contains(&format!("<option value=\"{}\" selected>", a.id)), "{page}");
    let (s, to, _) = w.form(&format!("/f/{}/move", b.id), &[("folder_id", "")]).await;
    assert_eq!((s, to), (303, format!("/f/{}", b.id)));

    // Restored under another name: the file's page says so.
    w.files.delete(f.id).await.unwrap();
    w.upload(Some(a.id), "first.pdf").await;
    let (s, to, _) = w.form(&format!("/trash/{}/restore", f.id), &[]).await;
    assert_eq!((s, to.clone()), (303, format!("/files/{0}?numbered={0}", f.id)));
    let page = w.page(&to, "en").await;
    assert!(page.contains("restored as &quot;first (2).pdf&quot;"), "{page}");
}
