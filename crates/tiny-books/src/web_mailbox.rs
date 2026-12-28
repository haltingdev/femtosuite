//! The pages for the mailbox receipts come from (ADR 104).

use askama::Template;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;

use crate::access::Person;
use crate::i18n::tr;
use crate::mailbox::{self, Mailbox, MailboxInput};
use crate::web::HtmlTemplate;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/settings/mailbox", get(page).post(save))
        .route("/settings/mailbox/switch", post(switch))
        .route("/settings/mailbox/fetch", post(fetch))
        .route("/settings/mailbox/remove", post(remove))
}

struct MailRow {
    at: String,
    sender: String,
    subject: String,
    /// What became of it, in words.
    outcome: String,
    /// Nothing was taken in, so someone may want to look.
    odd: bool,
}

#[derive(Template)]
#[template(path = "mailbox.html")]
struct MailboxTemplate {
    tr: Tr,
    current: &'static str,
    manages: bool,
    adviser: bool,
    notice: String,
    error: String,
    no_secret: bool,
    is_set_up: bool,
    enabled: bool,
    /// Whole sentences.
    status: String,
    problem: String,
    fields: MailboxInput,
    /// Unencrypted connections are for a server's own network only.
    plain_allowed: bool,
    mails: Vec<MailRow>,
}

async fn render(
    state: &AppState,
    who: &Person,
    headers: &HeaderMap,
    typed: Option<MailboxInput>,
    notice: String,
    error: String,
) -> AppResult<MailboxTemplate> {
    who.require_manage()?;
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let stored = mailbox::mailbox(&state.pool).await?;
    let status = match &stored {
        None => String::new(),
        Some(m) if !m.enabled => tr.t("mail-status-off"),
        Some(m) => {
            let at = m.polled_at.as_deref().map(|at| fmt.datetime(at));
            at.map_or_else(|| tr.t("mail-status-waiting"), |at| tr.t_var("mail-status-on", "at", at))
        }
    };
    let of = |m: &Mailbox| MailboxInput {
        address: m.address.clone(),
        host: m.host.clone(),
        port: m.port.to_string(),
        tls: m.tls.clone(),
        username: m.username.clone(),
        password: String::new(),
        folder: m.folder.clone(),
    };
    // A password that was typed isn't sent back.
    let typed = typed.map(|t| MailboxInput { password: String::new(), ..t });
    let new = || MailboxInput { tls: "tls".into(), folder: "INBOX".into(), ..Default::default() };
    let row = |m: mailbox::Seen| MailRow {
        at: fmt.datetime(&m.at),
        subject: if m.subject.is_empty() { tr.t("mail-no-subject") } else { m.subject },
        odd: m.outcome == "empty" || m.outcome == "failed",
        outcome: match m.outcome.as_str() {
            "taken" => tr.t_var("mail-outcome-taken", "count", m.receipts),
            other => tr.t_enum("mail-outcome", other),
        },
        sender: m.sender,
    };
    Ok(MailboxTemplate {
        current: "settings",
        manages: true,
        adviser: false,
        notice,
        error,
        no_secret: state.reading.secret.is_none(),
        is_set_up: stored.is_some(),
        enabled: stored.as_ref().is_some_and(|m| m.enabled),
        status,
        problem: stored.as_ref().filter(|m| m.enabled && !m.problem.is_empty()).map(|m| tr.t(&m.problem)).unwrap_or_default(),
        fields: typed.unwrap_or_else(|| stored.as_ref().map_or_else(new, of)),
        plain_allowed: state.reading.hosts.allowed(),
        mails: mailbox::latest(&state.pool).await?.into_iter().map(row).collect(),
        tr,
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct DoneQuery {
    done: String,
    receipts: usize,
}

async fn page(State(state): State<AppState>, who: Person, headers: HeaderMap, Query(q): Query<DoneQuery>) -> AppResult<Response> {
    let t = tr(&headers);
    let notice = match q.done.as_str() {
        "saved" => t.t("mail-saved"),
        "removed" => t.t("mail-removed"),
        "fetched" => t.t_var("mail-fetched", "count", i64::try_from(q.receipts).unwrap_or(0)),
        _ => String::new(),
    };
    Ok(HtmlTemplate(render(&state, &who, &headers, None, notice, String::new()).await?).into_response())
}

/// The page again, with what went wrong.
async fn with_error(state: &AppState, who: &Person, headers: &HeaderMap, typed: Option<MailboxInput>, e: AppError) -> AppResult<Response> {
    if !matches!(e, AppError::BadRequestCode { .. } | AppError::ConflictCode { .. }) {
        return Err(e);
    }
    let page = render(state, who, headers, typed, String::new(), e.localized(&tr(headers))).await?;
    Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
}

async fn save(State(state): State<AppState>, who: Person, headers: HeaderMap, Form(f): Form<MailboxInput>) -> AppResult<Response> {
    match mailbox::save(&state, &who, &f).await {
        Ok(()) => Ok(Redirect::to("/settings/mailbox?done=saved").into_response()),
        Err(e) => with_error(&state, &who, &headers, Some(f), e).await,
    }
}

#[derive(Debug, Deserialize)]
struct SwitchForm {
    enabled: bool,
}

async fn switch(State(state): State<AppState>, who: Person, Form(f): Form<SwitchForm>) -> AppResult<Response> {
    mailbox::switch(&state, &who, f.enabled).await?;
    Ok(Redirect::to("/settings/mailbox").into_response())
}

async fn fetch(State(state): State<AppState>, who: Person, headers: HeaderMap) -> AppResult<Response> {
    who.require_manage()?;
    match mailbox::fetch(&state).await {
        Ok(round) => Ok(Redirect::to(&format!("/settings/mailbox?done=fetched&receipts={}", round.receipts)).into_response()),
        Err(e) => with_error(&state, &who, &headers, None, e).await,
    }
}

async fn remove(State(state): State<AppState>, who: Person) -> AppResult<Response> {
    mailbox::remove(&state, &who).await?;
    Ok(Redirect::to("/settings/mailbox?done=removed").into_response())
}
