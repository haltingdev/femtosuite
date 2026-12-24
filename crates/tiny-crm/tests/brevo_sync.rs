//! The sync with Brevo (plan integrations.md, step 4) against a stand-in
//! that keeps contacts like Brevo does. It panics on anything that could
//! subscribe someone again: lifting a block or changing an address.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tiny_crm::consent::{self, Origin};
use tiny_crm::integrations::brevo::sync::{self, Report, Status};
use tiny_crm::integrations::brevo::{self, client};
use tiny_crm::mail::outbox::Author;
use tiny_crm::mail::MailSettings;
use tiny_crm_api::SetConsent;

#[derive(Clone, Debug, Default)]
struct Person {
    email: String,
    attributes: BTreeMap<String, String>,
    lists: Vec<i64>,
    unsubscribed: Vec<i64>,
    blocked: bool,
    modified: String,
}

#[derive(Default)]
struct Brevo {
    people: BTreeMap<i64, Person>,
    /// Answer everything like this instead: status, reset header.
    broken: Option<(u16, Option<u64>)>,
    gone_lists: Vec<i64>,
    /// Addresses it refuses to create.
    refuses: Vec<String>,
    /// How long creating a contact takes.
    slow_ms: u64,
    /// `METHOD what`, reads of contacts and writes.
    calls: Vec<String>,
}

type Fake = Arc<Mutex<Brevo>>;

fn now() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%S.%3fZ").to_string()
}

const LONG_AGO: &str = "2020-01-01T00:00:00.000Z";

fn view(id: i64, p: &Person) -> Value {
    json!({"id": id, "email": p.email, "emailBlacklisted": p.blocked, "smsBlacklisted": false, "listIds": p.lists,
        "listUnsubscribed": if p.unsubscribed.is_empty() { Value::Null } else { json!(p.unsubscribed) },
        "attributes": p.attributes, "createdAt": LONG_AGO, "modifiedAt": p.modified})
}

fn refuse(status: u16, message: &str) -> Response {
    (StatusCode::from_u16(status).unwrap(), Json(json!({"code": "invalid_parameter", "message": message}))).into_response()
}

fn ids(v: &Value) -> Vec<i64> {
    v.as_array().map(|a| a.iter().map(|i| i.as_i64().unwrap()).collect()).unwrap_or_default()
}

async fn handle(State(fake): State<Fake>, req: Request) -> Response {
    let (method, uri) = (req.method().clone(), req.uri().clone());
    let body: Bytes = axum::body::to_bytes(req.into_body(), 1 << 20).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let slow = {
        let b = fake.lock().unwrap();
        if method == Method::POST {
            b.slow_ms
        } else {
            0
        }
    };
    if slow > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(slow)).await;
    }
    let mut b = fake.lock().unwrap();
    if let Some((status, reset)) = b.broken {
        let mut r = refuse(status, "broken");
        if let Some(s) = reset {
            r.headers_mut().insert("x-sib-ratelimit-reset", s.to_string().parse().unwrap());
        }
        return r;
    }
    let q: HashMap<String, String> = uri
        .query()
        .unwrap_or("")
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (k.to_string(), v.replace("%3A", ":").replace("%40", "@")))
        .collect();
    let path = uri.path().trim_start_matches("/v3").replace("%40", "@").replace("%2B", "+");
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    if body.get("emailBlacklisted").is_some_and(|v| v != &json!(false)) || body.get("emailBlacklisted").is_some() {
        panic!("a block must never be touched: {body}");
    }
    assert!(body["attributes"].get("EMAIL").is_none(), "an address must never be changed: {body}");
    match (method, parts.as_slice()) {
        (Method::GET, ["contacts", "attributes"]) => {
            let a = ["VORNAME", "FIRMA"].map(|n| json!({"name": n, "category": "normal", "type": "text"}));
            Json(json!({"attributes": a})).into_response()
        }
        (Method::GET, ["contacts", "lists", id]) => {
            if b.gone_lists.contains(&id.parse().unwrap()) {
                return refuse(404, "List ID does not exist");
            }
            Json(json!({"id": id.parse::<i64>().unwrap(), "name": "L"})).into_response()
        }
        (Method::GET, ["contacts"]) => {
            let since = q.get("modifiedSince").cloned();
            b.calls.push(if since.is_some() { "READ changes".into() } else { "READ all".into() });
            let all: Vec<Value> =
                b.people.iter().filter(|(_, p)| since.as_ref().is_none_or(|s| p.modified > *s)).map(|(id, p)| view(*id, p)).collect();
            // Two a page, however many are asked for: the client must go
            // by the count.
            let offset: usize = q["offset"].parse().unwrap();
            let page: Vec<Value> = all.iter().skip(offset).take(2).cloned().collect();
            Json(json!({"count": all.len(), "contacts": page})).into_response()
        }
        (Method::GET, ["contacts", who]) => {
            let found = if q["identifierType"] == "contact_id" {
                who.parse().ok().and_then(|id: i64| b.people.get(&id).map(|p| view(id, p)))
            } else {
                b.people.iter().find(|(_, p)| p.email == *who).map(|(id, p)| view(*id, p))
            };
            found.map(|v| Json(v).into_response()).unwrap_or_else(|| refuse(404, "Contact does not exist"))
        }
        (Method::POST, ["contacts"]) => {
            let email = body["email"].as_str().unwrap().to_string();
            b.calls.push(format!("POST {email}"));
            if b.refuses.contains(&email) || b.people.values().any(|p| p.email == email) {
                return refuse(400, "Invalid email address");
            }
            let id = b.people.keys().max().copied().unwrap_or(100) + 1;
            let attributes = serde_json::from_value(body["attributes"].clone()).unwrap();
            b.people.insert(id, Person { email, attributes, lists: ids(&body["listIds"]), modified: now(), ..Default::default() });
            (StatusCode::CREATED, Json(json!({"id": id}))).into_response()
        }
        (Method::PUT, ["contacts", id]) => {
            let Some(p) = b.people.get_mut(&id.parse().unwrap()) else { return refuse(404, "Contact does not exist") };
            if let Some(a) = body["attributes"].as_object() {
                p.attributes.extend(a.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())));
            }
            let unlink = ids(&body["unlinkListIds"]);
            p.lists.retain(|l| !unlink.contains(l));
            for l in ids(&body["listIds"]) {
                if !p.lists.contains(&l) {
                    p.lists.push(l);
                }
            }
            p.modified = now();
            let call = format!("PUT {}", p.email);
            b.calls.push(call);
            StatusCode::NO_CONTENT.into_response()
        }
        other => panic!("unexpected call {other:?}"),
    }
}

struct Env {
    pool: SqlitePool,
    module: brevo::Brevo,
    fake: Fake,
    dir: std::path::PathBuf,
}

impl Env {
    /// Connected to an account, list 7 and two fields confirmed.
    async fn new(name: &str) -> Env {
        tiny_core::org::set(Some(tiny_core::org::OrgDefaults::parse("en", "UTC", "EUR").with_integrations(vec!["brevo".into()])));
        let dir = std::env::temp_dir().join(format!("tiny-crm-brevo-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", dir.join("crm.db").display()), tiny_crm::migrator()).await.unwrap();
        let fake = Fake::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let settings = MailSettings::for_tests(dir.join("mail"));
        let module = brevo::Brevo::for_tests(format!("http://{}/v3", listener.local_addr().unwrap()), &settings);
        let app = axum::Router::new().fallback(handle).with_state(fake.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let sealed = brevo::seal_key(module.secret_key.as_ref(), "xkeysib-1").unwrap();
        let account = client::Account { id: "org-1".into(), name: "K".into(), email: "k@k.test".into() };
        brevo::connect(&pool, &sealed, &account).await.unwrap();
        let env = Env { pool, module, fake, dir };
        env.choose(7).await;
        env.confirm().await;
        env
    }

    async fn choose(&self, list: i64) {
        let rev = brevo::connection(&self.pool).await.unwrap().unwrap().revision;
        let fields = [("first_name", "VORNAME"), ("company", "FIRMA")].map(|(a, b)| (a.to_string(), b.to_string())).into();
        assert!(brevo::choose(&self.pool, rev, &client::List { id: list, name: format!("L{list}") }, &fields).await.unwrap());
    }

    async fn confirm(&self) {
        let rev = brevo::connection(&self.pool).await.unwrap().unwrap().revision;
        assert!(brevo::confirm(&self.pool, rev, "test").await.unwrap());
    }

    async fn contact(&self, name: &str, email: &str, consent: &str) -> i64 {
        sqlx::query("INSERT INTO contacts (name, email, marketing_consent) VALUES (?, ?, ?)")
            .bind(name)
            .bind(email)
            .bind(consent)
            .execute(&self.pool)
            .await
            .unwrap()
            .last_insert_rowid()
    }

    async fn set(&self, id: i64, status: &str) {
        let change = SetConsent { status: status.into(), happened_on: None, source: "form".into() };
        consent::set(&self.pool, id, &change, &Author::named("Mia"), Origin::Person).await.unwrap();
    }

    async fn status_of(&self, id: i64) -> String {
        sqlx::query_scalar("SELECT marketing_consent FROM contacts WHERE id = ?").bind(id).fetch_one(&self.pool).await.unwrap()
    }

    fn person(&self, id: i64, p: Person) {
        let modified = if p.modified.is_empty() { LONG_AGO.to_string() } else { p.modified.clone() };
        self.fake.lock().unwrap().people.insert(id, Person { modified, ..p });
    }

    fn at_brevo(&self, email: &str) -> Person {
        self.fake.lock().unwrap().people.values().find(|p| p.email == email).cloned().unwrap_or_else(|| panic!("{email} isn't in Brevo"))
    }

    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut self.fake.lock().unwrap().calls)
    }

    async fn due(&self) -> Option<Report> {
        sync::run_due(&self.pool, &self.module).await.unwrap()
    }

    /// A run now, whatever the clock says.
    async fn run(&self) -> Report {
        sqlx::query("UPDATE brevo_connection SET next_run_at = NULL").execute(&self.pool).await.unwrap();
        self.due().await.expect("a run was due")
    }

    async fn sync_status(&self) -> Status {
        sync::status(&self.pool).await.unwrap().unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn named(email: &str) -> Person {
    Person { email: email.into(), ..Default::default() }
}

#[tokio::test]
async fn unsubscribes_come_in_and_changes_go_out() {
    let e = Env::new("flow").await;
    sqlx::query("INSERT INTO companies (id, name) VALUES (1, 'Druckerei')").execute(&e.pool).await.unwrap();
    let ada = e.contact("Ada Berg", "Ada+news@x.test", "agreed").await;
    sqlx::query("UPDATE contacts SET company_id = 1, notes = 'secret' WHERE id = ?").bind(ada).execute(&e.pool).await.unwrap();
    let mehmet = e.contact("Mehmet", "mehmet@x.test", "agreed").await;
    let cem = e.contact("Cem", "Cem@x.test", "agreed").await;
    let eva = e.contact("Eva", "eva@x.test", "agreed").await;
    let bo = e.contact("Bo", "bo@x.test", "unknown").await;
    let dora = e.contact("Dora", "dora@x.test", "unsubscribed").await;
    let other_list = e.contact("Fay", "fay@x.test", "agreed").await;
    let attributes = [("VORNAME", "M."), ("FIRMA", "Alt")].map(|(a, b)| (a.to_string(), b.to_string())).into();
    e.person(1, Person { attributes, lists: vec![3], ..named("mehmet@x.test") });
    e.person(2, Person { blocked: true, ..named("cem@x.test") });
    e.person(3, Person { unsubscribed: vec![7], ..named("eva@x.test") });
    e.person(4, Person { blocked: true, ..named("bo@x.test") });
    e.person(5, Person { lists: vec![7], ..named("dora@x.test") });
    e.person(6, Person { unsubscribed: vec![99], ..named("fay@x.test") });
    e.person(7, Person { lists: vec![7], ..named("stranger@y.test") });

    let r = e.due().await.unwrap();
    assert_eq!((r.unsubscribed, r.written, r.removed, r.refused, r.more), (3, 3, 1, 0, false));
    // Taken over, with where it comes from; an unsubscribe from another
    // list is none.
    for (id, status) in [(cem, "unsubscribed"), (eva, "unsubscribed"), (bo, "unsubscribed"), (other_list, "agreed"), (mehmet, "agreed")] {
        assert_eq!(e.status_of(id).await, status, "contact {id}");
    }
    let h = consent::history(&e.pool, cem).await.unwrap();
    assert_eq!((h[0].origin.as_str(), h[0].source.as_str(), h.len()), ("brevo", "Brevo", 1));
    // Ada is new there, with her fields and nothing else.
    let a = e.at_brevo("ada+news@x.test");
    assert_eq!(a.attributes, [("VORNAME", "Ada"), ("FIRMA", "Druckerei")].map(|(a, b)| (a.to_string(), b.to_string())).into());
    assert_eq!(a.lists, [7]);
    // Mehmet was there: on our list as well, and the company the CRM
    // doesn't know stays.
    let m = e.at_brevo("mehmet@x.test");
    assert_eq!((m.lists, m.attributes["VORNAME"].as_str(), m.attributes["FIRMA"].as_str()), (vec![3, 7], "Mehmet", "Alt"));
    // Dora unsubscribed in the CRM: off the list, whoever put her on it.
    assert!(e.at_brevo("dora@x.test").lists.is_empty());
    assert_eq!(e.status_of(dora).await, "unsubscribed");
    assert_eq!(e.at_brevo("stranger@y.test").lists, [7], "strangers are left alone");
    assert_eq!(e.sync_status().await.on_list, 3);

    // Not due again yet; and with nothing changed nothing is written.
    assert!(e.due().await.is_none());
    e.calls();
    assert_eq!(e.run().await, Report::default());
    assert!(e.calls().iter().all(|c| c == "READ changes"));

    // The company goes, the consent of one is withdrawn, one is deleted.
    sqlx::query("UPDATE contacts SET company_id = NULL WHERE id = ?").bind(ada).execute(&e.pool).await.unwrap();
    e.set(mehmet, "unknown").await;
    tiny_crm::db::delete_contact(&e.pool, other_list).await.unwrap();
    let r = e.run().await;
    assert_eq!((r.written, r.removed), (1, 2));
    assert_eq!(e.at_brevo("ada+news@x.test").attributes["FIRMA"], "");
    assert_eq!(e.at_brevo("mehmet@x.test").lists, [3], "only off our list");
    assert!(e.at_brevo("fay@x.test").lists.is_empty());

    // Another address: a new contact in Brevo, the old one off the list.
    sqlx::query("UPDATE contacts SET email = 'ada@neu.test' WHERE id = ?").bind(ada).execute(&e.pool).await.unwrap();
    let r = e.run().await;
    assert_eq!((r.written, r.removed), (1, 1));
    assert!(e.at_brevo("ada+news@x.test").lists.is_empty());
    assert_eq!(e.at_brevo("ada@neu.test").lists, [7]);

    // A new consent in the CRM: it stays, but nothing goes out while
    // Brevo blocks the address.
    e.set(cem, "agreed").await;
    e.calls();
    for full in [false, true] {
        if full {
            sqlx::query("UPDATE brevo_connection SET full_read_at = NULL").execute(&e.pool).await.unwrap();
        }
        assert_eq!(e.run().await, Report::default());
        assert_eq!(e.status_of(cem).await, "agreed");
    }
    assert!(e.calls().iter().all(|c| c.starts_with("READ")));
    // Lifted in Brevo: now he goes. Blocked again: a new unsubscribe.
    e.person(2, Person { modified: now(), ..named("cem@x.test") });
    assert_eq!(e.run().await.written, 1);
    e.person(2, Person { blocked: true, modified: now(), ..named("cem@x.test") });
    assert_eq!(e.run().await.unsubscribed, 1);
    assert_eq!(e.status_of(cem).await, "unsubscribed");
}

/// Brevo's docs don't say whether an unsubscribe counts as a change. If
/// it doesn't, it is found right before a write, and once a day.
#[tokio::test]
async fn an_unsubscribe_that_is_no_change_is_found_too() {
    let e = Env::new("quiet").await;
    let ada = e.contact("Ada", "ada@x.test", "agreed").await;
    let bob = e.contact("Bob", "bob@x.test", "agreed").await;
    assert_eq!(e.run().await.written, 2);
    for p in e.fake.lock().unwrap().people.values_mut() {
        p.blocked = true;
        p.modified = LONG_AGO.into();
    }
    sqlx::query("UPDATE contacts SET name = 'Adele' WHERE id = ?").bind(ada).execute(&e.pool).await.unwrap();
    e.calls();
    let r = e.run().await;
    assert_eq!((r.unsubscribed, r.written), (1, 0));
    assert_eq!(e.calls(), ["READ changes"], "nothing written");
    assert_eq!((e.status_of(ada).await.as_str(), e.status_of(bob).await.as_str()), ("unsubscribed", "agreed"));
    sqlx::query("UPDATE brevo_connection SET full_read_at = '2026-01-01T00:00:00.000Z'").execute(&e.pool).await.unwrap();
    assert_eq!(e.run().await.unsubscribed, 1);
    assert_eq!(e.status_of(bob).await, "unsubscribed");
}

#[tokio::test]
async fn one_run_at_a_time_and_a_changed_setup_ends_it() {
    let e = Env::new("claim").await;
    for n in 0..6 {
        e.contact("P", &format!("p{n}@x.test"), "agreed").await;
    }
    e.fake.lock().unwrap().slow_ms = 40;
    let (a, b) = tokio::join!(e.due(), e.due());
    assert_eq!([&a, &b].iter().filter(|r| r.is_some()).count(), 1, "{a:?} {b:?}");
    let posts = e.calls().iter().filter(|c| c.starts_with("POST")).count();
    assert_eq!(posts, 6, "each once");

    // A process that died holds the claim until it runs out.
    let claim = |until: &'static str| {
        sqlx::query("UPDATE brevo_connection SET next_run_at = NULL, run_token = 'dead', run_until = ?").bind(until).execute(&e.pool)
    };
    claim("2099-01-01T00:00:00.000Z").await.unwrap();
    assert!(e.due().await.is_none());
    claim("2026-01-01T00:00:00.000Z").await.unwrap();
    assert!(e.due().await.is_some());

    // Disconnected in the middle of a run: it stops, and leaves nothing
    // behind in the emptied setup.
    for n in 0..20 {
        e.contact("Q", &format!("q{n}@x.test"), "agreed").await;
    }
    e.calls();
    let stop = async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        brevo::disconnect(&e.pool).await.unwrap();
    };
    let (r, ()) = tokio::join!(e.run(), stop);
    let posts = e.calls().iter().filter(|c| c.starts_with("POST")).count();
    assert!(posts < 20 && r.written < 20, "{posts} {r:?}");
    assert!(brevo::connection(&e.pool).await.unwrap().is_none());
    assert!(e.due().await.is_none());
}

#[tokio::test]
async fn problems_pause_or_wait() {
    let e = Env::new("problems").await;
    e.contact("Ada", "ada@x.test", "agreed").await;
    let wait_minutes = || async {
        sqlx::query_scalar::<_, f64>("SELECT (julianday(next_run_at) - julianday('now')) * 1440 FROM brevo_connection")
            .fetch_one(&e.pool)
            .await
            .unwrap()
    };
    let broken = |b: Option<(u16, Option<u64>)>| e.fake.lock().unwrap().broken = b;

    // 429: as long as Brevo says, on top of our own pause.
    broken(Some((429, Some(600))));
    e.run().await;
    let s = e.sync_status().await;
    assert_eq!((s.problem.as_str(), s.paused, s.needs_attention()), ("rate", false, false));
    let w = wait_minutes().await;
    assert!((10.0..12.0).contains(&w), "{w}");

    // Failing again and again: rarer, and in the end a person should look.
    broken(Some((503, None)));
    for _ in 0..4 {
        e.run().await;
    }
    let s = e.sync_status().await;
    assert_eq!((s.problem.as_str(), s.problem_detail.as_str(), s.paused, s.needs_attention()), ("unexpected", "503", false, true));
    assert!(wait_minutes().await > 55.0);
    // Back again: all well.
    broken(None);
    assert_eq!(e.run().await.written, 1);
    let s = e.sync_status().await;
    assert_eq!((s.problem.as_str(), s.failures, s.needs_attention()), ("", 0, false));

    // A revoked key pauses at once, until a person asks for a run.
    broken(Some((401, None)));
    e.run().await;
    let s = e.sync_status().await;
    assert_eq!((s.problem.as_str(), s.paused, s.needs_attention()), ("key", true, true));
    broken(None);
    sqlx::query("UPDATE brevo_connection SET next_run_at = NULL").execute(&e.pool).await.unwrap();
    assert!(e.due().await.is_none());
    sync::request_run(&e.pool, &e.module).await.unwrap();
    assert!(e.due().await.is_some());
    assert!(!e.sync_status().await.needs_attention());

    // The list was deleted in Brevo.
    e.fake.lock().unwrap().gone_lists.push(7);
    e.run().await;
    let s = e.sync_status().await;
    assert_eq!((s.problem.as_str(), s.paused), ("list-gone", true));
}

#[tokio::test]
async fn a_refused_contact_does_not_hold_up_the_others() {
    let e = Env::new("refused").await;
    let bad = e.contact("Bad", "bad@x.test", "agreed").await;
    e.contact("Zoe", "zoe@x.test", "agreed").await;
    e.fake.lock().unwrap().refuses.push("bad@x.test".into());
    let r = e.run().await;
    assert_eq!((r.written, r.refused), (1, 1));
    assert_eq!(sync::refused(&e.pool).await.unwrap(), [("bad@x.test".to_string(), "Invalid email address".to_string())]);
    // Not again and again, but when the contact changes.
    assert_eq!(e.run().await.refused, 0);
    sqlx::query("UPDATE contacts SET name = 'Better' WHERE id = ?").bind(bad).execute(&e.pool).await.unwrap();
    assert_eq!(e.run().await.refused, 1);
    e.fake.lock().unwrap().refuses.clear();
    sync::request_run(&e.pool, &e.module).await.unwrap();
    assert_eq!(e.due().await.unwrap().written, 1);
    assert!(sync::refused(&e.pool).await.unwrap().is_empty());

    // Everyone refused: that isn't about the contacts.
    for n in 0..8 {
        let email = format!("n{n}@x.test");
        e.contact("N", &email, "agreed").await;
        e.fake.lock().unwrap().refuses.push(email);
    }
    assert_eq!(e.run().await.refused, 5);
    assert_eq!(e.sync_status().await.problem, "refusals");
}

#[tokio::test]
async fn another_list_waits_for_its_confirmation_but_withdrawals_do_not() {
    let e = Env::new("move").await;
    let ada = e.contact("Ada", "ada@x.test", "agreed").await;
    e.contact("Bob", "bob@x.test", "agreed").await;
    e.run().await;
    e.choose(8).await;
    e.contact("New", "new@x.test", "agreed").await;
    e.set(ada, "unsubscribed").await;
    let r = e.run().await;
    assert_eq!((r.written, r.removed), (0, 1), "nothing is sent, but Ada comes off");
    assert!(e.at_brevo("ada@x.test").lists.is_empty());
    assert_eq!(e.at_brevo("bob@x.test").lists, [7]);
    e.confirm().await;
    assert_eq!(e.run().await.written, 2);
    assert_eq!((e.at_brevo("bob@x.test").lists, e.at_brevo("new@x.test").lists), (vec![8], vec![8]));
}
