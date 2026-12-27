//! Folder sync (ADR 84) over real HTTP, signed in through a real
//! tiny-auth: the calls rclone makes, and what must never happen to the
//! files behind them.

mod rclone;

use reqwest::{Method, Response, StatusCode};
use sha1::{Digest, Sha1};
use tiny_auth_client::AuthClient;
use tiny_files::{service, AppState, BlobStore, Limits};

const SECRET: &str = "test-stack-secret";

struct World {
    base: String,
    state: AppState,
    auth: tiny_auth::AppState,
    auth_url: String,
    blobs: std::path::PathBuf,
}

/// A person's device: what the sync client knows.
#[derive(Clone)]
struct Device {
    base: String,
    user: i64,
    password: String,
}

fn temp(tag: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("tiny-files-sync-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    let _ = std::fs::remove_file(&p);
    p
}

fn client(auth_url: &str) -> AuthClient {
    AuthClient::new(auth_url, "https://auth.example.test").with_stack_secret(SECRET).with_guests()
}

async fn boot(tag: &str) -> World {
    boot_with(tag, Limits::with_max_bytes(1_000_000)).await
}

async fn boot_with(tag: &str, limits: Limits) -> World {
    let pool =
        tiny_core::db::init_pool(&format!("sqlite:{}", temp(&format!("{tag}-auth.db")).display()), tiny_auth::migrator()).await.unwrap();
    let config = tiny_auth::AuthConfig {
        admin_email: None,
        public_url: "https://auth.example.test".into(),
        cookie_secure: false,
        cookie_domain: None,
        session_ttl_days: 30,
        token_ttl_minutes: 15,
        invite_ttl_hours: 72,
        stack_secret: Some(SECRET.into()),
        stack_secret_previous: None,
    };
    let (mailer, toolbar) = (tiny_auth::mailer::Mailer::dev(), tiny_ui::DevToolbar::disabled());
    let auth = tiny_auth::AppState { pool: pool.clone(), mailer: mailer.clone(), config: config.clone(), dev_toolbar: toolbar.clone() };
    let (addr, _) = tiny_auth::spawn_ephemeral(pool, mailer, config, toolbar).await.unwrap();
    let auth_url = format!("http://{addr}");

    let blobs = temp(&format!("{tag}-blobs"));
    let pool = tiny_core::db::init_pool(&format!("sqlite:{}", temp(&format!("{tag}.db")).display()), tiny_files::migrator()).await.unwrap();
    let state = AppState::new(pool, BlobStore::local(&blobs).unwrap(), limits);
    let (addr, _) = tiny_files::spawn_ephemeral_with_auth(state.clone(), client(&auth_url)).await.unwrap();
    World { base: format!("http://{addr}"), state, auth, auth_url, blobs }
}

impl World {
    async fn person(&self, email: &str, role: &str) -> tiny_auth_api::User {
        tiny_auth::db::create_user(&self.auth.pool, email, "", role).await.unwrap()
    }

    /// The whole sign-in as a program does it, with the person's click.
    async fn connect(&self, user: &tiny_auth_api::User) -> Device {
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let started = http.post(format!("{}/index.php/login/v2", self.base)).header("user-agent", "DriveCraft").send().await.unwrap();
        assert_eq!(started.status(), 200);
        let started: serde_json::Value = started.json().await.unwrap();
        let login = started["login"].as_str().unwrap();
        assert!(started["poll"]["endpoint"].as_str().unwrap().ends_with("/login/v2/poll"));
        let token = started["poll"]["token"].as_str().unwrap();
        let poll = || http.post(format!("{}/login/v2/poll", self.base)).form(&[("token", token)]).send();
        assert_eq!(poll().await.unwrap().status(), 404, "nobody has approved yet");

        let page = &login[login.find("/login/v2/flow/").unwrap()..];
        let to = http.get(format!("{}{page}", self.base)).send().await.unwrap();
        let to = to.headers()["location"].to_str().unwrap();
        let request = to.strip_prefix("https://auth.example.test/devices/approve?request=").expect("tiny-auth's page");
        tiny_auth::devices::approve(&self.auth, user, request, "Laptop").await.unwrap();

        let grant: serde_json::Value = poll().await.unwrap().json().await.unwrap();
        assert_eq!(grant["loginName"], user.email);
        assert_eq!(poll().await.unwrap().status(), 404, "given out once");
        let password = grant["appPassword"].as_str().unwrap().to_string();
        let me = http
            .get(format!("{}/ocs/v2.php/cloud/user?format=json", self.base))
            .basic_auth(&user.email, Some(&password))
            .send()
            .await
            .unwrap();
        let me: serde_json::Value = me.json().await.unwrap();
        assert_eq!(me["ocs"]["data"]["id"], user.id.to_string());
        Device { base: self.base.clone(), user: user.id, password }
    }

    async fn vera(&self) -> Device {
        self.connect(&self.person("vera@example.test", "member").await).await
    }

    /// `SELECT` one value from tiny-files' database.
    async fn one<T>(&self, sql: &'static str) -> T
    where
        (T,): for<'r> sqlx::FromRow<'r, sqlx::sqlite::SqliteRow>,
        T: Send + Unpin,
    {
        sqlx::query_scalar(sql).fetch_one(&self.state.pool).await.unwrap()
    }

    async fn run(&self, sql: &'static str) {
        sqlx::query(sql).execute(&self.state.pool).await.unwrap();
    }

    /// Live files as "path vN", folders as "path/", sorted.
    async fn tree(&self) -> Vec<String> {
        let folders: Vec<(i64, Option<i64>, String)> =
            sqlx::query_as("SELECT id, parent_id, name FROM folders WHERE deleted_at IS NULL").fetch_all(&self.state.pool).await.unwrap();
        let path = |mut at: Option<i64>| {
            let mut out = String::new();
            while let Some(f) = at.and_then(|id| folders.iter().find(|f| f.0 == id)) {
                out = format!("{}/{out}", f.2);
                at = f.1;
            }
            out
        };
        let files: Vec<(Option<i64>, String, i64)> = sqlx::query_as("SELECT folder_id, name, version FROM files WHERE deleted_at IS NULL")
            .fetch_all(&self.state.pool)
            .await
            .unwrap();
        let mut out: Vec<String> = files.iter().map(|(f, n, v)| format!("{}{n} v{v}", path(*f))).collect();
        out.extend(folders.iter().map(|f| path(Some(f.0))));
        out.sort();
        out
    }
}

fn sha1(content: &[u8]) -> String {
    format!("{:x}", Sha1::digest(content))
}

impl Device {
    fn call(&self, method: &str, path: &str) -> reqwest::RequestBuilder {
        reqwest::Client::new()
            .request(Method::from_bytes(method.as_bytes()).unwrap(), format!("{}/remote.php/dav/files/{}/{path}", self.base, self.user))
            .basic_auth("whoever", Some(&self.password))
    }

    fn upload_call(&self, method: &str, path: &str) -> reqwest::RequestBuilder {
        reqwest::Client::new()
            .request(Method::from_bytes(method.as_bytes()).unwrap(), format!("{}/remote.php/dav/uploads/{}/{path}", self.base, self.user))
            .basic_auth("whoever", Some(&self.password))
    }

    async fn status(&self, method: &str, path: &str) -> u16 {
        self.call(method, path).send().await.unwrap().status().as_u16()
    }

    async fn put(&self, path: &str, content: &str) -> u16 {
        let resp = self
            .call("PUT", path)
            .header("x-oc-mtime", "1700000000")
            .header("oc-checksum", format!("SHA1:{}", sha1(content.as_bytes())))
            .body(content.to_string())
            .send()
            .await
            .unwrap();
        resp.status().as_u16()
    }

    async fn list(&self, path: &str) -> Response {
        self.call("PROPFIND", path).header("depth", "1").send().await.unwrap()
    }

    async fn hrefs(&self, path: &str) -> Vec<String> {
        let resp = self.list(path).await;
        assert_eq!(resp.status(), 207);
        let xml = resp.text().await.unwrap();
        let prefix = format!("/remote.php/dav/files/{}/", self.user);
        xml.split("<d:href>").skip(1).map(|h| h.split('<').next().unwrap().strip_prefix(&prefix).unwrap().to_string()).collect()
    }

    async fn get(&self, path: &str) -> String {
        let resp = self.call("GET", path).send().await.unwrap();
        assert_eq!(resp.status(), 200, "{path}");
        resp.text().await.unwrap()
    }

    /// A folder renamed on the computer, as the client carries it out: a
    /// new folder, every file again, then every old file, then the folder.
    async fn rename_folder(&self, from: &str, to: &str, files: &[(&str, &str)]) {
        assert_eq!(self.status("MKCOL", to).await, 201);
        for (name, content) in files {
            assert_eq!(self.put(&format!("{to}/{name}"), content).await, 201);
        }
        for (name, _) in files {
            assert_eq!(self.status("DELETE", &format!("{from}/{name}")).await, 204);
        }
        assert_eq!(self.status("DELETE", from).await, 204);
    }
}

// ---- Step 3: signing in and reading ----

#[tokio::test]
async fn a_device_password_and_nothing_else_opens_the_files() {
    let w = boot("doors").await;
    let user = w.person("vera@example.test", "member").await;
    let d = w.connect(&user).await;
    assert_eq!(d.list("").await.status(), 207);

    let bare = reqwest::Client::new();
    let url = format!("{}/remote.php/dav/files/{}/", w.base, d.user);
    let propfind = || bare.request(Method::from_bytes(b"PROPFIND").unwrap(), &url).header("depth", "1");
    let none = propfind().send().await.unwrap();
    assert_eq!(none.status(), 401);
    assert!(none.headers()["www-authenticate"].to_str().unwrap().starts_with("Basic"));
    // A session, as cookie, bearer or password, is not a device password.
    let mail =
        tiny_auth::service::request_link(&w.auth, &user.email, None, "login", "", tiny_core::i18n::Locale::En).await.unwrap().unwrap();
    let token = mail.body.split("token=").nth(1).unwrap().split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap().to_string();
    let input = tiny_auth_api::RedeemInput { token: Some(token), email: None, code: None };
    let session = tiny_auth::service::redeem(&w.auth, &input).await.unwrap().token;
    assert_eq!(propfind().header("cookie", format!("tiny_session={session}")).send().await.unwrap().status(), 401);
    assert_eq!(propfind().bearer_auth(&session).send().await.unwrap().status(), 401);
    assert_eq!(propfind().basic_auth("vera", Some(&session)).send().await.unwrap().status(), 401);
    assert_eq!(propfind().bearer_auth(SECRET).send().await.unwrap().status(), 401);
    // And a device password opens nothing else.
    for (path, open) in [("/api/v1/files/1/content", false), ("/api/v1/health", true)] {
        for auth in [
            bare.get(format!("{}{path}", w.base)).bearer_auth(&d.password),
            bare.get(format!("{}{path}", w.base)).basic_auth("vera", Some(&d.password)),
        ] {
            assert_eq!(auth.send().await.unwrap().status() == 200, open, "{path}");
        }
    }
    // Somebody else's address, with your own password.
    let other = Device { user: d.user + 1, ..d.clone() };
    assert_eq!(other.list("").await.status(), 404);
    assert_eq!(other.put("x.txt", "x").await, 404);
    assert_eq!(other.upload_call("MKCOL", "u1").send().await.unwrap().status(), 404);

    // The person becomes a guest, or the device is removed. (A new app
    // process: this one remembers for a minute.)
    let fresh = || async {
        let (addr, _) = tiny_files::spawn_ephemeral_with_auth(w.state.clone(), client(&w.auth_url)).await.unwrap();
        Device { base: format!("http://{addr}"), ..d.clone() }
    };
    tiny_auth::db::set_user_role(&w.auth.pool, user.id, "guest").await.unwrap();
    assert_eq!(fresh().await.list("").await.status(), 403);
    tiny_auth::db::set_user_role(&w.auth.pool, user.id, "member").await.unwrap();
    let id = tiny_auth::devices::list(&w.auth.pool, user.id).await.unwrap()[0].id;
    tiny_auth::devices::remove(&w.auth, &user, id).await.unwrap();
    assert_eq!(fresh().await.list("").await.status(), 401);
}

#[tokio::test]
async fn sign_in_that_cannot_be_checked_is_not_a_no() {
    let w = boot("no-auth").await;
    let password = "a".repeat(64);
    for auth in [AuthClient::new("http://127.0.0.1:9", "x").with_stack_secret(SECRET), AuthClient::disabled(), AuthClient::closed()] {
        let (addr, _) = tiny_files::spawn_ephemeral_with_auth(w.state.clone(), auth).await.unwrap();
        let d = Device { base: format!("http://{addr}"), user: 1, password: password.clone() };
        assert_eq!(d.list("").await.status(), 503);
        let start = reqwest::Client::new().post(format!("http://{addr}/index.php/login/v2")).send().await.unwrap();
        assert_eq!(start.status(), 503);
    }
}

#[tokio::test]
async fn listing_and_downloading() {
    let w = boot("read").await;
    let d = w.vera().await;
    assert_eq!(d.status("MKCOL", "Offers%202027").await, 201);
    assert_eq!(d.put("Offers%202027/M%C3%BCller%20%26%20Co.txt", "0123456789").await, 201);
    assert_eq!(d.put("top.txt", "top").await, 201);

    assert_eq!(d.hrefs("").await, ["", "Offers%202027/", "top.txt"]);
    assert_eq!(d.hrefs("Offers%202027").await, ["Offers%202027/", "Offers%202027/M%C3%BCller%20%26%20Co.txt"]);
    let xml = d.list("Offers%202027/").await.text().await.unwrap();
    assert!(xml.contains("<d:getcontentlength>10</d:getcontentlength>"), "{xml}");
    assert!(xml.contains("<d:getlastmodified>Tue, 14 Nov 2023 22:13:20 GMT</d:getlastmodified>"), "{xml}");
    assert!(xml.contains(&format!("SHA1:{}", sha1(b"0123456789"))) && xml.contains("M\u{fc}ller &amp; Co.txt"));

    // A file by itself, and the storage left, which rclone asks for.
    let one = d.call("PROPFIND", "top.txt").header("depth", "0").send().await.unwrap().text().await.unwrap();
    assert_eq!(one.matches("<d:response>").count(), 1);
    let about = d.call("PROPFIND", "").header("depth", "0").send().await.unwrap().text().await.unwrap();
    assert!(about.contains("<d:quota-used-bytes>13</d:quota-used-bytes>"), "{about}");
    // The whole tree at once is not on offer, and nothing is a 404.
    assert_eq!(d.call("PROPFIND", "").header("depth", "infinity").send().await.unwrap().status(), 403);
    assert_eq!(d.call("PROPFIND", "").send().await.unwrap().status(), 403);
    assert_eq!(d.list("nothing").await.status(), 404);

    assert_eq!(d.get("top.txt").await, "top");
    let path = "Offers%202027/Mu%CC%88ller%20%26%20Co.txt";
    assert_eq!(d.get(path).await, "0123456789", "macOS writes the same name differently");
    let part = d.call("GET", path).header("range", "bytes=2-4").send().await.unwrap();
    assert_eq!((part.status().as_u16(), part.headers()["content-range"].to_str().unwrap()), (206, "bytes 2-4/10"));
    assert_eq!(part.text().await.unwrap(), "234");
    assert_eq!(d.call("GET", path).header("range", "bytes=10-").send().await.unwrap().status(), 416);
    let head = d.call("HEAD", path).send().await.unwrap();
    assert_eq!((head.status().as_u16(), head.headers()["content-length"].to_str().unwrap()), (200, "10"));
    assert_eq!(d.status("GET", "").await, 405);
    assert_eq!(d.status("GET", "nothing.txt").await, 404);
    assert_eq!(d.status("LOCK", "top.txt").await, 405);
    let hash = d.call("PATCH", "top.txt").header("x-recalculate-hash", "sha1").send().await.unwrap();
    assert_eq!((hash.status().as_u16(), hash.headers()["oc-checksum"].to_str().unwrap()), (204, format!("SHA1:{}", sha1(b"top")).as_str()));
    // From before SHA-1 was kept: computed when asked for.
    w.run("UPDATE file_versions SET sha1 = NULL").await;
    assert!(!d.list("").await.text().await.unwrap().contains("SHA1:"));
    let hash = d.call("PATCH", "top.txt").header("x-recalculate-hash", "sha1").send().await.unwrap();
    assert_eq!(hash.headers()["oc-checksum"].to_str().unwrap(), format!("SHA1:{}", sha1(b"top")));
}

/// The most dangerous mistake here: a client takes a list with something
/// missing for a deletion, and deletes the files on the computer.
#[tokio::test]
async fn an_error_is_never_a_shorter_list() {
    let w = boot("errors").await;
    let d = w.vera().await;
    d.status("MKCOL", "a").await;
    d.put("a/x.txt", "x").await;
    let broken = [
        ("ALTER TABLE files RENAME COLUMN size TO size_gone", "ALTER TABLE files RENAME COLUMN size_gone TO size"),
        ("ALTER TABLE file_versions RENAME TO versions_gone", "ALTER TABLE versions_gone RENAME TO file_versions"),
        ("ALTER TABLE folder_groups RENAME TO groups_gone", "ALTER TABLE groups_gone RENAME TO folder_groups"),
        ("UPDATE file_versions SET modified_at = 'nonsense'", "UPDATE file_versions SET modified_at = NULL"),
    ];
    for (break_it, mend_it) in broken {
        w.run(break_it).await;
        for path in ["a", "a/x.txt"] {
            assert_eq!(d.list(path).await.status(), 500, "{path} after {break_it}");
        }
        w.run(mend_it).await;
        assert_eq!(d.hrefs("a").await, ["a/", "a/x.txt"]);
    }
    std::fs::remove_dir_all(&w.blobs).unwrap();
    assert_eq!(d.status("GET", "a/x.txt").await, 500, "an unreadable content is an error, too");
    assert_eq!(d.hrefs("a").await, ["a/", "a/x.txt"]);
}

#[tokio::test]
async fn folders_of_other_groups_stay_out_of_sight() {
    let w = boot("access").await;
    let d = w.vera().await;
    d.status("MKCOL", "HR").await;
    d.put("HR/pay.txt", "secret").await;
    w.run("INSERT INTO folder_groups (folder_id, group_id) SELECT id, 77 FROM folders").await;
    assert_eq!(d.hrefs("").await, [""]);
    for (method, path) in [("GET", "HR/pay.txt"), ("DELETE", "HR/pay.txt"), ("DELETE", "HR"), ("DELETE", "hr"), ("PROPPATCH", "HR/pay.txt")]
    {
        let resp = d.call(method, path).body("<lastmodified>1</lastmodified>").send().await.unwrap();
        assert_eq!(resp.status(), 404, "{method} {path}");
    }
    assert_eq!(d.put("HR/new.txt", "x").await, 409);
    // The name is in use, which is all that can be learned.
    assert_eq!(d.status("MKCOL", "hr").await, 409);
    assert_eq!(d.put("HR", "x").await, 409);
    let to = |p: &str| format!("{}/remote.php/dav/files/{}/{p}", w.base, d.user);
    d.put("mine.txt", "mine").await;
    for (method, target) in [("MOVE", "HR/mine.txt"), ("COPY", "HR/mine.txt"), ("MOVE", "HR")] {
        assert_eq!(d.call(method, "mine.txt").header("destination", to(target)).send().await.unwrap().status(), 409, "{method} {target}");
    }
    assert_eq!(w.tree().await, ["HR/", "HR/pay.txt v1", "mine.txt v1"]);
    // A folder that holds a hidden one is not deleted.
    d.status("MKCOL", "Team").await;
    w.run("UPDATE folders SET parent_id = (SELECT id FROM folders WHERE name = 'Team') WHERE name = 'HR'").await;
    assert_eq!(d.status("DELETE", "Team").await, 403);
    assert_eq!(w.tree().await.len(), 4);
}

// ---- Step 4: writing ----

#[tokio::test]
async fn an_upload_adds_a_file_or_a_version() {
    let w = boot("put").await;
    let d = w.vera().await;
    assert_eq!(d.put("plan.txt", "one").await, 201);
    assert_eq!(d.put("plan.txt", "two").await, 204);
    assert_eq!(d.get("plan.txt").await, "two");
    // The same again makes no version; its time counts (S12).
    let again = d.call("PUT", "plan.txt").header("x-oc-mtime", "1700000060").body("two").send().await.unwrap();
    assert_eq!((again.status().as_u16(), again.headers()["x-oc-mtime"].to_str().unwrap()), (204, "accepted"));
    assert_eq!(w.tree().await, ["plan.txt v2"]);
    assert!(d.list("").await.text().await.unwrap().contains("Tue, 14 Nov 2023 22:14:20 GMT"));
    let by: String = w.one("SELECT uploaded_by FROM files").await;
    assert_eq!(by, "vera@example.test");

    let patch = r#"<D:propertyupdate xmlns:D="DAV:"><D:set><D:prop><lastmodified xmlns="DAV:">1700000120</lastmodified></D:prop></D:set></D:propertyupdate>"#;
    assert_eq!(d.call("PROPPATCH", "plan.txt").body(patch).send().await.unwrap().status(), 207);
    assert!(d.list("").await.text().await.unwrap().contains("Tue, 14 Nov 2023 22:15:20 GMT"));

    // What can't be there.
    assert_eq!(d.put("nowhere/x.txt", "x").await, 409);
    assert_eq!(d.put("plan.txt/x.txt", "x").await, 409);
    assert_eq!(d.put("", "x").await, 403);
    for bad in ["a%5Cb.txt", "%20x.txt", "x%0A.txt", ".."] {
        let resp = d.call("PUT", bad).body("x").send().await.unwrap();
        assert!(resp.status().is_client_error(), "{bad}");
    }
    assert_eq!(d.put(&"x".repeat(201), "x").await, 400);
    d.status("MKCOL", "docs").await;
    assert_eq!(d.put("docs", "x").await, 409);
    assert_eq!(d.status("MKCOL", "docs").await, 405);
    assert_eq!(d.status("MKCOL", "").await, 405);
    assert_eq!(d.status("MKCOL", "a/b").await, 409);
    assert_eq!(d.status("DELETE", "").await, 403);
    assert_eq!(w.tree().await, ["docs/", "plan.txt v2"]);
}

/// rclone deletes the path of an upload that failed (S10).
#[tokio::test]
async fn a_failed_upload_never_costs_the_file_that_was_there() {
    let w = boot("failed").await;
    let d = w.vera().await;
    d.put("plan.txt", "one").await;
    let fails: [(&str, u16, reqwest::RequestBuilder); 3] = [
        ("wrong checksum", 400, d.call("PUT", "plan.txt").header("oc-checksum", format!("SHA1:{}", sha1(b"other"))).body("two")),
        ("too large", 413, d.call("PUT", "plan.txt").body(vec![b'x'; 1_000_001])),
        ("too large, length unknown", 413, {
            let chunks = futures::stream::iter((0..11).map(|_| Ok::<_, std::io::Error>(vec![b'x'; 100_000])));
            d.call("PUT", "plan.txt").body(reqwest::Body::wrap_stream(chunks))
        }),
    ];
    for (what, status, request) in fails {
        assert_eq!(request.send().await.unwrap().status(), status, "{what}");
        assert_eq!(d.status("DELETE", "plan.txt").await, 204, "{what}");
        assert_eq!(d.get("plan.txt").await, "one", "{what}");
    }
    // The connection breaks: half of what was announced arrives.
    {
        use tokio::io::AsyncWriteExt;
        let mut raw = tokio::net::TcpStream::connect(w.base.strip_prefix("http://").unwrap()).await.unwrap();
        let auth = d.call("GET", "").build().unwrap().headers()["authorization"].to_str().unwrap().to_string();
        let head = format!(
            "PUT /remote.php/dav/files/{}/plan.txt HTTP/1.1\r\nhost: x\r\nauthorization: {auth}\r\ncontent-length: 1000\r\n\r\nhalf",
            d.user
        );
        raw.write_all(head.as_bytes()).await.unwrap();
        raw.flush().await.unwrap();
        while w.one::<i64>("SELECT COUNT(*) FROM sync_uploads").await == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }
    assert_eq!(d.status("DELETE", "plan.txt").await, 204);
    assert_eq!(d.get("plan.txt").await, "one");
    assert_eq!(w.tree().await, ["plan.txt v1"]);
    // Only once, and not after an upload that went well.
    d.put("plan.txt", "two").await;
    assert_eq!(d.status("DELETE", "plan.txt").await, 204);
    assert_eq!(w.tree().await, Vec::<String>::new());
    // Nor much later: then it is meant.
    d.put("late.txt", "late").await;
    d.call("PUT", "late.txt").header("oc-checksum", "SHA1:00").body("x").send().await.unwrap();
    w.run("UPDATE sync_uploads SET failed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 minutes')").await;
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    w.run("UPDATE sync_uploads SET failed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 minutes')").await;
    assert_eq!(d.status("DELETE", "late.txt").await, 204);
    assert_eq!(w.tree().await, Vec::<String>::new());
}

#[tokio::test]
async fn the_quota_holds_for_uploads_and_their_parts() {
    let w = boot_with("quota", Limits { quota_bytes: Some(1000), ..Limits::with_max_bytes(800) }).await;
    let d = w.vera().await;
    assert_eq!(d.put("a.bin", &"a".repeat(700)).await, 201);
    assert_eq!(d.put("b.bin", &"b".repeat(700)).await, 507);
    assert_eq!(d.status("DELETE", "b.bin").await, 204);
    // Known content costs nothing.
    assert_eq!(d.put("a-again.bin", &"a".repeat(700)).await, 201);
    d.upload_call("MKCOL", "u").send().await.unwrap();
    let part = |at: usize, len: usize| d.upload_call("PUT", &format!("u/{at:015}-{:015}", at + len)).body(vec![b'p'; len]).send();
    assert_eq!(part(0, 200).await.unwrap().status(), 201);
    assert_eq!(part(200, 200).await.unwrap().status(), 507, "700 stored and 200 waiting");
    assert_eq!(part(0, 250).await.unwrap().status(), 507, "the part it replaces still counts");
    assert_eq!(part(200, 900).await.unwrap().status(), 413);
}

#[tokio::test]
async fn a_rename_keeps_the_file() {
    let w = boot("rename").await;
    let d = w.vera().await;
    d.put("offer.txt", "one").await;
    d.put("offer.txt", "two").await;
    w.run("INSERT INTO attachments (app, kind, record_id, file_id, attached_by) VALUES ('crm', 'deal', 5, 1, 'x')").await;
    d.status("MKCOL", "Sent").await;
    // Uploaded under the new name, then the old one deleted (S9).
    assert_eq!(d.put("Sent/offer-final.txt", "two").await, 201);
    assert_eq!(d.status("DELETE", "offer.txt").await, 204);
    assert_eq!(w.tree().await, ["Sent/", "Sent/offer-final.txt v2"]);
    assert_eq!(w.one::<i64>("SELECT id FROM files").await, 1, "the same file, with its versions and attachments");
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM attachments WHERE file_id = 1").await, 1);
    assert_eq!(d.get("Sent/offer-final.txt").await, "two");

    // Not a rename: the copy is attached somewhere, was uploaded by
    // another device, or long ago. Then the old one goes to the trash.
    let other = w.connect(&w.person("omar@example.test", "member").await).await;
    for (n, by, change) in [
        (1, &d, "INSERT INTO attachments (app, kind, record_id, file_id, attached_by) SELECT 'crm', 'deal', 6, MAX(id), 'x' FROM files"),
        (2, &other, "SELECT 1"),
        (3, &d, "UPDATE files SET created_at = '2026-01-01T00:00:00.000Z'"),
    ] {
        let (old, new, content) = (format!("old{n}.txt"), format!("new{n}.txt"), format!("content {n}"));
        d.put(&old, &content).await;
        by.put(&new, &content).await;
        w.run(change).await;
        d.status("DELETE", &old).await;
        assert!(w.tree().await.contains(&format!("{new} v1")));
        assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM files WHERE deleted_at IS NOT NULL").await, n, "case {n}");
    }
}

/// A locked file (ADR 86) in a synced folder: a clear no instead of an
/// error of ours, and nothing half done.
#[tokio::test]
async fn a_locked_file_can_only_be_renamed() {
    let w = boot("locked").await;
    let d = w.vera().await;
    d.status("MKCOL", "Receipts").await;
    d.put("Receipts/invoice.txt", "one").await;
    w.run("INSERT INTO attachments (app, kind, record_id, file_id, attached_by, locked_at) VALUES ('books', 'receipt', 7, 1, 'x', '2026-12-27T10:00:00.000Z')")
        .await;
    assert_eq!(d.put("Receipts/invoice.txt", "two").await, 409);
    // The client clears away its failed upload, which must not count.
    assert_eq!(d.status("DELETE", "Receipts/invoice.txt").await, 204);
    assert_eq!(d.status("DELETE", "Receipts/invoice.txt").await, 409);
    assert_eq!(d.status("DELETE", "Receipts").await, 409);
    let to = |path: &str| format!("/remote.php/dav/files/{}/{path}", d.user);
    let relocate = |from: &'static str, path: &str| d.call("MOVE", from).header("destination", to(path)).send();
    assert_eq!(relocate("Receipts/invoice.txt", "invoice.txt").await.unwrap().status(), 409);
    assert_eq!(w.tree().await, ["Receipts/", "Receipts/invoice.txt v1"]);
    assert_eq!(d.get("Receipts/invoice.txt").await, "one");

    assert_eq!(relocate("Receipts/invoice.txt", "Receipts/2027-01 invoice.txt").await.unwrap().status(), 201);
    // The same as a new upload and a delete.
    assert_eq!(d.put("Receipts/renamed.txt", "one").await, 201);
    assert_eq!(d.status("DELETE", "Receipts/2027-01%20invoice.txt").await, 204);
    assert_eq!(w.tree().await, ["Receipts/", "Receipts/renamed.txt v1"]);
    assert_eq!(w.one::<i64>("SELECT id FROM files").await, 1);
}

#[tokio::test]
async fn upper_and_lower_case() {
    let w = boot("case").await;
    let d = w.vera().await;
    d.status("MKCOL", "docs").await;
    d.put("docs/plan.txt", "one").await;
    // The same content under the new spelling renames (S11); the delete
    // of the old spelling that follows is done already.
    assert_eq!(d.put("docs/Plan.txt", "one").await, 204);
    assert_eq!(d.status("DELETE", "docs/plan.txt").await, 204);
    assert_eq!(w.tree().await, ["docs/", "docs/Plan.txt v1"]);
    // Another content is another file, and there is no room for it.
    assert_eq!(d.put("docs/PLAN.txt", "other").await, 409);
    assert_eq!(d.status("DELETE", "docs/PLAN.txt").await, 204);
    assert_eq!(d.get("docs/Plan.txt").await, "one");
    assert_eq!(d.status("DELETE", "docs/never.txt").await, 404);
    // A folder: made again, its files again, the old ones deleted.
    assert_eq!(d.status("MKCOL", "Docs").await, 201);
    assert_eq!(d.put("Docs/Plan.txt", "one").await, 204);
    assert_eq!(d.status("DELETE", "docs/Plan.txt").await, 204);
    assert_eq!(d.status("DELETE", "docs").await, 204);
    assert_eq!(w.tree().await, ["Docs/", "Docs/Plan.txt v1"]);
    assert_eq!(d.put("DOCS", "x").await, 409);
    d.put("file", "x").await;
    assert_eq!(d.status("MKCOL", "File").await, 409);
}

#[tokio::test]
async fn a_renamed_folder_stays_the_same_folder() {
    let w = boot("rename-folder").await;
    let d = w.vera().await;
    d.status("MKCOL", "HR").await;
    d.status("MKCOL", "HR/2027").await;
    for p in ["HR/pay.txt", "HR/2027/plan.txt"] {
        d.put(p, p).await;
    }
    // Empty files all have the same content.
    d.put("HR/empty.txt", "").await;
    d.put("HR/2027/empty.txt", "").await;
    d.put("HR/gone.txt", "deleted before").await;
    d.status("DELETE", "HR/gone.txt").await;
    let groups = w.one::<i64>("SELECT COALESCE(MAX(id), 0) FROM folders").await;
    assert_eq!(groups, 2);
    // Only a group of theirs may see it: that must survive the renaming.
    w.run("UPDATE folders SET created_at = '2026-01-01T00:00:00.000Z'").await;
    let admin = w.connect(&w.person("admin@example.test", "admin").await).await;
    w.run("INSERT INTO folder_groups (folder_id, group_id) VALUES (1, 77)").await;
    assert_eq!(d.hrefs("").await, [""]);

    assert_eq!(admin.status("MKCOL", "Staff").await, 201);
    assert_eq!(admin.status("MKCOL", "Staff/2027").await, 201);
    let files = [("2027/empty.txt", ""), ("2027/plan.txt", "HR/2027/plan.txt"), ("empty.txt", ""), ("pay.txt", "HR/pay.txt")];
    for (name, content) in files {
        assert_eq!(admin.put(&format!("Staff/{name}"), content).await, 201);
    }
    for (name, _) in files {
        assert_eq!(admin.status("DELETE", &format!("HR/{name}")).await, 204);
    }
    assert_eq!(admin.status("DELETE", "HR/2027").await, 204);
    assert_eq!(admin.status("DELETE", "HR").await, 204);
    assert_eq!(
        w.tree().await,
        ["Staff/", "Staff/2027/", "Staff/2027/empty.txt v1", "Staff/2027/plan.txt v1", "Staff/empty.txt v1", "Staff/pay.txt v1"]
    );
    let ids: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM folders ORDER BY id").fetch_all(&w.state.pool).await.unwrap();
    assert_eq!(ids, [(1, "Staff".to_string()), (2, "2027".to_string())], "the folders themselves, with their numbers");
    assert_eq!(d.hrefs("").await, [""], "still for the same people only");
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM files WHERE deleted_at IS NOT NULL").await, 1, "only what was deleted before");
    // And once more, right away.
    admin.rename_folder("Staff/2027", "Staff/Next", &[("empty.txt", ""), ("plan.txt", "HR/2027/plan.txt")]).await;
    assert!(w.tree().await.contains(&"Staff/Next/plan.txt v1".to_string()));
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM folders").await, 2);
}

#[tokio::test]
async fn a_folder_deleted_file_by_file_is_one_thing_in_the_trash() {
    let w = boot("trash").await;
    let d = w.vera().await;
    for f in ["a", "a/b", "a/b/c"] {
        d.status("MKCOL", f).await;
    }
    for f in ["a/1.txt", "a/b/2.txt", "a/b/c/3.txt", "a/old.txt"] {
        d.put(f, f).await;
    }
    // Deleted on the web before: not part of it.
    service::trash(&w.state, 4, "vera@example.test").await.unwrap();
    for f in ["a/b/c/3.txt", "a/b/2.txt", "a/1.txt", "a/b/c", "a/b", "a"] {
        assert_eq!(d.status("DELETE", f).await, 204, "{f}");
    }
    assert_eq!(w.tree().await, Vec::<String>::new());
    let folders = tiny_files::db::trashed_folders(&w.state.pool, 30, |_| true).await.unwrap();
    assert_eq!(folders.iter().map(|t| (t.folder.name.as_str(), t.files)).collect::<Vec<_>>(), [("a", 3)]);
    let files = tiny_files::db::trashed(&w.state.pool, 30).await.unwrap();
    assert_eq!(files.iter().map(|t| t.file.name.as_str()).collect::<Vec<_>>(), ["old.txt"]);
    tiny_files::db::restore_folder(&w.state.pool, folders[0].folder.id).await.unwrap();
    assert_eq!(w.tree().await, ["a/", "a/1.txt v1", "a/b/", "a/b/2.txt v1", "a/b/c/", "a/b/c/3.txt v1"]);
    // All at once works as well.
    assert_eq!(d.status("DELETE", "a").await, 204);
    assert_eq!(tiny_files::db::trashed_folders(&w.state.pool, 30, |_| true).await.unwrap()[0].files, 3);
}

#[tokio::test]
async fn moving_and_copying() {
    let w = boot("move").await;
    let d = w.vera().await;
    let to = |p: &str| format!("{}/remote.php/dav/files/{}/{p}", w.base, d.user);
    d.status("MKCOL", "a").await;
    d.status("MKCOL", "a/b").await;
    d.put("a/x.txt", "x").await;
    d.put("y.txt", "y").await;
    let go = |method: &'static str, from: &'static str, target: String, overwrite: &'static str| {
        let call = d.call(method, from).header("destination", target).header("overwrite", overwrite);
        async move { call.send().await.unwrap().status().as_u16() }
    };
    assert_eq!(go("MOVE", "a/x.txt", to("a/b/X.txt"), "T").await, 201);
    assert_eq!(go("MOVE", "a/b/X.txt", to("a/b/x.txt"), "T").await, 201, "only upper and lower case");
    assert_eq!(go("MOVE", "a/b/x.txt", to("y.txt"), "F").await, 412);
    assert_eq!(go("MOVE", "a", to("a/b/a"), "T").await, 409);
    assert_eq!(go("MOVE", "a", to(""), "T").await, 403);
    assert_eq!(go("MOVE", "a/b", to("a"), "T").await, 409, "it would replace the folder it is in");
    assert_eq!(go("MOVE", "nothing", to("z"), "T").await, 404);
    assert_eq!(go("MOVE", "y.txt", format!("{}/remote.php/dav/files/999/y.txt", w.base), "T").await, 502);
    assert_eq!(go("MOVE", "y.txt", "https://elsewhere.example.test/y.txt".into(), "T").await, 502);
    assert_eq!(go("COPY", "y.txt", to("a/copy.txt"), "T").await, 201);
    assert_eq!(go("COPY", "a", to("c"), "T").await, 501);
    assert_eq!(go("COPY", "y.txt", to("a/b/x.txt"), "F").await, 412);
    assert_eq!(go("COPY", "y.txt", to("a/b/x.txt"), "T").await, 204);
    assert_eq!(w.tree().await, ["a/", "a/b/", "a/b/x.txt v2", "a/copy.txt v1", "y.txt v1"]);
    // Replacing puts what was there into the trash.
    assert_eq!(go("MOVE", "a/b/x.txt", to("y.txt"), "T").await, 204);
    assert_eq!(go("MOVE", "a", to("moved%20here"), "T").await, 201);
    assert_eq!(w.tree().await, ["moved here/", "moved here/b/", "moved here/copy.txt v1", "y.txt v2"]);
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM files WHERE deleted_at IS NOT NULL").await, 1);
}

#[tokio::test]
async fn a_large_file_in_parts() {
    let w = boot("parts").await;
    let d = w.vera().await;
    let content: Vec<u8> = (0..600_000u32).map(|n| (n % 251) as u8).collect();
    let dest = |p: &str| format!("{}/remote.php/dav/files/{}/{p}", w.base, d.user);
    let send = |upload: &'static str, parts: Vec<(usize, usize)>| {
        let (d, content) = (d.clone(), content.clone());
        async move {
            // rclone clears the place first.
            let old = d.upload_call("DELETE", upload).send().await.unwrap().status().as_u16();
            assert!(old == 204 || old == 404);
            assert_eq!(d.upload_call("MKCOL", upload).send().await.unwrap().status(), 201);
            for (from, to) in parts {
                let resp =
                    d.upload_call("PUT", &format!("{upload}/{from:015}-{to:015}")).body(content[from..to].to_vec()).send().await.unwrap();
                assert_eq!(resp.status(), 201);
            }
        }
    };
    let finish = |upload: &'static str, to: &'static str, sum: String| {
        d.upload_call("MOVE", &format!("{upload}/.file"))
            .header("destination", dest(to))
            .header("x-oc-mtime", "1700000000")
            .header("oc-checksum", format!("SHA1:{sum}"))
            .send()
    };
    // Out of order, and one part twice.
    send("u1", vec![(250_000, 500_000), (0, 250_000), (500_000, 600_000), (0, 250_000)]).await;
    assert_eq!(finish("u1", "big.bin", sha1(&content)).await.unwrap().status(), 201);
    let back = d.call("GET", "big.bin").send().await.unwrap().bytes().await.unwrap();
    assert_eq!(back, content);
    assert_eq!(d.upload_call("DELETE", "u1").send().await.unwrap().status(), 404, "nothing is left of it");

    // Broken ones leave the file alone, also when it is deleted after.
    send("u2", vec![(0, 250_000), (500_000, 600_000)]).await;
    assert_eq!(finish("u2", "big.bin", sha1(&content)).await.unwrap().status(), 400, "a part is missing");
    send("u3", vec![(0, 250_000)]).await;
    assert_eq!(finish("u3", "big.bin", sha1(&content)).await.unwrap().status(), 400, "the last part is missing");
    assert_eq!(finish("nothing", "big.bin", sha1(&content)).await.unwrap().status(), 404);
    assert_eq!(d.status("DELETE", "big.bin").await, 204);
    assert_eq!(w.tree().await, ["big.bin v1"]);

    // Another device can't reach them, and a day later they are gone.
    let other = w.connect(&w.person("omar@example.test", "member").await).await;
    assert_eq!(other.upload_call("PUT", "u3/0-1").body("x").send().await.unwrap().status(), 404);
    assert_eq!(d.upload_call("MKCOL", "..%2F..%2Fx").send().await.unwrap().status(), 201, "a name is only a name");
    assert_eq!(d.upload_call("PUT", "u3/..%2Fx").body("x").send().await.unwrap().status(), StatusCode::BAD_REQUEST);
    d.upload_call("DELETE", "..%2F..%2Fx").send().await.unwrap();
    let hour = std::time::Duration::from_secs(3600);
    assert_eq!(tiny_files::sync::clean_up_parts(&w.state, std::time::SystemTime::now() - hour).await.unwrap(), 0);
    assert_eq!(tiny_files::sync::clean_up_parts(&w.state, std::time::SystemTime::now() + hour).await.unwrap(), 2);
    assert_eq!(d.upload_call("DELETE", "u2").send().await.unwrap().status(), 404);
}

/// Many calls at once: the client sends several files at a time.
#[tokio::test(flavor = "multi_thread")]
async fn several_calls_at_once() {
    let w = boot("parallel").await;
    let d = w.vera().await;
    d.status("MKCOL", "a").await;
    let puts = (0..24).map(|n| {
        let d = d.clone();
        async move { d.put(&format!("a/{n}.txt"), &format!("content {}", n % 5)).await }
    });
    assert!(futures::future::join_all(puts).await.iter().all(|s| *s == 201));
    let same = (0..8).map(|n| {
        let d = d.clone();
        async move { d.put("a/same.txt", &format!("same {n}")).await }
    });
    let done = futures::future::join_all(same).await;
    assert_eq!((done.iter().filter(|s| **s == 201).count(), done.iter().filter(|s| **s == 204).count()), (1, 7), "{done:?}");
    assert_eq!(d.hrefs("a").await.len(), 26);
}

/// The page that explains it to members, and the links to it.
#[tokio::test]
async fn the_page_about_syncing() {
    let w = boot("page").await;
    let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let (vera, gus) = ("a".repeat(64), "b".repeat(64));
    let get = |path: &'static str, token: &str, lang: &'static str| {
        let call = http.get(format!("{}{path}", w.base)).header("accept", "text/html").header("accept-language", lang);
        let call = if token.is_empty() { call } else { call.header("cookie", format!("{}={token}", tiny_auth_api::SESSION_COOKIE)) };
        async move {
            let resp = call.send().await.unwrap();
            (resp.status().as_u16(), resp.text().await.unwrap())
        }
    };
    for (email, role, token) in [("vera@example.test", "member", &vera), ("gus@example.test", "guest", &gus)] {
        let user = w.person(email, role).await;
        tiny_auth::db::create_session(&w.auth.pool, &tiny_auth::tokens::sha256_hex(token), user.id, "+1 day").await.unwrap();
    }

    let (status, page) = get("/sync", &vera, "en").await;
    assert_eq!(status, 200, "{page}");
    let address = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "files").unwrap().public_url;
    for part in [
        "Sync with your computer",
        "nobody has tested it on Windows or Linux yet",
        "https://github.com/fballiano/drivecraft/releases/latest",
        "https://auth.example.test/settings#devices",
        &format!("<code>{address}</code>"),
        "for 30 days",
    ] {
        assert!(page.contains(part), "{part:?} is missing");
    }
    let (_, page) = get("/sync", &vera, "de").await;
    assert!(page.contains("Mit deinem Computer abgleichen") && page.contains("unter Windows und Linux hat es noch niemand getestet"));

    // Guests can't sync, so nothing leads them there.
    assert!(get("/", &vera, "en").await.1.contains("href=\"/sync\""));
    assert!(get("/api/v1/commands", &vera, "en").await.1.contains("go.sync"));
    assert_eq!(get("/sync", &gus, "en").await.0, 403);
    assert!(!get("/", &gus, "en").await.1.contains("/sync"));
    assert!(!get("/api/v1/commands", &gus, "en").await.1.contains("go.sync"));
    assert_ne!(get("/sync", "", "en").await.0, 200);
}

/// Without tiny-auth no device can sign in, so there is no page.
#[tokio::test]
async fn no_page_without_sign_in() {
    let w = boot("signed-out").await;
    let (addr, _) = tiny_files::spawn_ephemeral(w.state.clone()).await.unwrap();
    assert_eq!(reqwest::get(format!("http://{addr}/sync")).await.unwrap().status(), 404);
    assert!(!reqwest::get(format!("http://{addr}/")).await.unwrap().text().await.unwrap().contains("href=\"/sync\""));
}
