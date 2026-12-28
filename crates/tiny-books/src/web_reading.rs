//! Reading receipts (ADR 103) on the pages: what a receipt's page offers, and
//! the setup.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::i18n::Tr;
use tiny_core::integrations::{enabled, RECEIPT_READING};

use crate::access::Person;
use crate::i18n::tr;
use crate::reading::provider::{Kind, MISTRAL_MODEL};
use crate::reading::{self, Setup, SetupInput};
use crate::web::{again, HtmlTemplate, Shown};
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/receipts/{id}/read", post(read))
        .route("/reading-hint/hide", post(hide_hint))
        .route("/settings/reading", get(page).post(save))
        .route("/settings/reading/remove", post(remove))
}

/// What the receipt's page says about having it read.
#[derive(Default)]
pub(crate) struct ReadPanel {
    pub texts: Vec<String>,
    /// The button that sends the file; empty: none.
    pub button: String,
    /// Pressing it agrees to this host; empty: that was done before.
    pub agree_to: String,
    pub link: String,
    pub link_label: String,
    /// The hint can be put away.
    pub can_hide: bool,
}

fn integrations_url() -> String {
    let auth = tiny_core::config::suite_apps().into_iter().find(|a| a.id == "auth");
    auth.map(|a| format!("{}/admin/integrations", a.public_url.trim_end_matches('/'))).unwrap_or_default()
}

/// `None`: nothing to say. Only for a receipt this person may edit.
pub(crate) async fn panel(state: &AppState, who: &Person, tr: &Tr, r: &Receipt) -> AppResult<Option<ReadPanel>> {
    // Someone who has typed it in already needs no help.
    if !reading::can_be_read(r) || (!r.supplier.is_empty() && r.total_cents.is_some() && !r.taxes.is_empty()) {
        return Ok(None);
    }
    let say = |texts: Vec<String>| ReadPanel { texts, ..Default::default() };
    let to_setup = || (String::from("/settings/reading"), tr.t("reading-to-setup"));
    if !enabled(RECEIPT_READING) {
        if !who.manages || reading::hint_hidden(&state.pool).await? {
            return Ok(None);
        }
        let hint = say(vec![tr.t("reading-hint-off")]);
        return Ok(Some(ReadPanel { link: integrations_url(), link_label: tr.t("reading-to-integrations"), can_hide: true, ..hint }));
    }
    let Some(s) = reading::setup(&state.pool).await? else {
        let (link, link_label) = to_setup();
        return Ok(who.manages.then(|| ReadPanel { link, link_label, ..say(vec![tr.t("reading-hint-setup")]) }));
    };
    if !s.problem.is_empty() {
        let (link, link_label) = if who.manages { to_setup() } else { Default::default() };
        return Ok(Some(ReadPanel { link, link_label, ..say(vec![tr.t("reading-paused")]) }));
    }
    if let Some(e) = reading::refused(&mut *state.pool.acquire().await?, &s, who, &r.sha256, 1).await? {
        return Ok(Some(say(vec![tr.t_code(e.code, &e.args)])));
    }
    let host = s.host(&state.reading);
    if reading::agreed(&state.pool, who, &host).await? {
        return Ok(Some(ReadPanel { button: tr.t("reading-read"), ..say(vec![tr.t_var("reading-ready", "host", host)]) }));
    }
    let texts = vec![tr.t_var("reading-first", "host", host.clone()), tr.t("reading-first-choice")];
    Ok(Some(ReadPanel { button: tr.t("reading-agree"), agree_to: host, ..say(texts) }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ReadForm {
    agree_to_host: String,
}

async fn read(
    State(state): State<AppState>,
    who: Person,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ReadForm>,
) -> AppResult<Response> {
    let input = ReadReceipt { agree_to_host: Some(f.agree_to_host).filter(|h| !h.is_empty()) };
    match reading::read(&state, &who, id, &input).await {
        Ok(_) => Ok(Redirect::to(&format!("/receipts/{id}")).into_response()),
        Err(e) => again(&state, &who, &headers, id, Shown::default(), e).await,
    }
}

#[derive(Debug, Deserialize)]
struct HideForm {
    receipt: i64,
}

async fn hide_hint(State(state): State<AppState>, who: Person, Form(f): Form<HideForm>) -> AppResult<Response> {
    reading::hide_hint(&state, &who).await?;
    Ok(Redirect::to(&format!("/receipts/{}", f.receipt)).into_response())
}

// ---- Setup ----

#[derive(Template)]
#[template(path = "reading.html")]
struct ReadingTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    notice: String,
    error: String,
    /// The integration is off: only how to switch it on.
    off: bool,
    integrations_url: String,
    /// The server has nothing to seal a key with.
    no_secret: bool,
    is_set_up: bool,
    /// Whole sentences.
    usage: String,
    problem: String,
    chat: bool,
    fields: SetupInput,
    default_model: String,
    max_month: i64,
    max_day: i64,
    max_pages: i64,
}

async fn render(
    state: &AppState,
    headers: &HeaderMap,
    typed: Option<SetupInput>,
    notice: String,
    error: String,
) -> AppResult<ReadingTemplate> {
    let tr = tr(headers);
    let stored = reading::setup(&state.pool).await?;
    let usage = match &stored {
        Some(s) => {
            let used = reading::used(&mut *state.pool.acquire().await?).await?;
            let args = [("used", used.to_string()), ("max", s.month_limit.to_string()), ("host", s.host(&state.reading))];
            tr.t_code("reading-usage", &args.map(|(k, v)| (k.to_string(), v)))
        }
        None => String::new(),
    };
    let of = |s: &Setup| SetupInput {
        provider: s.kind().id().into(),
        url: s.url.clone(),
        model: s.model.clone(),
        key: String::new(),
        month_limit: s.month_limit.to_string(),
        day_limit: s.day_limit.to_string(),
        max_pages: s.max_pages.to_string(),
    };
    let new = || SetupInput {
        provider: Kind::Mistral.id().into(),
        month_limit: reading::MONTH_LIMIT.to_string(),
        day_limit: reading::DAY_LIMIT.to_string(),
        max_pages: reading::PAGES.to_string(),
        ..Default::default()
    };
    // A key that was typed isn't sent back.
    let fields = typed.map(|t| SetupInput { key: String::new(), ..t }).unwrap_or_else(|| stored.as_ref().map_or_else(new, of));
    Ok(ReadingTemplate {
        current: "settings",
        manages: true,
        adviser: false,
        notice,
        error,
        off: !enabled(RECEIPT_READING),
        integrations_url: integrations_url(),
        no_secret: state.reading.secret.is_none(),
        problem: stored.as_ref().filter(|s| !s.problem.is_empty()).map(|s| tr.t(&s.problem)).unwrap_or_default(),
        is_set_up: stored.is_some(),
        usage,
        chat: fields.provider == Kind::Chat.id(),
        fields,
        default_model: MISTRAL_MODEL.into(),
        max_month: reading::MAX_MONTH_LIMIT,
        max_day: reading::MAX_DAY_LIMIT,
        max_pages: reading::MAX_PAGES,
        tr,
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct DoneQuery {
    done: String,
}

async fn page(State(state): State<AppState>, who: Person, headers: HeaderMap, Query(q): Query<DoneQuery>) -> AppResult<Response> {
    who.require_manage()?;
    let notice = match q.done.as_str() {
        "saved" => tr(&headers).t("reading-setup-saved"),
        "removed" => tr(&headers).t("reading-key-removed"),
        _ => String::new(),
    };
    Ok(HtmlTemplate(render(&state, &headers, None, notice, String::new()).await?).into_response())
}

async fn save(State(state): State<AppState>, who: Person, headers: HeaderMap, Form(f): Form<SetupInput>) -> AppResult<Response> {
    if !enabled(RECEIPT_READING) {
        who.require_manage()?;
        return Err(AppError::NotFound("the integration is off".into()));
    }
    match reading::save_setup(&state, &who, &f).await {
        Ok(()) => Ok(Redirect::to("/settings/reading?done=saved").into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let page = render(&state, &headers, Some(f), String::new(), e.localized(&tr(&headers))).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
        Err(e) => Err(e),
    }
}

async fn remove(State(state): State<AppState>, who: Person) -> AppResult<Response> {
    reading::remove_setup(&state, &who).await?;
    Ok(Redirect::to("/settings/reading?done=removed").into_response())
}
