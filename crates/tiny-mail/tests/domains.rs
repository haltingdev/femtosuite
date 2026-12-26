//! The domain assistant end to end (ADR 77): adding a domain, what the
//! pages and the API say about its records, who may, and the background
//! check with its notice to the admins. DNS and tiny-auth are fakes.

use std::sync::{Arc, Mutex};

use axum::http::{HeaderMap, StatusCode};
use jiff::{SignedDuration, Timestamp};
use serde_json::{json, Value};
use tiny_mail::{service, AppState};
use tiny_mail_client::api::*;
use tiny_mail_client::TinyMailClient;
use tiny_mail_core::domain::FakeDns;

const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
/// Member of a group holding `mail.domains.manage`.
const MARA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OLE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const GUEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
const STACK: &str = "test-stack-secret-0123456789-0123456789";

#[derive(Clone, Default)]
struct Notices {
    got: Arc<Mutex<Vec<Value>>>,
    down: Arc<Mutex<bool>>,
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

async fn fake_auth(notices: Notices) -> String {
    use axum::routing::{get, post};
    async fn session(headers: HeaderMap) -> Result<axum::Json<Value>, StatusCode> {
        let (id, role, caps) = match bearer(&headers) {
            ADMIN => (1, "admin", vec![]),
            MARA => (2, "member", vec!["mail.domains.manage"]),
            OLE => (3, "member", vec![]),
            GUEST => (4, "guest", vec![]),
            _ => return Err(StatusCode::UNAUTHORIZED),
        };
        Ok(axum::Json(json!({"user": {"id": id, "email": format!("u{id}@example.com"), "name": format!("User {id}"), "role": role,
            "created_at": "2026-01-01T00:00:00Z", "groups": [], "capabilities": caps}, "expires_at": "2099-01-01T00:00:00Z"})))
    }
    let notice = move |headers: HeaderMap, axum::Json(body): axum::Json<Value>| {
        let notices = notices.clone();
        async move {
            if bearer(&headers) != STACK {
                return Err(StatusCode::UNAUTHORIZED);
            }
            if *notices.down.lock().unwrap() {
                return Err(StatusCode::SERVICE_UNAVAILABLE);
            }
            notices.got.lock().unwrap().push(body);
            Ok(axum::Json(json!({"sent": 1})))
        }
    };
    serve(axum::Router::new().route("/api/v1/session", get(session)).route("/api/v1/admin-notice", post(notice))).await
}

struct World {
    base: String,
    http: reqwest::Client,
    dns: FakeDns,
    state: AppState,
    notices: Notices,
}

impl World {
    async fn start(name: &str) -> World {
        let notices = Notices::default();
        let auth_url = fake_auth(notices.clone()).await;
        let db = std::env::temp_dir().join(format!("tiny-mail-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&db);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", db.display()), tiny_mail::migrator()).await.unwrap();
        let dns = FakeDns::default();
        let auth = tiny_auth_client::AuthClient::new(&auth_url, &auth_url).with_stack_secret(STACK);
        let state = AppState::new(pool, Arc::new(dns.clone())).with_auth(auth.clone());
        let (addr, _h) = tiny_mail::spawn_ephemeral_with_auth(state.clone(), auth).await.unwrap();
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        World { base: format!("http://{addr}"), http, dns, state, notices }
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

    /// Everything a Fastmail domain needs.
    fn set_all(&self, domain: &str) {
        self.dns.set_mx(domain, &[(10, "in1-smtp.messagingengine.com."), (20, "in2-smtp.messagingengine.com.")]);
        self.dns.set_txt(domain, &["v=spf1 include:spf.messagingengine.com ~all"]);
        self.dns.set_txt(&format!("_dmarc.{domain}"), &["v=DMARC1; p=none"]);
        for n in 1..=3 {
            self.dns.set_cname(&format!("fm{n}._domainkey.{domain}"), &format!("fm{n}.{domain}.dkim.fmhosted.com."));
        }
    }

    fn notices(&self) -> Vec<Value> {
        self.notices.got.lock().unwrap().clone()
    }
}

fn domain(name: &str, provider: &str) -> NewDomain {
    NewDomain { name: name.into(), setup: Setup { provider: provider.into(), ..Default::default() } }
}

fn states(d: &Domain) -> Vec<(&str, &str)> {
    d.checks.iter().map(|c| (c.purpose.as_str(), c.state.as_str())).collect()
}

fn code(e: tiny_core::http::ApiError) -> String {
    match e {
        tiny_core::http::ApiError::Status { body, .. } => {
            serde_json::from_str::<Value>(&body).unwrap()["code"].as_str().unwrap_or_default().to_string()
        }
        other => panic!("{other}"),
    }
}

#[tokio::test]
async fn a_domain_from_nothing_to_connected() {
    let w = World::start("setup").await;
    let mara = w.client(MARA);

    let d = mara.create_domain(&domain(" Example.COM. ", "fastmail")).await.unwrap();
    assert_eq!((d.name.as_str(), d.status.as_str(), d.delivery.as_str()), ("example.com", STATUS_SETUP, "nowhere"));
    assert_eq!(
        states(&d),
        [("receiving", "missing"), ("spf", "missing"), ("dkim", "missing"), ("dkim", "missing"), ("dkim", "missing"), ("dmarc", "missing")]
    );
    assert_eq!(d.checks[2].set[0].value, "fm1.example.com.dkim.fmhosted.com");
    assert_eq!(d.checks[2].name, "fm1._domainkey.example.com");

    let (status, html) = w.page(MARA, &format!("/domains/{}", d.id), "en").await;
    assert_eq!(status, 200);
    assert!(html.contains("Being set up") && html.contains("data-copy=\"@\"") && html.contains("data-copy=\"fm1._domainkey\""), "{html}");
    assert!(html.find("Permitted senders").unwrap() < html.find("Receiving mail").unwrap(), "receiving comes last");
    assert!(html.contains("imap.fastmail.com"));

    w.set_all("example.com");
    let (status, location, _) = w.form(MARA, &format!("/domains/{}/check", d.id), &[]).await;
    assert_eq!((status, location), (303, format!("/domains/{}", d.id)));
    let d = mara.get_domain(d.id).await.unwrap();
    assert_eq!((d.status.as_str(), d.delivery.as_str()), (STATUS_CONNECTED, "here"));
    assert!(d.connected_at.is_some());

    let (_, html) = w.page(MARA, "/domains", "de").await;
    assert!(html.contains("example.com") && html.contains("Verbunden") && html.contains("Fastmail"), "{html}");

    mara.delete_domain(d.id).await.unwrap();
    assert!(mara.list_domains().await.unwrap().is_empty());
}

#[tokio::test]
async fn mail_that_arrives_elsewhere_is_pointed_out() {
    let w = World::start("elsewhere").await;
    w.dns.set_mx("example.com", &[(10, "mx.old.example.")]);
    w.dns.set_txt("example.com", &["v=spf1 include:shop.example -all"]);
    let d = w.client(ADMIN).create_domain(&domain("example.com", "ionos")).await.unwrap();
    assert_eq!(d.delivery, "elsewhere");
    let spf = d.checks.iter().find(|c| c.purpose == "spf").unwrap();
    assert_eq!(spf.set[0].value, "v=spf1 include:shop.example include:_spf-eu.ionos.com -all", "the shop may still send");

    let (_, html) = w.page(ADMIN, &format!("/domains/{}", d.id), "de").await;
    assert!(html.contains("empfängt ihre Mails bisher woanders") && html.contains("mx.old.example"), "{html}");
}

#[tokio::test]
async fn another_provider_with_pasted_records() {
    let w = World::start("other").await;
    let form = [
        ("name", "müller.example"),
        ("provider", "other"),
        ("mx", "mx1.mail.example\r\nmx2.mail.example"),
        ("spf", "v=spf1 include:spf.mail.example ~all"),
        ("dkim", "key1 CNAME key1.mail.example."),
    ];
    let (status, location, body) = w.form(MARA, "/domains", &form).await;
    assert_eq!(status, 303, "{body}");
    let id: i64 = location.rsplit('/').next().unwrap().parse().unwrap();
    let d = w.client(MARA).get_domain(id).await.unwrap();
    assert_eq!((d.name.as_str(), d.display_name.as_str()), ("xn--mller-kva.example", "müller.example"));
    assert_eq!(
        d.setup.mx,
        [MxRecord { priority: 10, host: "mx1.mail.example".into() }, MxRecord { priority: 20, host: "mx2.mail.example".into() }]
    );
    assert_eq!(d.setup.spf, ["include:spf.mail.example"]);
    assert_eq!(d.setup.dkim, [DkimRecord { name: "key1._domainkey".into(), kind: "cname".into(), value: "key1.mail.example".into() }]);

    // The form shows them again, and changing them starts over.
    let (_, html) = w.page(MARA, &format!("/domains/{id}/edit"), "en").await;
    assert!(html.contains("10 mx1.mail.example") && html.contains("key1._domainkey CNAME key1.mail.example"), "{html}");
    let (status, _, _) = w.form(MARA, &format!("/domains/{id}/edit"), &[("provider", "google"), ("mx", "left over")]).await;
    assert_eq!(status, 303, "what the provider doesn't ask for isn't read");
    let d = w.client(MARA).get_domain(id).await.unwrap();
    assert_eq!(d.setup, Setup { provider: "google".into(), ..Default::default() });
    let (_, html) = w.page(MARA, &format!("/domains/{id}"), "en").await;
    assert!(html.contains("signing keys for this domain have not been entered"), "{html}");
}

#[tokio::test]
async fn wrong_input_is_explained_and_kept() {
    let w = World::start("input").await;
    let (status, _, html) = w.form(MARA, "/domains", &[("name", "me@example.com"), ("provider", "fastmail")]).await;
    assert_eq!(status, 422);
    assert!(html.contains("is not a domain that can receive mail") && html.contains("value=\"me@example.com\""), "{html}");
    let (status, _, html) =
        w.form(MARA, "/domains", &[("name", "example.com"), ("provider", "other"), ("mx", "<script>"), ("spf", "include:a.example")]).await;
    assert_eq!(status, 422);
    assert!(!html.contains("<script>") && html.contains("is not a mail server"), "{html}");

    let mara = w.client(MARA);
    let mut other = domain("example.com", "other");
    assert_eq!(code(mara.create_domain(&domain("example.com", "")).await.unwrap_err()), "provider-required");
    assert_eq!(code(mara.create_domain(&domain("example.com", "nobody")).await.unwrap_err()), "provider-unknown");
    assert_eq!(code(mara.create_domain(&other).await.unwrap_err()), "mx-required");
    other.setup.mx = vec![MxRecord { priority: 1, host: "mx.mail.example".into() }];
    assert_eq!(code(mara.create_domain(&other).await.unwrap_err()), "spf-required");
    other.setup.spf = vec!["-all".into()];
    assert_eq!(code(mara.create_domain(&other).await.unwrap_err()), "spf-invalid");
    mara.create_domain(&domain("example.com", "fastmail")).await.unwrap();
    assert_eq!(code(mara.create_domain(&domain("EXAMPLE.com", "google")).await.unwrap_err()), "domain-exists");
}

#[tokio::test]
async fn only_who_may_set_up_domains_sees_them() {
    let w = World::start("access").await;
    let d = w.client(ADMIN).create_domain(&domain("example.com", "fastmail")).await.unwrap();
    let one = format!("/domains/{}", d.id);
    for token in [OLE, GUEST, STACK] {
        for path in
            ["/api/v1/domains", "/api/v1/providers", &format!("/api/v1{one}"), "/domains", "/domains/new", &one, &format!("{one}/edit")]
        {
            let (status, body) = w.page(token, path, "en").await;
            assert!((300..500).contains(&status) && !body.contains("example.com"), "{path}: {status}");
        }
        for path in ["/domains".to_string(), format!("{one}/edit"), format!("{one}/check"), format!("{one}/delete")] {
            // Guests and the stack are sent away, members refused; never on to a domain.
            let (status, location, _) = w.form(token, &path, &[("name", "b.example"), ("provider", "google")]).await;
            assert!(status >= 300 && !location.starts_with("/domains"), "{path}: {status} {location}");
        }
        assert!(w.client(token).delete_domain(d.id).await.is_err());
        assert!(w.client(token).check_domain(d.id).await.is_err());
        assert!(w.client(token).update_domain(d.id, &d.setup).await.is_err());
        assert!(w.client(token).create_domain(&domain("b.example", "fastmail")).await.is_err());
    }
    let (status, html) = w.page(OLE, "/", "en").await;
    assert!(status == 200 && html.contains("nothing here for you yet") && !html.contains("href=\"/domains\""), "{html}");
    assert_eq!(w.page(MARA, "/", "en").await.0, 303);
    let left = w.client(MARA).list_domains().await.unwrap();
    assert_eq!(left, [d], "nothing any of them tried has done anything");
}

#[tokio::test]
async fn admins_hear_once_when_a_record_is_gone() {
    let w = World::start("notice").await;
    w.set_all("example.com");
    let d = w.client(ADMIN).create_domain(&domain("example.com", "fastmail")).await.unwrap();
    assert_eq!(d.status, STATUS_CONNECTED);
    let start = Timestamp::now();
    let at = |minutes: i64| start + SignedDuration::from_mins(minutes);
    let day = 24 * 60;

    assert_eq!(service::run_due(&w.state, at(60)).await.unwrap(), 0, "once a day is enough");
    // A resolver that is down is no news, whatever was there before.
    w.dns.set_failing(true);
    assert_eq!(service::run_due(&w.state, at(day + 1)).await.unwrap(), 1);
    assert_eq!(w.client(ADMIN).get_domain(d.id).await.unwrap().status, STATUS_CONNECTED);
    w.dns.set_failing(false);

    w.dns.set_txt("example.com", &["some other record"]);
    assert_eq!(service::run_due(&w.state, at(day + 32)).await.unwrap(), 1, "sooner after a failed lookup");
    let broken = w.client(ADMIN).get_domain(d.id).await.unwrap();
    assert_eq!(broken.status, STATUS_BROKEN);
    assert!(w.notices().is_empty(), "it may be a moment's work");

    // tiny-auth is down at first; then the notice goes out, once.
    *w.notices.down.lock().unwrap() = true;
    assert_eq!(service::run_due(&w.state, at(day + 63)).await.unwrap(), 1);
    *w.notices.down.lock().unwrap() = false;
    assert_eq!(service::run_due(&w.state, at(day + 94)).await.unwrap(), 1);
    let notices = w.notices();
    assert_eq!(notices.len(), 1);
    let texts = notices[0]["texts"].as_array().unwrap();
    let de = texts.iter().find(|t| t["locale"] == "de").unwrap();
    let body = de["body"].as_str().unwrap();
    assert!(body.contains("(SPF)") && !body.contains("(MX)") && body.contains(&format!("/domains/{}", d.id)), "{body}");
    assert!(texts.iter().any(|t| t["locale"] == "en" && t["subject"] == "The DNS records of example.com need attention"));

    assert_eq!(service::run_due(&w.state, at(day + 125)).await.unwrap(), 0);
    assert_eq!(service::run_due(&w.state, at(2 * day + 100)).await.unwrap(), 1);
    assert_eq!(w.notices().len(), 1, "nobody needs the same mail every day");

    // Another record goes too: that is news. Then all is well again.
    w.dns.set_mx("example.com", &[(10, "mx.elsewhere.example.")]);
    for minutes in [3 * day + 101, 3 * day + 132] {
        service::run_due(&w.state, at(minutes)).await.unwrap();
    }
    assert_eq!(w.notices().len(), 2);
    w.set_all("example.com");
    service::run_due(&w.state, at(5 * day)).await.unwrap();
    assert_eq!(w.client(ADMIN).get_domain(d.id).await.unwrap().status, STATUS_CONNECTED);
    assert_eq!(w.notices().len(), 2);
}

#[tokio::test]
async fn a_domain_being_set_up_is_looked_at_often_and_nobody_is_told() {
    let w = World::start("often").await;
    w.set_all("example.com");
    w.dns.set_mx("example.com", &[]);
    let d = w.client(ADMIN).create_domain(&domain("example.com", "fastmail")).await.unwrap();
    let start = Timestamp::now();
    let at = |minutes: i64| start + SignedDuration::from_mins(minutes);
    assert_eq!(service::run_due(&w.state, at(10)).await.unwrap(), 0);
    // SPF was right and goes again while the MX isn't set yet.
    w.dns.set_txt("example.com", &[]);
    for minutes in [31, 62, 93] {
        assert_eq!(service::run_due(&w.state, at(minutes)).await.unwrap(), 1);
    }
    assert_eq!(w.client(ADMIN).get_domain(d.id).await.unwrap().status, STATUS_SETUP);
    assert!(w.notices().is_empty());
    // After a week without a change, daily is enough.
    let week = 7 * 24 * 60;
    assert_eq!(service::run_due(&w.state, at(week + 5)).await.unwrap(), 1);
    assert_eq!(service::run_due(&w.state, at(week + 60)).await.unwrap(), 0);
}
