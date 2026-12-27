//! The calendars someone keeps elsewhere (ADR 95), and for admins the
//! apps at Google and Microsoft they are read with.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::{display_tz, Fmt};
use tiny_core::i18n::Tr;
use tiny_core::web::urlencode;

use super::invitations::admin;
use super::{form_error, form_status, reader, HtmlTemplate};
use crate::i18n::tr;
use crate::outside::{self, accounts};
use crate::{caller, AppState, CallerExt};

struct Row {
    id: i64,
    /// Whose service it is, such as Google.
    kind: String,
    /// It can be connected again; empty for an address.
    again: String,
    name: String,
    fetched: String,
    /// In words; empty while all is well.
    problem: String,
    skipped: i64,
    /// An admin has switched its integration off.
    off: bool,
}

#[derive(Template)]
#[template(path = "outside.html")]
struct OutsideTemplate {
    tr: Tr,
    current: &'static str,
    /// Addresses and sign-ins can't be stored.
    no_key: bool,
    full: bool,
    max: usize,
    max_name: usize,
    providers: Vec<&'static str>,
    rows: Vec<Row>,
    name: String,
    address: String,
    /// About the form.
    error: String,
    /// About a sign-in.
    failed: String,
    connected: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct AddForm {
    name: String,
    address: String,
}

/// What a sign-in can end with; anything else in the address of the page
/// isn't ours to show.
const SIGN_IN_CODES: [&str; 6] =
    ["outside-cancelled", "outside-state-invalid", "outside-sign-in-failed", "outside-too-many", "outside-client", "outside-no-key"];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct DoneQuery {
    done: String,
    error: String,
}

async fn show(state: &AppState, c: &CallerExt, headers: &HeaderMap, form: AddForm, error: String, q: DoneQuery) -> AppResult<Response> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let all = outside::list(&reader(state, c).await?).await?;
    let failed = SIGN_IN_CODES.iter().find(|known| **known == q.error);
    let max = MAX_OUTSIDE.to_string();
    let providers = accounts::ready(state).await?;
    let row = |o: &OutsideCalendar| Row {
        id: o.id,
        kind: tr.t_enum("outside-kind", &o.kind),
        again: if providers.contains(&o.kind.as_str()) { o.kind.clone() } else { String::new() },
        name: o.name.clone(),
        fetched: o.fetched_at.as_deref().map(|at| fmt.datetime(at)).unwrap_or_default(),
        problem: o.problem.as_deref().map(|p| tr.t(p)).unwrap_or_default(),
        skipped: o.skipped,
        off: !outside::is_on(&o.kind),
    };
    let page = OutsideTemplate {
        current: "calendars",
        no_key: state.outside.key.is_none(),
        full: all.len() >= MAX_OUTSIDE,
        max: MAX_OUTSIDE,
        max_name: MAX_NAME,
        rows: all.iter().map(row).collect(),
        name: form.name,
        address: form.address,
        failed: failed.map(|key| tr.t_var(key, "max", max.as_str())).unwrap_or_default(),
        connected: !q.done.is_empty(),
        providers,
        error,
        tr,
    };
    // An address may stand in the form again.
    Ok((form_status(&page.error), [(header::CACHE_CONTROL, "no-store")], HtmlTemplate(page)).into_response())
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<DoneQuery>) -> AppResult<Response> {
    show(&state, &c, &headers, AddForm::default(), String::new(), q).await
}

pub async fn add(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<AddForm>) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    let new = NewOutsideCalendar { name: form.name.clone(), address: form.address.clone() };
    match outside::add_address(&state, &r, caller(&c), &new, &display_tz(&headers)).await {
        Ok(_) => Ok(Redirect::to("/outside#connected").into_response()),
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            show(&state, &c, &headers, form, error, DoneQuery::default()).await
        }
    }
}

pub async fn refresh(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Redirect> {
    outside::refresh(&state, &reader(&state, &c).await?, id, &display_tz(&headers)).await?;
    Ok(Redirect::to("/outside#connected"))
}

pub async fn remove(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    outside::remove(&state, &reader(&state, &c).await?, caller(&c), id).await?;
    Ok(Redirect::to("/outside"))
}

/// Off to the provider.
pub async fn connect(State(state): State<AppState>, c: CallerExt, Path(provider): Path<String>) -> AppResult<Redirect> {
    Ok(Redirect::to(&accounts::start(&state, &reader(&state, &c).await?, &provider).await?))
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Callback {
    state: String,
    code: String,
    error: String,
}

/// Back from the provider. Leads on to the page, so that the code doesn't
/// stay in the address bar.
pub async fn callback(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<Callback>) -> AppResult<Redirect> {
    let r = reader(&state, &c).await?;
    let failed = |code: &str| Redirect::to(&format!("/outside?error={}", urlencode(code)));
    if !q.error.is_empty() {
        return Ok(failed(if q.error == "access_denied" { "outside-cancelled" } else { "outside-sign-in-failed" }));
    }
    match accounts::finish(&state, &r, caller(&c), &q.state, &q.code, &display_tz(&headers)).await {
        Ok(()) => Ok(Redirect::to("/outside?done=1#connected")),
        Err(AppError::BadRequestCode { code, .. }) => Ok(failed(&code)),
        Err(e) => Err(e),
    }
}

// ---- Set up by an admin ----

#[derive(Template)]
#[template(path = "outside_setup.html")]
struct SetupTemplate {
    tr: Tr,
    current: &'static str,
    provider: &'static str,
    /// Its integration is switched off.
    off: bool,
    no_key: bool,
    redirect_uri: String,
    client_id: String,
    has_secret: bool,
    /// Only Microsoft has tenants.
    asks_tenant: bool,
    tenant: String,
    error: String,
    saved: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SetupForm {
    client_id: String,
    client_secret: String,
    tenant: String,
}

fn provider_of(text: &str) -> AppResult<&'static str> {
    OUTSIDE_PROVIDERS.iter().copied().find(|p| *p == text).ok_or_else(|| AppError::NotFound("no such provider".into()))
}

async fn setup_page(
    state: &AppState,
    headers: &HeaderMap,
    provider: &'static str,
    form: Option<SetupForm>,
    error: String,
    saved: bool,
) -> AppResult<Response> {
    let stored = accounts::setup(state, provider).await?;
    let (client_id, tenant) = form.map_or((stored.client_id, stored.tenant), |f| (f.client_id, f.tenant));
    let page = SetupTemplate {
        tr: tr(headers),
        current: "settings",
        provider,
        off: !outside::is_on(provider),
        no_key: state.outside.key.is_none(),
        redirect_uri: accounts::redirect_uri(),
        client_id,
        has_secret: stored.has_secret,
        asks_tenant: provider == OUTSIDE_MICROSOFT,
        tenant,
        error,
        saved,
    };
    Ok((form_status(&page.error), HtmlTemplate(page)).into_response())
}

pub async fn setup(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(provider): Path<String>,
    Query(q): Query<DoneQuery>,
) -> AppResult<Response> {
    admin(&c)?;
    setup_page(&state, &headers, provider_of(&provider)?, None, String::new(), !q.done.is_empty()).await
}

pub async fn save_setup(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(provider): Path<String>,
    Form(form): Form<SetupForm>,
) -> AppResult<Response> {
    let by = admin(&c)?.label();
    let provider = provider_of(&provider)?;
    match accounts::save_setup(&state, &by, provider, &form.client_id, &form.client_secret, &form.tenant).await {
        Ok(()) => Ok(Redirect::to(&format!("/settings/{provider}?done=1")).into_response()),
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            setup_page(&state, &headers, provider, Some(form), error, false).await
        }
    }
}
