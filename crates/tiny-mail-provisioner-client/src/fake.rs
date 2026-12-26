//! A service in memory that behaves as the contract says. It creates no
//! mailboxes; tests turn its knobs through [`Fake`].

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tiny_mail_provisioner_api::*;

#[derive(Clone)]
struct FakeAddress {
    data: Address,
    /// The last one set, for tests to compare.
    secret: Option<String>,
}

#[derive(Clone, Default)]
struct FakeDomain {
    ready: bool,
    addresses: BTreeMap<String, FakeAddress>,
}

#[derive(Default)]
struct Org {
    limit: Option<u32>,
    ends_at: Option<String>,
    domains: BTreeMap<String, FakeDomain>,
}

#[derive(Default)]
struct Inner {
    orgs: HashMap<String, Org>,
    /// Token and domain whose ownership record is in DNS.
    proofs: BTreeSet<(String, String)>,
    withheld: BTreeSet<String>,
    contract: u32,
    down: bool,
    slow: bool,
    /// Every domain counts as proven at the first check.
    trusting: bool,
    requests: usize,
}

/// The service's state, shared with the running server.
#[derive(Clone)]
pub struct Fake {
    inner: Arc<Mutex<Inner>>,
}

impl Default for Fake {
    fn default() -> Self {
        Self { inner: Arc::new(Mutex::new(Inner { contract: CONTRACT, ..Default::default() })) }
    }
}

impl Fake {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn address(&self, address: &str, change: impl FnOnce(&mut FakeAddress)) {
        let (name, domain) = address.split_once('@').unwrap_or_default();
        let mut inner = self.lock();
        if let Some(a) = inner.orgs.values_mut().find_map(|o| o.domains.get_mut(domain)?.addresses.get_mut(name)) {
            change(a);
        }
    }

    /// Let an org in, with this many addresses.
    pub fn add_org(&self, token: &str, limit: Option<u32>) {
        self.lock().orgs.entry(token.into()).or_default().limit = limit;
    }

    /// Lock an org out.
    pub fn remove_org(&self, token: &str) {
        self.lock().orgs.remove(token);
    }

    pub fn set_ends_at(&self, token: &str, ends_at: Option<&str>) {
        if let Some(org) = self.lock().orgs.get_mut(token) {
            org.ends_at = ends_at.map(String::from);
        }
    }

    /// The org has put its ownership record into DNS.
    pub fn prove(&self, token: &str, domain: &str) {
        self.lock().proofs.insert((token.into(), domain.into()));
    }

    pub fn trust_everyone(&self) {
        self.lock().trusting = true;
    }

    pub fn withhold(&self, address: &str) {
        self.lock().withheld.insert(address.into());
    }

    pub fn set_down(&self, down: bool) {
        self.lock().down = down;
    }

    pub fn set_contract(&self, version: u32) {
        self.lock().contract = version;
    }

    /// While slow, new addresses, passwords and deletions stay pending.
    pub fn set_slow(&self, slow: bool) {
        let mut inner = self.lock();
        inner.slow = slow;
        if slow {
            return;
        }
        for d in inner.orgs.values_mut().flat_map(|o| o.domains.values_mut()) {
            d.addresses.retain(|_, a| a.data.state != STATE_DELETING);
            for a in d.addresses.values_mut().map(|a| &mut a.data) {
                if a.state == STATE_PENDING {
                    (a.state, a.reason, a.login) = (STATE_READY.into(), None, Some(a.address.clone()));
                }
                if a.password == PASSWORD_PENDING {
                    a.password = PASSWORD_SET.into();
                }
            }
        }
    }

    pub fn stop_sending(&self, address: &str) {
        self.address(address, |a| (a.data.sending, a.data.reason) = (false, Some(REASON_SPAM.into())));
    }

    pub fn password(&self, address: &str) -> Option<String> {
        let mut found = None;
        self.address(address, |a| found = a.secret.clone());
        found
    }

    pub fn requests(&self) -> usize {
        self.lock().requests
    }

    pub fn router(&self) -> Router {
        Router::new()
            .route("/v1/status", get(status))
            .route("/v1/domains", get(domains))
            .route("/v1/domains/{domain}", put(connect).get(domain).delete(disconnect))
            .route("/v1/domains/{domain}/check", post(check))
            .route("/v1/domains/{domain}/addresses", get(addresses))
            .route("/v1/domains/{domain}/addresses/{name}", put(create).delete(delete))
            .route("/v1/domains/{domain}/addresses/{name}/password", put(set_password))
            .with_state(self.clone())
    }

    /// Serve on a free local port; returns the URL.
    pub async fn serve(&self) -> std::io::Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let app = self.router();
        tokio::spawn(async move { axum::serve(listener, app).await });
        Ok(url)
    }

    /// Everything a request needs: the service is up and knows the token.
    fn enter(&self, headers: &HeaderMap) -> Result<(MutexGuard<'_, Inner>, String), Refusal> {
        let mut inner = self.lock();
        inner.requests += 1;
        if inner.down {
            return Err(Refusal(StatusCode::SERVICE_UNAVAILABLE, ERR_UNAVAILABLE));
        }
        let token = headers.get("authorization").and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or_default();
        if !inner.orgs.contains_key(token) {
            return Err(Refusal(StatusCode::UNAUTHORIZED, ERR_UNAUTHORIZED));
        }
        Ok((inner, token.to_string()))
    }
}

struct Refusal(StatusCode, &'static str);

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (self.0, Json(ErrorBody { error: self.1.into() })).into_response()
    }
}

const NOT_FOUND: Refusal = Refusal(StatusCode::NOT_FOUND, ERR_NOT_FOUND);
const INVALID: Refusal = Refusal(StatusCode::UNPROCESSABLE_ENTITY, ERR_INVALID);

type Answer<T> = Result<Json<T>, Refusal>;

impl Inner {
    fn org(&mut self, token: &str) -> Result<&mut Org, Refusal> {
        self.orgs.get_mut(token).ok_or(NOT_FOUND)
    }

    fn domain(&mut self, token: &str, name: &str) -> Result<&mut FakeDomain, Refusal> {
        self.org(token)?.domains.get_mut(name).ok_or(NOT_FOUND)
    }

    /// Whether the org's proof is there, and nobody else's was first.
    fn look(&mut self, token: &str, name: &str) -> Result<(), Refusal> {
        self.domain(token, name)?;
        if !self.trusting && !self.proofs.contains(&(token.to_string(), name.to_string())) {
            return Ok(());
        }
        if self.orgs.iter().any(|(t, o)| t != token && o.domains.get(name).is_some_and(|d| d.ready)) {
            return Err(Refusal(StatusCode::CONFLICT, ERR_DOMAIN_TAKEN));
        }
        self.domain(token, name)?.ready = true;
        Ok(())
    }

    fn show(&mut self, token: &str, name: &str) -> Result<Domain, Refusal> {
        let ready = self.domain(token, name)?.ready;
        let record = |purpose: &str, kind: &str, name: String, priority, value: String| Record {
            purpose: purpose.into(),
            kind: kind.into(),
            name,
            priority,
            value,
        };
        // Differs per org, and says nothing about its token.
        let proof = token.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
        let mut records = vec![record(PURPOSE_OWNERSHIP, "TXT", format!("_mail-check.{name}"), None, format!("proof-{proof:08x}"))];
        if ready {
            records.push(record(PURPOSE_RECEIVING, "MX", name.into(), Some(5), "mx.provider.example".into()));
            records.push(record(PURPOSE_SPF, "TXT", name.into(), None, "v=spf1 include:spf.provider.example ~all".into()));
            records.push(record(PURPOSE_DKIM, "CNAME", format!("k1._domainkey.{name}"), None, "k1.provider.example".into()));
        }
        let server = |port| Some(Server { host: "mail.provider.example".into(), port, security: "tls".into() });
        Ok(Domain {
            name: name.into(),
            state: if ready { STATE_READY } else { STATE_PENDING }.into(),
            reason: (!ready).then(|| REASON_OWNERSHIP.into()),
            records,
            imap: server(993),
            smtp: server(465),
            webmail_url: Some("https://webmail.provider.example/".into()),
        })
    }
}

async fn status(State(fake): State<Fake>, headers: HeaderMap) -> Answer<Status> {
    let (mut inner, token) = fake.enter(&headers)?;
    let contract = inner.contract;
    let org = inner.org(&token)?;
    Ok(Json(Status {
        contract,
        addresses: Quota { limit: org.limit, used: used(org) },
        more_url: Some("https://billing.example/mail".into()),
        ends_at: org.ends_at.clone(),
    }))
}

fn used(org: &Org) -> u32 {
    let n = org.domains.values().flat_map(|d| d.addresses.values()).filter(|a| a.data.state != STATE_FAILED).count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

async fn domains(State(fake): State<Fake>, headers: HeaderMap) -> Answer<Vec<Domain>> {
    let (mut inner, token) = fake.enter(&headers)?;
    let names: Vec<String> = inner.org(&token)?.domains.keys().cloned().collect();
    names.iter().map(|n| inner.show(&token, n)).collect::<Result<_, _>>().map(Json)
}

async fn connect(State(fake): State<Fake>, headers: HeaderMap, Path(name): Path<String>) -> Answer<Domain> {
    let (mut inner, token) = fake.enter(&headers)?;
    if !name.contains('.') || name != name.to_lowercase() {
        return Err(INVALID);
    }
    inner.org(&token)?.domains.entry(name.clone()).or_default();
    inner.show(&token, &name).map(Json)
}

async fn domain(State(fake): State<Fake>, headers: HeaderMap, Path(name): Path<String>) -> Answer<Domain> {
    let (mut inner, token) = fake.enter(&headers)?;
    inner.show(&token, &name).map(Json)
}

async fn check(State(fake): State<Fake>, headers: HeaderMap, Path(name): Path<String>) -> Answer<Domain> {
    let (mut inner, token) = fake.enter(&headers)?;
    inner.look(&token, &name)?;
    inner.show(&token, &name).map(Json)
}

async fn disconnect(State(fake): State<Fake>, headers: HeaderMap, Path(name): Path<String>) -> Result<StatusCode, Refusal> {
    let (mut inner, token) = fake.enter(&headers)?;
    if !inner.domain(&token, &name)?.addresses.is_empty() {
        return Err(Refusal(StatusCode::CONFLICT, ERR_DOMAIN_HAS_ADDRESSES));
    }
    inner.org(&token)?.domains.remove(&name);
    inner.proofs.remove(&(token, name));
    Ok(StatusCode::NO_CONTENT)
}

async fn addresses(State(fake): State<Fake>, headers: HeaderMap, Path(domain): Path<String>) -> Answer<Vec<Address>> {
    let (mut inner, token) = fake.enter(&headers)?;
    Ok(Json(inner.domain(&token, &domain)?.addresses.values().map(|a| a.data.clone()).collect()))
}

async fn create(State(fake): State<Fake>, headers: HeaderMap, Path((domain, name)): Path<(String, String)>) -> Answer<Address> {
    let (mut inner, token) = fake.enter(&headers)?;
    let address = format!("{name}@{domain}");
    let (slow, withheld) = (inner.slow, inner.withheld.contains(&address));
    let org = inner.org(&token)?;
    let full = org.limit.is_some_and(|l| used(org) >= l);
    let d = org.domains.get_mut(&domain).ok_or(NOT_FOUND)?;
    if let Some(a) = d.addresses.get(&name).filter(|a| a.data.state != STATE_FAILED) {
        return Ok(Json(a.data.clone()));
    }
    if !is_valid_name(&name) {
        return Err(INVALID);
    }
    if !d.ready {
        return Err(Refusal(StatusCode::CONFLICT, ERR_DOMAIN_NOT_READY));
    }
    if withheld {
        return Err(Refusal(StatusCode::CONFLICT, ERR_ADDRESS_WITHHELD));
    }
    if full {
        return Err(Refusal(StatusCode::FORBIDDEN, ERR_LIMIT_REACHED));
    }
    let data = Address {
        login: (!slow).then(|| address.clone()),
        state: if slow { STATE_PENDING } else { STATE_READY }.into(),
        reason: slow.then(|| REASON_WAITING.into()),
        password: PASSWORD_NONE.into(),
        sending: true,
        name: name.clone(),
        address,
    };
    d.addresses.insert(name, FakeAddress { data: data.clone(), secret: None });
    Ok(Json(data))
}

async fn set_password(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Path((domain, name)): Path<(String, String)>,
    Json(body): Json<SetPassword>,
) -> Answer<Address> {
    let (mut inner, token) = fake.enter(&headers)?;
    let slow = inner.slow;
    let a = inner.domain(&token, &domain)?.addresses.get_mut(&name).ok_or(NOT_FOUND)?;
    if !is_valid_password(&body.password) {
        return Err(INVALID);
    }
    a.secret = Some(body.password);
    a.data.password = if slow { PASSWORD_PENDING } else { PASSWORD_SET }.into();
    Ok(Json(a.data.clone()))
}

async fn delete(State(fake): State<Fake>, headers: HeaderMap, Path((domain, name)): Path<(String, String)>) -> Result<Response, Refusal> {
    let (mut inner, token) = fake.enter(&headers)?;
    let slow = inner.slow;
    let d = inner.domain(&token, &domain)?;
    let a = d.addresses.get_mut(&name).ok_or(NOT_FOUND)?;
    if slow {
        a.data.state = STATE_DELETING.into();
        return Ok(Json(a.data.clone()).into_response());
    }
    d.addresses.remove(&name);
    Ok(StatusCode::NO_CONTENT.into_response())
}
