//! Email addresses in the suite end to end (ADR 82): connecting a
//! domain, giving addresses to people and the team, passwords, and who
//! may do what. DNS, tiny-auth, tiny-crm and the service are fakes.

use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde_json::{json, Value};
use tiny_core::http::ApiError;
use tiny_mail::{addresses, service, AppState};
use tiny_mail_client::api::*;
use tiny_mail_client::TinyMailClient;
use tiny_mail_core::domain::FakeDns;
use tiny_mail_provisioner_client::fake::Fake;
use tiny_mail_provisioner_client::Provisioner;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// May manage addresses, nothing else.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const PIA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const STACK: &str = "test-stack-secret-0123456789-0123456789";
const OLE_ID: i64 = 3;
const GUEST_ID: i64 = 4;
const PIA_ID: i64 = 5;

#[derive(Clone, Default)]
struct Shared {
    /// Notices to one person and to the admins.
    user_notices: Arc<Mutex<Vec<Value>>>,
    admin_notices: Arc<Mutex<Vec<Value>>>,
    /// tiny-crm's mailboxes, as they were sent.
    mailboxes: Arc<Mutex<Vec<Value>>>,
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

fn bearer(headers: &HeaderMap) -> &str {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("").trim_start_matches("Bearer ")
}

async fn fake_auth(shared: Shared) -> String {
    use axum::routing::{get, post};
    async fn session(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
        let (id, role, caps) = match bearer(&headers) {
            ADMIN => (1, "admin", vec![]),
            MARA => (2, "member", vec!["mail.addresses.manage"]),
            OLE => (OLE_ID, "member", vec![]),
            GUEST => (GUEST_ID, "guest", vec![]),
            PIA => (PIA_ID, "member", vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(Json(json!({"user": {"id": id, "email": format!("u{id}@home.example"), "name": format!("User {id}"), "role": role,
            "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let users = || async {
        let user =
            |id: i64| json!({"id": id, "email": format!("u{id}@home.example"), "name": format!("User {id}"), "guest": id == GUEST_ID});
        Json((1..=5).map(user).collect::<Vec<_>>())
    };
    let keep = |list: Arc<Mutex<Vec<Value>>>| {
        post(move |headers: HeaderMap, Json(body): Json<Value>| async move {
            if bearer(&headers) != STACK {
                return Err(StatusCode::UNAUTHORIZED);
            }
            list.lock().unwrap().push(body);
            Ok(Json(json!({"sent": 1})))
        })
    };
    let app = axum::Router::new()
        .route("/api/v1/session", get(session))
        .route("/api/v1/users", get(users))
        .route("/api/v1/user-notice", keep(shared.user_notices))
        .route("/api/v1/admin-notice", keep(shared.admin_notices));
    serve(app).await
}

/// Only the admin may set up mailboxes there.
async fn fake_crm(mailboxes: Arc<Mutex<Vec<Value>>>) -> String {
    use axum::extract::Path;
    use axum::routing::{get, put};
    fn answer(id: usize, input: &Value) -> Value {
        let mut m = input.as_object().unwrap().clone();
        for secret in ["imap_password", "smtp_password", "oauth_client_secret", "group_ids", "member_ids"] {
            m.remove(secret);
        }
        m.extend([("id".to_string(), json!(id + 1)), ("created_at".to_string(), json!("2026-01-01T00:00:00Z"))]);
        Value::Object(m)
    }
    let allowed = |headers: &HeaderMap| if bearer(headers) == ADMIN { Ok(()) } else { Err(StatusCode::FORBIDDEN) };
    let (all, new, one) = (mailboxes.clone(), mailboxes.clone(), mailboxes);
    let list = move |headers: HeaderMap| async move {
        allowed(&headers)?;
        let all = all.lock().unwrap();
        Ok::<_, StatusCode>(Json(all.iter().enumerate().map(|(i, m)| answer(i, m)).collect::<Vec<_>>()))
    };
    let create = move |headers: HeaderMap, Json(body): Json<Value>| async move {
        allowed(&headers)?;
        let mut all = new.lock().unwrap();
        all.push(body);
        Ok::<_, StatusCode>(Json(answer(all.len() - 1, all.last().unwrap())))
    };
    let update = move |headers: HeaderMap, Path(id): Path<usize>, Json(body): Json<Value>| async move {
        allowed(&headers)?;
        one.lock().unwrap()[id - 1] = body.clone();
        Ok::<_, StatusCode>(Json(answer(id - 1, &body)))
    };
    serve(axum::Router::new().route("/api/v1/mailboxes", get(list).post(create)).route("/api/v1/mailboxes/{id}", put(update))).await
}

struct World {
    base: String,
    http: reqwest::Client,
    dns: FakeDns,
    fake: Fake,
    state: AppState,
    shared: Shared,
}

impl World {
    async fn start(name: &str, limit: Option<u32>) -> World {
        let shared = Shared::default();
        let auth_url = fake_auth(shared.clone()).await;
        let crm_url = fake_crm(shared.mailboxes.clone()).await;
        let fake = Fake::default();
        fake.add_org("org", limit);
        let provisioner = Provisioner::new(&fake.serve().await.unwrap(), "org").unwrap();
        let db = std::env::temp_dir().join(format!("tiny-mail-addr-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_mail::migrator()).await.unwrap();
        let dns = FakeDns::default();
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let state = AppState::new(pool, Arc::new(dns.clone())).with_auth(auth.clone()).with_provisioner(Some(provisioner));
        let state = AppState { crm_url, ..state };
        let (addr, _h) = tiny_mail::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base: format!("http://{addr}"), http, dns, fake, state, shared }
    }

    /// With example.com connected.
    async fn with_domain(name: &str, limit: Option<u32>) -> (World, i64) {
        let w = World::start(name, limit).await;
        w.fake.prove("org", "example.com");
        let id = w.client(ADMIN).create_domain(&included("example.com")).await.unwrap().id;
        assert_eq!(w.client(ADMIN).get_domain(id).await.unwrap().service.unwrap().state, "ready");
        (w, id)
    }

    fn client(&self, token: &str) -> TinyMailClient {
        TinyMailClient::new(&self.base).with_token(token)
    }

    async fn page(&self, token: &str, path: &str, lang: &str) -> (u16, String) {
        let req = self.http.get(format!("{}{path}", self.base)).bearer_auth(token).header("accept-language", lang);
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.text().await.unwrap())
    }

    /// Status, `Location`, body.
    async fn form(&self, token: &str, path: &str, body: &[(&str, &str)]) -> (u16, String, String) {
        let r = self.http.post(format!("{}{path}", self.base)).bearer_auth(token).form(body).send().await.unwrap();
        let location = r.headers().get("location").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        (r.status().as_u16(), location, r.text().await.unwrap())
    }

    /// The subjects a person was mailed, in English.
    fn told(&self, user_id: i64) -> Vec<String> {
        let notices = self.shared.user_notices.lock().unwrap();
        let subject = |n: &Value| n["texts"].as_array().unwrap().iter().find(|t| t["locale"] == "en").unwrap()["subject"].clone();
        notices.iter().filter(|n| n["user_id"] == user_id).map(|n| subject(n).as_str().unwrap().to_string()).collect()
    }
}

fn included(name: &str) -> NewDomain {
    NewDomain { name: name.into(), setup: Setup { provider: INCLUDED_PROVIDER.into(), ..Default::default() } }
}

fn person(user_id: i64) -> GiveTo {
    GiveTo { kind: HOLDER_PERSON.into(), user_id: Some(user_id) }
}

fn team() -> GiveTo {
    GiveTo { kind: HOLDER_TEAM.into(), user_id: None }
}

fn new(domain_id: i64, name: &str, holder: GiveTo) -> NewAddress {
    NewAddress { domain_id, name: name.into(), holder }
}

fn code(e: ApiError) -> String {
    match e {
        ApiError::Status { body, .. } => serde_json::from_str::<Value>(&body).unwrap()["code"].as_str().unwrap_or_default().to_string(),
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn a_domain_is_proven_first_and_then_set_up() {
    let w = World::start("domain", Some(5)).await;
    let (_, html) = w.page(ADMIN, "/domains/new", "en").await;
    assert!(html.contains("<option value=\"included\" data-asks=\"\" selected>"), "{html}");
    let d = w.client(ADMIN).create_domain(&included("Example.com")).await.unwrap();
    let purposes: Vec<&str> = d.checks.iter().map(|c| c.purpose.as_str()).collect();
    assert_eq!(purposes, ["ownership", "dmarc"], "what the service hasn't named isn't missing");
    assert_eq!((d.checks[0].state.as_str(), d.checks[0].set.len(), d.status.as_str()), (STATE_MISSING, 1, STATUS_SETUP));
    assert_eq!(code(w.client(ADMIN).create_address(&new(d.id, "anna", team())).await.unwrap_err()), "domain-not-ready");

    w.fake.prove("org", "example.com");
    let d = w.client(ADMIN).check_domain(d.id).await.unwrap();
    assert_eq!(d.service.as_ref().unwrap().state, "ready");
    assert_eq!(d.setup.mx, [MxRecord { priority: 5, host: "mx.provider.example".into() }]);
    let purposes: Vec<&str> = d.checks.iter().map(|c| c.purpose.as_str()).collect();
    assert_eq!(purposes, ["ownership", "receiving", "spf", "dkim", "dmarc"]);
    let (_, html) = w.page(ADMIN, &format!("/domains/{}", d.id), "en").await;
    assert!(html.contains("Create all of them before you change the mail servers") && html.contains("mail.provider.example"), "{html}");

    w.dns.set_mx("example.com", &[(5, "mx.provider.example.")]);
    w.dns.set_txt("example.com", &["v=spf1 include:spf.provider.example ~all"]);
    w.dns.set_cname("k1._domainkey.example.com", "k1.provider.example.");
    let d = w.client(ADMIN).check_domain(d.id).await.unwrap();
    assert_eq!(d.status, STATUS_CONNECTED);

    // While the service is down, the last answer holds.
    w.fake.set_down(true);
    assert_eq!(w.client(ADMIN).check_domain(d.id).await.unwrap().status, STATUS_CONNECTED);
    let (status, _, html) = w.form(ADMIN, &format!("/domains/{}/delete", d.id), &[]).await;
    assert!(status == 422 && html.contains("The mail service can"), "{status} {html}");
    w.fake.set_down(false);

    // Another provider gives the domain back to the service.
    let google = Setup { provider: "google".into(), ..Default::default() };
    let d = w.client(ADMIN).update_domain(d.id, &google).await.unwrap();
    assert!(d.service.is_none());
    let c = w.state.provisioner.clone().unwrap();
    assert!(c.domains().await.unwrap().is_empty());
    w.client(ADMIN).update_domain(d.id, &included("").setup).await.unwrap();
    assert_eq!(c.domains().await.unwrap().len(), 1);
    w.client(ADMIN).delete_domain(d.id).await.unwrap();
    assert!(c.domains().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_person_sets_the_password_and_nobody_else_sees_it() {
    let (w, id) = World::with_domain("person", Some(5)).await;
    let form = [("name", "Ole@example.com"), ("domain", &id.to_string()), ("holder", "3")];
    let (status, location, body) = w.form(MARA, "/addresses", &form).await;
    assert_eq!((status, location.as_str()), (303, "/addresses/ole@example.com"), "{body}");
    assert_eq!(w.told(OLE_ID), ["ole@example.com is now yours"]);
    let a = w.client(MARA).get_address("ole@example.com").await.unwrap();
    assert_eq!((a.state.as_str(), a.password.as_str(), a.holder.unwrap().name.as_str()), ("ready", "none", "User 3"));

    // Ole finds it at the start page, sets the password and sees it once.
    let (_, html) = w.page(OLE, "/", "en").await;
    assert!(html.contains("/addresses/ole@example.com"), "{html}");
    let (_, html) = w.page(OLE, "/addresses/ole@example.com", "en").await;
    assert!(html.contains("Create password") && !html.contains("Give to someone else") && html.contains("mail.provider.example"), "{html}");
    let r = w.http.post(format!("{}/addresses/ole@example.com/password", w.base)).bearer_auth(OLE).send().await.unwrap();
    assert_eq!(r.headers()["cache-control"], "no-store");
    let html = r.text().await.unwrap();
    let first = w.fake.password("ole@example.com").unwrap();
    assert!(html.contains(&first), "{html}");
    let (_, html) = w.page(OLE, "/addresses/ole@example.com", "en").await;
    assert!(!html.contains(&first) && html.contains("Replace password"));

    // Nobody else can, not even an admin.
    for token in [ADMIN, MARA, PIA, GUEST, STACK] {
        assert!(w.client(token).set_address_password("ole@example.com").await.is_err());
        w.form(token, "/addresses/ole@example.com/password", &[]).await;
    }
    assert_eq!(w.fake.password("ole@example.com").unwrap(), first);

    // A reset locks out, tells Ole, and shows nobody anything.
    let (status, location, body) = w.form(MARA, "/addresses/ole@example.com/reset", &[]).await;
    assert_eq!((status, location.as_str()), (303, "/addresses/ole@example.com"));
    let thrown_away = w.fake.password("ole@example.com").unwrap();
    assert!(thrown_away != first && !body.contains(&thrown_away));
    assert_eq!(w.told(OLE_ID)[1], "The password of ole@example.com was reset");
    assert!(!w.shared.user_notices.lock().unwrap().iter().any(|n| n.to_string().contains(&thrown_away)));
    assert_eq!(w.client(MARA).get_address("ole@example.com").await.unwrap().password, "none", "Ole has none that works");
    let own = w.client(OLE).set_address_password("ole@example.com").await.unwrap();
    assert_eq!(w.fake.password("ole@example.com").unwrap(), own.password);

    // Given to Pia: Ole is locked out and both are told.
    w.client(MARA).give_address("ole@example.com", &person(PIA_ID)).await.unwrap();
    assert_ne!(w.fake.password("ole@example.com").unwrap(), own.password);
    assert_eq!(w.told(OLE_ID)[2], "ole@example.com no longer belongs to you");
    assert_eq!(w.told(PIA_ID), ["ole@example.com is now yours"]);
    assert!(w.client(OLE).get_address("ole@example.com").await.is_err());
    assert!(w.client(OLE).set_address_password("ole@example.com").await.is_err());
    w.client(PIA).set_address_password("ole@example.com").await.unwrap();
    let before = w.fake.password("ole@example.com");
    w.client(MARA).give_address("ole@example.com", &person(PIA_ID)).await.unwrap();
    assert_eq!(w.fake.password("ole@example.com"), before, "giving it to the same person changes nothing");
}

#[tokio::test]
async fn the_teams_address_becomes_a_mailbox_in_the_crm() {
    let (w, id) = World::with_domain("team", None).await;
    let admin = w.client(ADMIN);
    admin.create_address(&new(id, "info", team())).await.unwrap();
    assert_eq!(code(admin.reset_address("info@example.com").await.unwrap_err()), "reset-needs-person");

    // Mara may manage addresses, but not tiny-crm's mailboxes.
    assert_eq!(code(w.client(MARA).connect_address("info@example.com").await.unwrap_err()), "crm-forbidden");
    assert_eq!(w.fake.password("info@example.com"), None, "no password was made for nothing");

    let a = admin.connect_address("info@example.com").await.unwrap();
    assert_eq!(a.holder.unwrap().mailbox.as_deref(), Some("connected"));
    let sent = w.shared.mailboxes.lock().unwrap()[0].clone();
    let secret = w.fake.password("info@example.com").unwrap();
    assert_eq!((sent["address"].as_str(), sent["enabled"].as_bool()), (Some("info@example.com"), Some(true)));
    assert_eq!((sent["imap_password"].as_str(), sent["smtp_password"].as_str()), (Some(&*secret), Some(&*secret)));
    assert_eq!(
        (sent["imap_host"].as_str(), sent["smtp_port"].as_i64(), sent["smtp_tls"].as_str()),
        (Some("mail.provider.example"), Some(465), Some("tls"))
    );
    let (_, html) = w.page(ADMIN, "/addresses/info@example.com", "de").await;
    assert!(html.contains("ist mit dem CRM verbunden") && !html.contains(&secret), "{html}");

    // Again: what the team set up in tiny-crm stays.
    w.shared.mailboxes.lock().unwrap()[0]["triage"] = json!("all");
    admin.connect_address("info@example.com").await.unwrap();
    let all = w.shared.mailboxes.lock().unwrap().clone();
    assert_eq!((all.len(), all[0]["triage"].as_str()), (1, Some("all")));
    assert_ne!(all[0]["imap_password"].as_str(), Some(&*secret));

    // Given to a person, the mailbox's password stops working.
    let last = w.fake.password("info@example.com");
    admin.give_address("info@example.com", &person(PIA_ID)).await.unwrap();
    assert_ne!(w.fake.password("info@example.com"), last);
    assert_eq!(code(admin.connect_address("info@example.com").await.unwrap_err()), "connect-needs-team");
}

#[tokio::test]
async fn a_slow_service_leaves_nothing_half_done() {
    let (w, id) = World::with_domain("slow", None).await;
    let admin = w.client(ADMIN);
    w.fake.set_slow(true);
    let a = admin.create_address(&new(id, "info", team())).await.unwrap().address;
    assert_eq!((a.state.as_str(), a.login), ("pending", None));
    assert_eq!(code(admin.connect_address("info@example.com").await.unwrap_err()), "address-not-ready");
    w.fake.set_slow(false);

    // The address is there, the password takes longer: tiny-crm would
    // give up after a refused login, so the mailbox starts switched off.
    w.fake.set_slow(true);
    let a = admin.connect_address("info@example.com").await.unwrap();
    assert_eq!(a.holder.unwrap().mailbox.as_deref(), Some("waiting"));
    assert_eq!(w.shared.mailboxes.lock().unwrap()[0]["enabled"], false);
    w.fake.set_slow(false);
    let secret = w.fake.password("info@example.com");
    let a = admin.connect_address("info@example.com").await.unwrap();
    assert_eq!(a.holder.unwrap().mailbox.as_deref(), Some("connected"));
    assert_eq!(w.shared.mailboxes.lock().unwrap()[0]["enabled"], true);
    assert_eq!(w.fake.password("info@example.com"), secret, "switching it on needs no new password");
}

#[tokio::test]
async fn limits_and_refusals_are_explained() {
    let (w, id) = World::with_domain("limits", Some(1)).await;
    let mara = w.client(MARA);
    for (input, expected) in [
        (new(id, "", team()), "address-name-required"),
        (new(id, "a b", team()), "address-name-invalid"),
        (new(id, "ole@other.example", team()), "address-name-invalid"),
        (new(99, "ole", team()), "address-domain-required"),
        (new(id, "ole", GiveTo::default()), "holder-required"),
        (new(id, "ole", person(99)), "holder-required"),
        (new(id, "ole", person(GUEST_ID)), "holder-required"),
    ] {
        assert_eq!(code(mara.create_address(&input).await.unwrap_err()), expected, "{input:?}");
    }
    w.fake.withhold("old@example.com");
    assert_eq!(code(mara.create_address(&new(id, "old", team())).await.unwrap_err()), "address-withheld");
    mara.create_address(&new(id, "ole", person(OLE_ID))).await.unwrap();
    assert_eq!(code(mara.create_address(&new(id, "ole", person(PIA_ID))).await.unwrap_err()), "address-exists", "it stays Ole's");
    let form = [("name", "pia"), ("domain", &id.to_string()), ("holder", "5")];
    let (status, _, html) = w.form(MARA, "/addresses", &form).await;
    assert!(status == 422 && html.contains("pia@example.com wasn") && html.contains("value=\"pia\""), "{html}");
    let (_, html) = w.page(MARA, "/addresses", "en").await;
    assert!(html.contains("1 of 1 in use") && html.contains("https://billing.example/mail") && !html.contains("/addresses/new"), "{html}");

    assert_eq!(code(w.client(ADMIN).delete_domain(id).await.unwrap_err()), "domain-has-addresses");
    let (status, _, html) = w.form(MARA, "/addresses/ole@example.com/delete", &[("confirm", "pia@example.com")]).await;
    assert!(status == 422 && html.contains("Nothing was deleted"), "{html}");
    let (status, location, _) = w.form(MARA, "/addresses/ole@example.com/delete", &[("confirm", " OLE@example.com")]).await;
    assert_eq!((status, location.as_str()), (303, "/addresses"));
    assert!(mara.list_addresses().await.unwrap().addresses.is_empty());
    assert!(!w.page(OLE, "/", "en").await.1.contains("ole@example.com"));

    // No answer, an unknown contract, a lock-out.
    w.fake.set_down(true);
    let (status, html) = w.page(MARA, "/addresses", "de").await;
    assert!(status == 200 && html.contains("Der Maildienst ist gerade nicht erreichbar"), "{html}");
    w.fake.set_down(false);
    w.fake.set_contract(2);
    assert_eq!(code(mara.list_addresses().await.unwrap_err()), "not-offered");
    assert!(!w.page(ADMIN, "/domains/new", "en").await.1.contains("value=\"included\""));
    w.fake.set_contract(1);
    w.fake.remove_org("org");
    assert_eq!(mara.list_addresses().await.unwrap_err().status(), Some(503));
}

#[tokio::test]
async fn only_who_manages_addresses_sees_and_changes_them() {
    let (w, id) = World::with_domain("access", None).await;
    w.client(MARA).create_address(&new(id, "ole", person(OLE_ID))).await.unwrap();
    w.client(OLE).set_address_password("ole@example.com").await.unwrap();
    let secret = w.fake.password("ole@example.com");
    for token in [OLE, PIA, GUEST, STACK] {
        let c = w.client(token);
        assert!(c.list_addresses().await.is_err());
        assert!(c.create_address(&new(id, "x", team())).await.is_err());
        assert!(c.give_address("ole@example.com", &person(PIA_ID)).await.is_err());
        assert!(c.reset_address("ole@example.com").await.is_err());
        assert!(c.connect_address("ole@example.com").await.is_err());
        assert!(c.delete_address("ole@example.com").await.is_err());
        for path in ["/addresses", "/addresses/new"] {
            let (status, html) = w.page(token, path, "en").await;
            assert!(status >= 300 && !html.contains("ole@example.com"), "{path}: {status}");
        }
        for (path, body) in [
            ("/addresses", [("name", "x"), ("domain", "1"), ("holder", "team")]),
            ("/addresses/ole@example.com/give", [("holder", "5"), ("", ""), ("", "")]),
            ("/addresses/ole@example.com/reset", [("", ""); 3]),
            ("/addresses/ole@example.com/connect", [("", ""); 3]),
            ("/addresses/ole@example.com/delete", [("confirm", "ole@example.com"), ("", ""), ("", "")]),
        ] {
            let (status, location, _) = w.form(token, path, &body).await;
            assert!(status >= 300 && !location.starts_with("/addresses"), "{path}: {status} {location}");
        }
    }
    // Whether an address exists is nobody's business either.
    let (there, not_there) = (w.page(PIA, "/addresses/ole@example.com", "en").await, w.page(PIA, "/addresses/no@example.com", "en").await);
    assert_eq!(there, not_there);
    assert!(w.client(PIA).get_address("ole@example.com").await.is_err());
    // Managing addresses isn't setting up domains.
    assert!(w.client(MARA).list_domains().await.is_err());
    assert_eq!(w.client(MARA).list_addresses().await.unwrap().addresses.len(), 1);
    assert_eq!(w.fake.password("ole@example.com"), secret, "nothing any of them tried has done anything");
}

#[tokio::test]
async fn after_a_restore_everything_the_service_has_is_shown() {
    let (w, id) = World::with_domain("restore", None).await;
    w.client(ADMIN).create_address(&new(id, "ole", person(OLE_ID))).await.unwrap();
    w.client(OLE).set_address_password("ole@example.com").await.unwrap();
    let first = w.fake.password("ole@example.com");
    for table in ["holders", "domains"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}"))).execute(&w.state.pool).await.unwrap();
    }
    let a = w.client(MARA).list_addresses().await.unwrap().addresses.remove(0);
    assert_eq!((a.address.as_str(), a.holder, a.password.as_str()), ("ole@example.com", None, "set"));
    let (_, html) = w.page(MARA, "/addresses", "en").await;
    assert!(html.contains("Not given to anyone"), "{html}");
    w.client(MARA).give_address("ole@example.com", &person(PIA_ID)).await.unwrap();
    assert_ne!(w.fake.password("ole@example.com"), first, "whoever had it can't read on");
}

/// The service was set back to a time before the domain.
#[tokio::test]
async fn a_domain_the_service_lost_is_connected_again() {
    let (w, id) = World::with_domain("lost", Some(5)).await;
    w.fake.remove_org("org");
    w.fake.add_org("org", Some(5));
    w.fake.prove("org", "example.com");
    let admin = w.client(ADMIN);
    assert_eq!(code(admin.create_address(&new(id, "info", team())).await.unwrap_err()), "domain-not-ready");
    admin.check_domain(id).await.unwrap();
    admin.create_address(&new(id, "info", team())).await.unwrap();
    assert_eq!(admin.list_addresses().await.unwrap().addresses.len(), 1);
}

#[tokio::test]
async fn everyone_hears_once_that_the_addresses_end() {
    let (w, id) = World::with_domain("ends", None).await;
    w.client(ADMIN).create_address(&new(id, "ole", person(OLE_ID))).await.unwrap();
    w.client(ADMIN).create_address(&new(id, "info", team())).await.unwrap();
    addresses::run_due(&w.state).await.unwrap();
    assert!(w.shared.admin_notices.lock().unwrap().is_empty());
    w.fake.set_ends_at("org", Some("2027-03-01T00:00:00Z"));
    for _ in 0..3 {
        addresses::run_due(&w.state).await.unwrap();
    }
    assert_eq!(w.shared.admin_notices.lock().unwrap().len(), 1);
    assert_eq!(w.told(OLE_ID), ["ole@example.com is now yours", "Your email addresses are going to end"]);
    let (_, html) = w.page(OLE, "/addresses/ole@example.com", "de").await;
    assert!(html.contains("zusammen mit ihren Mails gelöscht") && html.contains("2027"), "{html}");
    // Another date is news.
    w.fake.set_ends_at("org", Some("2027-04-01T00:00:00Z"));
    addresses::run_due(&w.state).await.unwrap();
    assert_eq!(w.told(OLE_ID).len(), 3);
}

#[tokio::test]
async fn sending_that_was_stopped_is_pointed_out() {
    let (w, id) = World::with_domain("spam", None).await;
    w.client(ADMIN).create_address(&new(id, "ole", person(OLE_ID))).await.unwrap();
    w.fake.stop_sending("ole@example.com");
    let (_, html) = w.page(OLE, "/addresses/ole@example.com", "en").await;
    assert!(html.contains("Can") && html.contains("stopped it from sending"), "{html}");
}

#[tokio::test]
async fn without_a_service_there_are_no_such_pages() {
    let w = World::start("none", None).await;
    let state = AppState { provisioner: None, ..w.state.clone() };
    let (addr, _h) = tiny_mail::spawn_ephemeral(state.clone()).await.unwrap();
    for path in ["/addresses", "/addresses/new", "/addresses/a@example.com", "/api/v1/addresses"] {
        assert_eq!(w.http.get(format!("http://{addr}{path}")).send().await.unwrap().status(), 404, "{path}");
    }
    let html = w.http.get(format!("http://{addr}/domains/new")).send().await.unwrap().text().await.unwrap();
    assert!(!html.contains("included") && !html.contains("/addresses"), "{html}");
    let refused = service::create(&state, &included("example.com"), "x").await.unwrap_err();
    assert!(refused.to_string().contains("included"), "{refused}");
}
