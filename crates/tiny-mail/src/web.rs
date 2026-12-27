//! Server-rendered web UI: the domain assistant (ADR 77) and the email
//! addresses (ADR 82). Every form works without JavaScript.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_mail_api::*;

use crate::api::{address_manager, manager, person};
use crate::i18n::{tr, validation_err};
use crate::{addresses, caller, entry, presets, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/domains", get(domains).post(create))
        .route("/domains/new", get(new_domain))
        .route("/domains/{id}", get(domain_page))
        .route("/domains/{id}/edit", get(edit_domain).post(save))
        .route("/domains/{id}/check", post(check))
        .route("/domains/{id}/delete", post(delete))
        .route("/addresses", get(address_list).post(create_address))
        .route("/addresses/new", get(new_address))
        .route("/addresses/{address}", get(address_page))
        .route("/addresses/{address}/give", post(give_address))
        .route("/addresses/{address}/reset", post(reset_address))
        .route("/addresses/{address}/password", post(set_password))
        .route("/addresses/{address}/connect", post(connect_address))
        .route("/addresses/{address}/delete", post(delete_address))
        .route("/search", get(search_page))
        .route("/static/mail.js", get(mail_js))
}

struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

const DOMAINS: &str = "domains";
const ADDRESSES: &str = "addresses";

/// What the navigation offers this caller.
#[derive(Clone, Copy)]
struct Nav {
    domains: bool,
    addresses: bool,
}

fn nav(state: &AppState, c: &CallerExt) -> Nav {
    Nav { domains: manager(c).is_ok(), addresses: state.provisioner.is_some() && address_manager(c).is_ok() }
}

fn provider_name(tr: &Tr, id: &str) -> String {
    if id == INCLUDED_PROVIDER {
        return tr.t("provider-included");
    }
    presets::find(id).map_or_else(|| tr.t("provider-other"), |p| p.name.to_string())
}

fn status_class(status: &str) -> &'static str {
    match status {
        STATUS_CONNECTED => "is-success",
        STATUS_BROKEN => "is-invalid",
        _ => "is-warning",
    }
}

// ---- Home ----

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    own: Vec<OwnAddress>,
}

/// The mail program will be here. Until then: one's own addresses, else
/// what one may set up, or why there is nothing.
async fn home(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    if caller(&c).is_none() {
        return Err(AppError::Unauthorized("authentication required".into()));
    }
    let own = match person(&c) {
        Some(id) => addresses::mine(&state, id).await?,
        None => vec![],
    };
    let nav = nav(&state, &c);
    if own.is_empty() && nav.domains {
        return Ok(Redirect::to("/domains").into_response());
    }
    if own.is_empty() && nav.addresses {
        return Ok(Redirect::to("/addresses").into_response());
    }
    let own = own.into_iter().map(|a| OwnAddress { shown: display_address(&a), address: a }).collect();
    Ok(HtmlTemplate(HomeTemplate { tr: tr(&headers), nav, current: "", own }).into_response())
}

struct OwnAddress {
    address: String,
    shown: String,
}

fn display_address(address: &str) -> String {
    address.split_once('@').map_or_else(|| address.to_string(), |(n, d)| format!("{n}@{}", tiny_mail_core::domain::display(d)))
}

// ---- List ----

struct DomainRow {
    id: i64,
    name: String,
    provider: String,
    status_label: String,
    status_class: &'static str,
    checked: String,
}

#[derive(Template)]
#[template(path = "domains.html")]
struct DomainsTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    domains: Vec<DomainRow>,
}

async fn domains(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    manager(&c)?;
    let (tr, fmt) = (tr(&headers), Fmt::from_headers(&headers));
    let domains = service::list(&state)
        .await?
        .into_iter()
        .map(|d| DomainRow {
            id: d.id,
            provider: provider_name(&tr, &d.setup.provider),
            status_label: tr.t_enum("domain-status", &d.status),
            status_class: status_class(&d.status),
            checked: d.checked_at.map(|t| fmt.datetime(&t)).unwrap_or_default(),
            name: d.display_name,
        })
        .collect();
    Ok(HtmlTemplate(DomainsTemplate { tr, nav: nav(&state, &c), current: DOMAINS, domains }).into_response())
}

// ---- Add and change ----

#[derive(Debug, Default, Deserialize)]
struct DomainForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    provider: String,
    #[serde(default)]
    mx: String,
    #[serde(default)]
    spf: String,
    #[serde(default)]
    dkim: String,
}

impl DomainForm {
    /// What was typed for a field the provider doesn't ask for stays
    /// out, so it can't be wrong either.
    fn setup(&self) -> Result<Setup, ValidationError> {
        let asks = presets::asks(&self.provider).unwrap_or_default();
        let typed = |field: &str, text: &str| if asks.contains(&field) { text.to_string() } else { String::new() };
        Ok(Setup {
            provider: self.provider.clone(),
            mx: entry::mx(&typed("mx", &self.mx))?,
            spf: entry::spf(&typed("spf", &self.spf)),
            dkim: entry::dkim(&typed("dkim", &self.dkim))?,
        })
    }

    fn of(d: &Domain) -> DomainForm {
        DomainForm {
            name: d.display_name.clone(),
            provider: d.setup.provider.clone(),
            mx: entry::mx_text(&d.setup.mx),
            spf: d.setup.spf.join(" "),
            dkim: entry::dkim_text(&d.setup.dkim),
        }
    }
}

struct ProviderOption {
    id: &'static str,
    name: String,
    asks: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "domain_form.html")]
struct FormTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    /// `None` when adding.
    id: Option<i64>,
    form: DomainForm,
    providers: Vec<ProviderOption>,
    included: bool,
    error: String,
}

fn form_page(tr: Tr, page: FormPage, form: DomainForm, error: String) -> Response {
    let FormPage { nav, id, included } = page;
    let option = |id: &'static str, name: String| ProviderOption {
        id,
        name,
        asks: presets::asks(id).unwrap_or_default().join(" "),
        selected: form.provider == id,
    };
    let own = (included || form.provider == INCLUDED_PROVIDER).then(|| option(INCLUDED_PROVIDER, tr.t("provider-included")));
    let presets = presets::PRESETS.iter().map(|p| option(p.id, p.name.to_string()));
    let mut providers: Vec<ProviderOption> = own.into_iter().chain(presets).collect();
    providers.push(option(OTHER_PROVIDER, tr.t("provider-other")));
    let status = if error.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    (status, HtmlTemplate(FormTemplate { tr, nav, included, current: DOMAINS, id, form, providers, error })).into_response()
}

/// What went wrong, in the reader's language, where they can do
/// something about it; everything else stays an error.
fn explain(tr: &Tr, e: AppError) -> AppResult<String> {
    match e {
        AppError::BadRequestCode { .. } => Ok(e.localized(tr)),
        AppError::Unavailable(_) => Ok(tr.t("service-unavailable")),
        other => Err(other),
    }
}

/// What the form's page needs besides what was typed.
#[derive(Clone, Copy)]
struct FormPage {
    nav: Nav,
    /// `None` when adding.
    id: Option<i64>,
    /// Addresses can be created here.
    included: bool,
}

impl FormPage {
    async fn new(state: &AppState, c: &CallerExt, id: Option<i64>) -> FormPage {
        // While the service can't be reached it can't add a domain either.
        let offer = addresses::offer(state).await.ok().flatten();
        FormPage { nav: nav(state, c), id, included: offer.is_some_and(|o| o.limit != Some(0) || o.used > 0) }
    }
}

/// The page a form leads to: the domain, or the form again with what is wrong.
fn saved(result: AppResult<Domain>, tr: Tr, page: FormPage, form: DomainForm) -> AppResult<Response> {
    match result {
        Ok(d) => Ok(Redirect::to(&format!("/domains/{}", d.id)).into_response()),
        Err(e) => {
            let error = explain(&tr, e)?;
            Ok(form_page(tr, page, form, error))
        }
    }
}

async fn new_domain(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    manager(&c)?;
    let page = FormPage::new(&state, &c, None).await;
    let provider = if page.included { INCLUDED_PROVIDER.to_string() } else { String::new() };
    Ok(form_page(tr(&headers), page, DomainForm { provider, ..Default::default() }, String::new()))
}

async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<DomainForm>) -> AppResult<Response> {
    let by = manager(&c)?;
    let result = match form.setup() {
        Ok(setup) => service::create(&state, &NewDomain { name: form.name.clone(), setup }, &by).await,
        Err(e) => Err(validation_err(e)),
    };
    saved(result, tr(&headers), FormPage::new(&state, &c, None).await, form)
}

async fn edit_domain(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    manager(&c)?;
    let d = service::get(&state, id).await?;
    Ok(form_page(tr(&headers), FormPage::new(&state, &c, Some(id)).await, DomainForm::of(&d), String::new()))
}

async fn save(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<DomainForm>,
) -> AppResult<Response> {
    let by = manager(&c)?;
    let form = DomainForm { name: service::get(&state, id).await?.display_name, ..form };
    let result = match form.setup() {
        Ok(setup) => service::update(&state, id, &setup, &by).await,
        Err(e) => Err(validation_err(e)),
    };
    saved(result, tr(&headers), FormPage::new(&state, &c, Some(id)).await, form)
}

// ---- One domain ----

struct RecordView {
    /// What most DNS forms want: the part before the domain, or `@`.
    host: String,
    full_name: String,
    kind: String,
    priority: String,
    value: String,
}

struct CheckView {
    title: String,
    state_label: String,
    state_class: &'static str,
    text: String,
    set: Vec<RecordView>,
    remove: Vec<RecordView>,
}

struct ServerView {
    label: String,
    host: String,
    port: u16,
    security: String,
}

#[derive(Template)]
#[template(path = "domain.html")]
struct DomainTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    id: i64,
    name: String,
    provider: String,
    status_label: String,
    status_class: &'static str,
    /// What the status means and what comes next.
    summary: String,
    checked: String,
    /// Mail arrives somewhere else today.
    elsewhere: bool,
    dkim_open: bool,
    to_do: bool,
    checks: Vec<CheckView>,
    servers: Vec<ServerView>,
    webmail_url: String,
    /// What the service that creates the addresses is waiting for.
    service_note: String,
    /// Addresses can be created on this domain, by this caller.
    addresses_open: bool,
    /// Why something wasn't done.
    error: String,
}

fn server_views(tr: &Tr, imap: Option<MailServer>, smtp: Option<MailServer>) -> Vec<ServerView> {
    let view = |label: &str, s: Option<MailServer>| {
        s.map(|s| ServerView { label: tr.t(label), security: tr.t_enum("security", &s.security), host: s.host, port: s.port })
    };
    [view("server-imap", imap), view("server-smtp", smtp)].into_iter().flatten().collect()
}

/// The text for a reason code, or a general one for codes a newer
/// service may use.
fn reason_text(tr: &Tr, prefix: &str, reason: Option<&str>, known: &[&str]) -> String {
    let reason = reason.filter(|r| known.contains(r)).unwrap_or("other");
    tr.t_enum(prefix, reason)
}

fn record_view(domain: &str, r: DnsRecord) -> RecordView {
    let host = if r.name == domain { "@".to_string() } else { r.name.strip_suffix(&format!(".{domain}")).unwrap_or(&r.name).to_string() };
    RecordView { host, full_name: r.name, kind: r.kind, priority: r.priority.map(|p| p.to_string()).unwrap_or_default(), value: r.value }
}

fn check_view(tr: &Tr, domain: &str, c: RecordCheck) -> CheckView {
    CheckView {
        title: tr.t_enum("purpose", &c.purpose),
        state_label: tr.t_enum("record-state", &c.state),
        state_class: match c.state.as_str() {
            STATE_OK => "is-success",
            STATE_UNKNOWN => "is-closed",
            STATE_MISSING => "is-warning",
            _ => "is-invalid",
        },
        text: if c.state == STATE_UNKNOWN { tr.t("check-unknown") } else { tr.t(&format!("check-{}-{}", c.purpose, c.state)) },
        set: c.set.into_iter().map(|r| record_view(domain, r)).collect(),
        remove: c.remove.into_iter().map(|r| record_view(domain, r)).collect(),
    }
}

/// Whether the service may have news for someone opening the page.
fn wants_a_look(d: &Domain) -> bool {
    let waiting = d.service.as_ref().is_some_and(|s| s.state == "pending");
    let looked = d.checked_at.as_ref().and_then(|t| t.parse::<jiff::Timestamp>().ok());
    waiting && looked.is_none_or(|t| jiff::Timestamp::now().duration_since(t).as_secs() >= 60)
}

async fn domain_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    manager(&c)?;
    let mut d = service::get(&state, id).await?;
    if wants_a_look(&d) {
        d = service::check(&state, id, jiff::Timestamp::now()).await?;
    }
    Ok(show_domain(nav(&state, &c), &headers, d, String::new()))
}

fn show_domain(nav: Nav, headers: &HeaderMap, d: Domain, error: String) -> Response {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let (mut receiving, mut checks): (Vec<_>, Vec<_>) = d.checks.into_iter().partition(|c| c.purpose == PURPOSE_RECEIVING);
    // Receiving comes last: the addresses have to exist by then (M12).
    checks.append(&mut receiving);
    // Several DKIM keys in the same state are one thing to do.
    let mut grouped: Vec<RecordCheck> = Vec::new();
    for c in checks {
        match grouped.last_mut() {
            Some(last) if last.purpose == c.purpose && last.state == c.state => {
                last.set.extend(c.set);
                last.remove.extend(c.remove);
            }
            _ => grouped.push(c),
        }
    }
    let checks = grouped;
    let to_do = checks.iter().any(|c| !c.set.is_empty() || !c.remove.is_empty());
    let (imap, smtp, webmail_url) = match &d.service {
        Some(s) => (s.imap.clone(), s.smtp.clone(), s.webmail_url.clone().unwrap_or_default()),
        None => {
            let preset = presets::list().into_iter().find(|p| p.id == d.setup.provider);
            preset.map(|p| (p.imap, p.smtp, String::new())).unwrap_or_default()
        }
    };
    let servers = server_views(&tr, imap, smtp);
    let service_note = match &d.service {
        // The record for that is in the list below.
        Some(s) if s.state != "ready" && s.reason.as_deref() != Some("ownership") => {
            reason_text(&tr, "domain-service", s.reason.as_deref(), &["waiting", "by_hand", "provider_refused", "domain_taken"])
        }
        _ => String::new(),
    };
    let addresses_open = nav.addresses && d.service.as_ref().is_some_and(|s| s.state == "ready");
    let status = if error.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    let asks_dkim = presets::asks(&d.setup.provider).is_some_and(|a| a.contains(&"dkim"));
    let page = HtmlTemplate(DomainTemplate {
        nav,
        current: DOMAINS,
        id: d.id,
        provider: provider_name(&tr, &d.setup.provider),
        status_label: tr.t_enum("domain-status", &d.status),
        status_class: status_class(&d.status),
        summary: tr.t(&format!("domain-summary-{}", d.status)),
        checked: d.checked_at.map(|t| fmt.datetime(&t)).unwrap_or_default(),
        elsewhere: d.delivery == "elsewhere",
        dkim_open: asks_dkim && d.setup.dkim.is_empty(),
        to_do,
        checks: checks.into_iter().map(|c| check_view(&tr, &d.name, c)).collect(),
        servers,
        webmail_url,
        service_note,
        addresses_open,
        error,
        name: d.display_name,
        tr,
    });
    (status, page).into_response()
}

async fn check(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    manager(&c)?;
    service::check(&state, id, jiff::Timestamp::now()).await?;
    Ok(Redirect::to(&format!("/domains/{id}")))
}

async fn delete(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let by = manager(&c)?;
    match service::delete(&state, id, &by).await {
        Ok(()) => Ok(Redirect::to("/domains").into_response()),
        Err(e) => {
            let error = explain(&tr(&headers), e)?;
            Ok(show_domain(nav(&state, &c), &headers, service::get(&state, id).await?, error))
        }
    }
}

// ---- Addresses ----

struct AddressRow {
    address: String,
    shown: String,
    holder: String,
    state_label: String,
    state_class: &'static str,
}

/// The one thing to know about an address, for the list and its page.
fn address_state(tr: &Tr, a: &Address) -> (String, &'static str) {
    let (key, class) = match a.state.as_str() {
        "pending" => ("pending", "is-warning"),
        "failed" => ("failed", "is-invalid"),
        "deleting" => ("deleting", "is-closed"),
        "ready" if !a.sending => ("blocked", "is-invalid"),
        "ready" => match &a.holder {
            None => ("unassigned", "is-warning"),
            Some(h) if h.kind == HOLDER_PERSON && h.name.is_empty() => ("ready", "is-closed"),
            Some(h) if h.mailbox.as_deref().is_some_and(|m| m != "connected") => ("unconnected", "is-warning"),
            Some(_) if a.password == "none" => ("no-password", "is-warning"),
            Some(_) => ("ready", "is-success"),
        },
        _ => ("unknown", "is-closed"),
    };
    (tr.t_enum("address-state", key), class)
}

fn holder_name(tr: &Tr, holder: Option<&Holder>) -> String {
    match holder {
        None => tr.t("holder-none"),
        Some(h) if h.kind == HOLDER_TEAM => tr.t("holder-team"),
        Some(h) if h.name.is_empty() => tr.t("holder-unknown"),
        Some(h) => h.name.clone(),
    }
}

/// What the org may still create, and until when.
#[derive(Default)]
struct OfferView {
    used: String,
    full: bool,
    more_url: String,
    ends: String,
}

fn offer_view(tr: &Tr, fmt: &Fmt, o: &Offer) -> OfferView {
    let mut args = tiny_core::i18n::FluentArgs::new();
    args.set("used", o.used);
    args.set("limit", o.limit.unwrap_or_default());
    OfferView {
        used: tr.t_args(if o.limit.is_some() { "addresses-used-of" } else { "addresses-used" }, Some(&args)),
        full: o.limit.is_some_and(|l| o.used >= l),
        more_url: o.more_url.clone().unwrap_or_default(),
        ends: o.ends_at.as_ref().map(|t| tr.t_var("addresses-end", "time", fmt.datetime(t))).unwrap_or_default(),
    }
}

#[derive(Template)]
#[template(path = "addresses.html")]
struct AddressesTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    offer: OfferView,
    addresses: Vec<AddressRow>,
    /// Why there is no list.
    error: String,
}

/// These pages are only there with a service that creates addresses.
fn addresses_here(state: &AppState) -> AppResult<()> {
    state.provisioner.as_ref().map(|_| ()).ok_or_else(|| AppError::NotFound("this instance creates no addresses".into()))
}

async fn address_list(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    address_manager(&c)?;
    addresses_here(&state)?;
    let (tr, fmt, nav) = (tr(&headers), Fmt::from_headers(&headers), nav(&state, &c));
    let (offer, addresses, error) = match addresses::list(&state).await {
        Ok(l) => (offer_view(&tr, &fmt, &l.offer), l.addresses, String::new()),
        Err(e) => (OfferView::default(), vec![], explain(&tr, e)?),
    };
    let addresses = addresses
        .into_iter()
        .map(|a| {
            let (state_label, state_class) = address_state(&tr, &a);
            AddressRow {
                holder: holder_name(&tr, a.holder.as_ref()),
                address: a.address,
                shown: a.display_address,
                state_label,
                state_class,
            }
        })
        .collect();
    Ok(HtmlTemplate(AddressesTemplate { tr, nav, current: ADDRESSES, offer, addresses, error }).into_response())
}

struct Choice {
    value: String,
    label: String,
    selected: bool,
}

/// The team and everyone in it, for a select.
async fn holder_choices(state: &AppState, tr: &Tr, selected: &str) -> Vec<Choice> {
    let mut choices = vec![Choice { value: "team".into(), label: tr.t("holder-team-choice"), selected: selected == "team" }];
    for u in addresses::people(state).await.unwrap_or_default() {
        let (value, name) = (u.id.to_string(), addresses::person_name(&u));
        let label = if name == u.email { name } else { format!("{name} ({})", u.email) };
        choices.push(Choice { selected: value == selected, value, label });
    }
    choices
}

fn give_to(choice: &str) -> GiveTo {
    match choice.parse() {
        Ok(id) => GiveTo { kind: HOLDER_PERSON.into(), user_id: Some(id) },
        Err(_) => GiveTo { kind: choice.into(), user_id: None },
    }
}

#[derive(Debug, Default, Deserialize)]
struct AddressForm {
    #[serde(default)]
    name: String,
    #[serde(default)]
    domain: String,
    #[serde(default)]
    holder: String,
}

#[derive(Template)]
#[template(path = "address_form.html")]
struct AddressFormTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    form: AddressForm,
    domains: Vec<Choice>,
    holders: Vec<Choice>,
    error: String,
}

async fn address_form(state: &AppState, c: &CallerExt, tr: Tr, form: AddressForm, error: String) -> AppResult<Response> {
    let ready = |d: &Domain| d.service.as_ref().is_some_and(|s| s.state == "ready");
    let domains = service::list(state).await?.into_iter().filter(ready);
    let domains =
        domains.map(|d| Choice { selected: form.domain == d.id.to_string(), value: d.id.to_string(), label: d.display_name }).collect();
    let holders = holder_choices(state, &tr, &form.holder).await;
    let status = if error.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    let page = AddressFormTemplate { tr, nav: nav(state, c), current: ADDRESSES, form, domains, holders, error };
    Ok((status, HtmlTemplate(page)).into_response())
}

async fn new_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(form): Query<AddressForm>,
) -> AppResult<Response> {
    address_manager(&c)?;
    addresses_here(&state)?;
    address_form(&state, &c, tr(&headers), form, String::new()).await
}

/// On to the address, saying so when its person has to be told by hand.
fn to_address(address: &str, told: Option<bool>) -> Response {
    let untold = if told == Some(false) { "?told=no" } else { "" };
    Redirect::to(&format!("/addresses/{address}{untold}")).into_response()
}

async fn create_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(form): Form<AddressForm>,
) -> AppResult<Response> {
    let by = address_manager(&c)?;
    let input = NewAddress { domain_id: form.domain.parse().unwrap_or_default(), name: form.name.clone(), holder: give_to(&form.holder) };
    match addresses::create(&state, &input, &by).await {
        Ok(new) => Ok(to_address(&new.address.address, new.told)),
        Err(e) => {
            let tr = tr(&headers);
            let error = explain(&tr, e)?;
            address_form(&state, &c, tr, form, error).await
        }
    }
}

// ---- One address ----

#[derive(Template)]
#[template(path = "address.html")]
struct AddressTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    address: String,
    shown: String,
    holder: String,
    state_label: String,
    state_class: &'static str,
    summary: String,
    ends: String,
    error: String,
    untold: bool,
    /// The reader has this address.
    mine: bool,
    ready: bool,
    has_password: bool,
    /// The reader manages addresses.
    manages: bool,
    to_person: bool,
    to_team: bool,
    mailbox_text: String,
    holders: Vec<Choice>,
    login: String,
    servers: Vec<ServerView>,
    webmail_url: String,
}

/// Who may see an address: the person who has it, and who manages them.
/// Everyone else learns nothing, not even whether it exists.
async fn may_see(state: &AppState, c: &CallerExt, address: &str) -> AppResult<bool> {
    addresses_here(state)?;
    let mine = addresses::is_mine(state, address, person(c)).await?;
    if !mine {
        address_manager(c)?;
    }
    Ok(mine)
}

async fn show_address(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    address: &str,
    error: String,
    untold: bool,
) -> AppResult<Response> {
    let mine = may_see(state, c, address).await?;
    let (tr, fmt, nav) = (tr(headers), Fmt::from_headers(headers), nav(state, c));
    let (a, d) = match addresses::get(state, address).await {
        Ok(found) => found,
        Err(e) => {
            let error = explain(&tr, e)?;
            let page = AddressesTemplate { tr, nav, current: "", offer: OfferView::default(), addresses: vec![], error };
            return Ok((StatusCode::SERVICE_UNAVAILABLE, HtmlTemplate(page)).into_response());
        }
    };
    let ends = addresses::offer(state).await.ok().flatten().map(|o| offer_view(&tr, &fmt, &o).ends).unwrap_or_default();
    let (state_label, state_class) = address_state(&tr, &a);
    let ready = a.state == "ready" && a.login.is_some();
    let kind = a.holder.as_ref().map(|h| h.kind.clone()).unwrap_or_default();
    let mailbox = a.holder.as_ref().and_then(|h| h.mailbox.clone());
    let summary = match a.state.as_str() {
        "ready" if !a.sending => tr.t("address-blocked"),
        "ready" => String::new(),
        "deleting" => tr.t("address-deleting"),
        _ => reason_text(&tr, "address-reason", a.reason.as_deref(), &["waiting", "provider_refused"]),
    };
    let holds = match &a.holder {
        Some(Holder { user_id: Some(id), .. }) => id.to_string(),
        Some(_) => HOLDER_TEAM.to_string(),
        None => String::new(),
    };
    // Nobody is given what they have.
    let mut holders = if nav.addresses { holder_choices(state, &tr, &holds).await } else { vec![] };
    holders.retain(|h| !h.selected);
    let service = d.service;
    let page = AddressTemplate {
        current: if nav.addresses { ADDRESSES } else { "" },
        holder: holder_name(&tr, a.holder.as_ref()),
        mailbox_text: mailbox
            .map(|m| {
                // Without tickets the CRM fetches no mail (ADR 97).
                let sends_only = m == "none" && !tiny_core::features::on("crm.tickets");
                tr.t_enum("mailbox", if sends_only { "none-sending" } else { &m })
            })
            .unwrap_or_default(),
        holders,
        servers: service.as_ref().map(|s| server_views(&tr, s.imap.clone(), s.smtp.clone())).unwrap_or_default(),
        webmail_url: service.and_then(|s| s.webmail_url).unwrap_or_default(),
        address: a.address,
        shown: a.display_address,
        login: a.login.unwrap_or_default(),
        has_password: a.password != "none",
        to_person: kind == HOLDER_PERSON,
        to_team: kind == HOLDER_TEAM,
        manages: nav.addresses,
        state_label,
        state_class,
        summary,
        ends,
        untold,
        mine,
        ready,
        nav,
        tr,
        error,
    };
    let status = if page.error.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    Ok((status, HtmlTemplate(page)).into_response())
}

#[derive(Debug, Deserialize)]
struct Told {
    #[serde(default)]
    told: String,
}

async fn address_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
    Query(q): Query<Told>,
) -> AppResult<Response> {
    show_address(&state, &c, &headers, &address, String::new(), q.told == "no").await
}

/// The address's page with what went wrong.
async fn failed(state: &AppState, c: &CallerExt, headers: &HeaderMap, address: &str, e: AppError) -> AppResult<Response> {
    let error = explain(&tr(headers), e)?;
    show_address(state, c, headers, address, error, false).await
}

async fn give_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
    Form(form): Form<AddressForm>,
) -> AppResult<Response> {
    let by = address_manager(&c)?;
    match addresses::give(&state, &address, &give_to(&form.holder), &by).await {
        Ok(new) => Ok(to_address(&new.address.address, new.told)),
        Err(e) => failed(&state, &c, &headers, &address, e).await,
    }
}

async fn reset_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
) -> AppResult<Response> {
    let by = address_manager(&c)?;
    match addresses::reset(&state, &address, &by).await {
        Ok(new) => Ok(to_address(&new.address.address, new.told)),
        Err(e) => failed(&state, &c, &headers, &address, e).await,
    }
}

async fn connect_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
) -> AppResult<Response> {
    let by = address_manager(&c)?;
    let token = tiny_core::web::session_token(&headers);
    match addresses::connect(&state, &address, token.as_deref(), &by).await {
        Ok(a) => Ok(to_address(&a.address, None)),
        Err(e) => failed(&state, &c, &headers, &address, e).await,
    }
}

#[derive(Debug, Deserialize)]
struct DeleteForm {
    #[serde(default)]
    confirm: String,
}

async fn delete_address(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(address): Path<String>,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    let by = address_manager(&c)?;
    match addresses::delete(&state, &address, &form.confirm, &by).await {
        Ok(()) => Ok(Redirect::to("/addresses").into_response()),
        Err(e) => failed(&state, &c, &headers, &address, e).await,
    }
}

#[derive(Template)]
#[template(path = "address_password.html")]
struct PasswordTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    address: String,
    shown: String,
    login: String,
    password: String,
    /// Accepted, but not in force yet.
    waiting: bool,
}

/// The answer to the form is the only page that ever shows the
/// password; loading it again asks for a new one.
async fn set_password(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(address): Path<String>) -> AppResult<Response> {
    let new = match addresses::set_password(&state, &address, person(&c)).await {
        Ok(new) => new,
        Err(e) => return failed(&state, &c, &headers, &address, e).await,
    };
    let page = PasswordTemplate {
        tr: tr(&headers),
        nav: nav(&state, &c),
        current: "",
        login: new.address.login.clone().unwrap_or_else(|| new.address.address.clone()),
        waiting: new.address.password != "set",
        address: new.address.address,
        shown: new.address.display_address,
        password: new.password,
    };
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], HtmlTemplate(page)).into_response())
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    nav: Nav,
    current: &'static str,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<tiny_ui::search::SearchQuery>,
) -> AppResult<Response> {
    if caller(&c).is_none() {
        return Err(AppError::Unauthorized("authentication required".into()));
    }
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), nav: nav(&state, &c), current: "", q: q.q, results }).into_response())
}

pub const MAIL_JS: &str = include_str!("../assets/mail.js");

async fn mail_js() -> Response {
    ([(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")], MAIL_JS).into_response()
}
