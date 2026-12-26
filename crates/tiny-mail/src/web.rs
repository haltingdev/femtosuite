//! Server-rendered web UI (ADR 77): the domain assistant. Every form
//! works without JavaScript.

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

use crate::api::manager;
use crate::i18n::{tr, validation_err};
use crate::{caller, entry, presets, service, AppState, CallerExt};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/domains", get(domains).post(create))
        .route("/domains/new", get(new_domain))
        .route("/domains/{id}", get(domain_page))
        .route("/domains/{id}/edit", get(edit_domain).post(save))
        .route("/domains/{id}/check", post(check))
        .route("/domains/{id}/delete", post(delete))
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

fn provider_name(tr: &Tr, id: &str) -> String {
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
    manages: bool,
    current: &'static str,
}

/// The mail program will be here. Until then: the domains, or for people
/// who don't set them up, why there is nothing.
async fn home(c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    if caller(&c).is_none() {
        return Err(AppError::Unauthorized("authentication required".into()));
    }
    if manager(&c).is_ok() {
        return Ok(Redirect::to("/domains").into_response());
    }
    Ok(HtmlTemplate(HomeTemplate { tr: tr(&headers), manages: false, current: "" }).into_response())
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
    manages: bool,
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
    Ok(HtmlTemplate(DomainsTemplate { tr, manages: true, current: DOMAINS, domains }).into_response())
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
    manages: bool,
    current: &'static str,
    /// `None` when adding.
    id: Option<i64>,
    form: DomainForm,
    providers: Vec<ProviderOption>,
    error: String,
}

fn form_page(tr: Tr, id: Option<i64>, form: DomainForm, error: String) -> Response {
    let option = |id: &'static str, name: String| ProviderOption {
        id,
        name,
        asks: presets::asks(id).unwrap_or_default().join(" "),
        selected: form.provider == id,
    };
    let mut providers: Vec<ProviderOption> = presets::PRESETS.iter().map(|p| option(p.id, p.name.to_string())).collect();
    providers.push(option(OTHER_PROVIDER, tr.t("provider-other")));
    let status = if error.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    (status, HtmlTemplate(FormTemplate { tr, manages: true, current: DOMAINS, id, form, providers, error })).into_response()
}

/// The page a form leads to: the domain, or the form again with what is wrong.
fn saved(result: AppResult<Domain>, tr: Tr, id: Option<i64>, form: DomainForm) -> AppResult<Response> {
    match result {
        Ok(d) => Ok(Redirect::to(&format!("/domains/{}", d.id)).into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let error = e.localized(&tr);
            Ok(form_page(tr, id, form, error))
        }
        Err(e) => Err(e),
    }
}

async fn new_domain(c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    manager(&c)?;
    Ok(form_page(tr(&headers), None, DomainForm::default(), String::new()))
}

async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<DomainForm>) -> AppResult<Response> {
    let by = manager(&c)?;
    let result = match form.setup() {
        Ok(setup) => service::create(&state, &NewDomain { name: form.name.clone(), setup }, &by).await,
        Err(e) => Err(validation_err(e)),
    };
    saved(result, tr(&headers), None, form)
}

async fn edit_domain(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    manager(&c)?;
    let d = service::get(&state, id).await?;
    Ok(form_page(tr(&headers), Some(id), DomainForm::of(&d), String::new()))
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
    saved(result, tr(&headers), Some(id), form)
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
    manages: bool,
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

async fn domain_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    manager(&c)?;
    let (tr, fmt) = (tr(&headers), Fmt::from_headers(&headers));
    let d = service::get(&state, id).await?;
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
    let server = |label: &str, s: Option<MailServer>| {
        s.map(|s| ServerView { label: tr.t(label), security: tr.t_enum("security", &s.security), host: s.host, port: s.port })
    };
    let preset = presets::list().into_iter().find(|p| p.id == d.setup.provider);
    let (imap, smtp) = preset.map(|p| (p.imap, p.smtp)).unwrap_or_default();
    let servers = [server("server-imap", imap), server("server-smtp", smtp)].into_iter().flatten().collect();
    let asks_dkim = presets::asks(&d.setup.provider).is_some_and(|a| a.contains(&"dkim"));
    Ok(HtmlTemplate(DomainTemplate {
        manages: true,
        current: DOMAINS,
        id,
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
        name: d.display_name,
        tr,
    })
    .into_response())
}

async fn check(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    manager(&c)?;
    service::check(&state, id, jiff::Timestamp::now()).await?;
    Ok(Redirect::to(&format!("/domains/{id}")))
}

async fn delete(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    let by = manager(&c)?;
    service::delete(&state, id, &by).await?;
    Ok(Redirect::to("/domains"))
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    manages: bool,
    current: &'static str,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(c: CallerExt, headers: HeaderMap, Query(q): Query<tiny_ui::search::SearchQuery>) -> AppResult<Response> {
    if caller(&c).is_none() {
        return Err(AppError::Unauthorized("authentication required".into()));
    }
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), manages: manager(&c).is_ok(), current: "", q: q.q, results }).into_response())
}

pub const MAIL_JS: &str = include_str!("../assets/mail.js");

async fn mail_js() -> Response {
    ([(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")], MAIL_JS).into_response()
}
