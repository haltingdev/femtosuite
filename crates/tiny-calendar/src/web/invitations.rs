//! Invitations: those of the person looking, the page someone outside
//! answers on, and where the mails to them go out from (ADR 93).

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderName, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use jiff::tz::TimeZone;
use jiff::Timestamp;
use serde::Deserialize;
use tiny_auth_client::Caller;
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::display_tz;
use tiny_core::i18n::Tr;

use super::booking::ClosedTemplate;
use super::events::answer_label;
use super::{form_error, form_status, reader, text, HtmlTemplate};
use crate::i18n::tr;
use crate::{caller, db, invitations, AppState, CallerExt};

/// An invitation in words.
struct View {
    id: i64,
    title: String,
    when: String,
    repeat: String,
    location: String,
    location_is_link: bool,
    notes: String,
    by: String,
    answer: String,
    answer_label: String,
    /// What the answer means for the reader, in a sentence.
    state: String,
    event_id: Option<i64>,
    /// The next dates of a series, to answer for one of them.
    dates: Vec<DateChoice>,
    /// What was answered for the date that is chosen, in a sentence.
    date_state: String,
    /// They booked it themselves.
    booked: bool,
}

struct DateChoice {
    occurrence: String,
    label: String,
    selected: bool,
}

/// `for_whom` starts the message key: `invitation`, `public` or `booked`.
/// `chosen`: the date to answer for.
fn view(tr: &Tr, zone: &TimeZone, i: Invitation, for_whom: &str, chosen: &str) -> AppResult<View> {
    let local = |t: &str| t.parse::<Timestamp>().map(|t| zone.to_datetime(t)).map_err(|e| AppError::Internal(e.into()));
    let e = i.event;
    let (mut dates, mut date_state) = (Vec::new(), String::new());
    for d in &i.dates {
        let when = text::when(tr, e.time.all_day, local(&d.starts_at)?, local(&d.ends_at)?);
        let selected = d.occurrence == chosen;
        if selected && d.answer != ANSWER_OPEN {
            date_state = tr.t_var(&format!("{for_whom}-date-{}", d.answer), "when", when.clone());
        }
        // Only what differs from the answer for the series.
        let label = if d.answer == i.answer { when } else { format!("{when} ({})", answer_label(tr, &d.answer)) };
        dates.push(DateChoice { occurrence: d.occurrence.clone(), label, selected });
    }
    // What is in the calendar without a yes for all of it.
    let comes = i.dates.iter().any(|d| d.answer == ANSWER_ACCEPTED || d.answer == ANSWER_MAYBE);
    let there = match (i.event_id, i.answer.as_str()) {
        (Some(_), ANSWER_OPEN | ANSWER_DECLINED) if for_whom == "invitation" && comes => "-some",
        (Some(_), ANSWER_OPEN) if for_whom == "invitation" => "-kept",
        _ => "",
    };
    Ok(View {
        id: i.id,
        title: if e.title.is_empty() { tr.t("event-untitled") } else { e.title },
        when: text::when(tr, e.time.all_day, local(&i.starts_at)?, local(&i.ends_at)?),
        repeat: match &e.repeat {
            Some(r) => text::repeat(tr, r),
            None if i.repeating => tr.t("repeats-custom"),
            None => String::new(),
        },
        location_is_link: ["https://", "http://"].iter().any(|s| e.location.starts_with(s)) && !e.location.contains(char::is_whitespace),
        location: e.location,
        notes: e.notes,
        by: i.invited_by_name.filter(|n| !n.is_empty()).unwrap_or_else(|| tr.t("mail-someone")),
        answer_label: answer_label(tr, &i.answer),
        state: tr.t(&format!("{for_whom}-{}{there}", i.answer)),
        answer: i.answer,
        event_id: i.event_id,
        dates,
        date_state,
        booked: for_whom == "booked",
    })
}

#[derive(Template)]
#[template(path = "invitations.html")]
struct ListTemplate {
    tr: Tr,
    current: &'static str,
    rows: Vec<View>,
}

pub async fn list(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let (tr, zone) = (tr(&headers), display_tz(&headers));
    let r = reader(&state, &c).await?;
    let all = invitations::list(&state, &r, &zone).await?;
    let rows = all.into_iter().map(|i| view(&tr, &zone, i, "invitation", "")).collect::<AppResult<_>>()?;
    Ok(HtmlTemplate(ListTemplate { tr, current: "invitations", rows }).into_response())
}

#[derive(Template)]
#[template(path = "invitation.html")]
struct ShowTemplate {
    tr: Tr,
    current: &'static str,
    i: View,
    error: String,
}

async fn page(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: i64, chosen: &str, error: String) -> AppResult<Response> {
    let (tr, zone) = (tr(headers), display_tz(headers));
    let r = reader(state, c).await?;
    let i = view(&tr, &zone, invitations::show(state, &r, id, &zone).await?, "invitation", chosen)?;
    Ok((form_status(&error), HtmlTemplate(ShowTemplate { tr, current: "invitations", i, error })).into_response())
}

pub async fn show(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<PublicQuery>,
) -> AppResult<Response> {
    page(&state, &c, &headers, id, &q.occurrence, String::new()).await
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct AnswerForm {
    answer: String,
    /// The one date the answer is for,
    occurrence: String,
    /// unless this says that it is for `all`.
    scope: String,
}

impl AnswerForm {
    fn date(&self) -> Option<&str> {
        Some(self.occurrence.as_str()).filter(|at| !at.is_empty() && self.scope != SCOPE_ALL)
    }
}

pub async fn answer(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AnswerForm>,
) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    match invitations::answer(&state, &r, id, &form.answer, form.date()).await {
        Ok(None) => Ok(Redirect::to(&format!("/invitations/{id}")).into_response()),
        Ok(Some(date)) => Ok(Redirect::to(&format!("/invitations/{id}?occurrence={date}")).into_response()),
        Err(e) => {
            let error = form_error(e, &tr(&headers))?;
            page(&state, &c, &headers, id, &form.occurrence, error).await
        }
    }
}

// ---- Without signing in ----

#[derive(Template)]
#[template(path = "invitation_public.html")]
struct PublicTemplate {
    tr: Tr,
    i: View,
    token: String,
    zone: String,
    over: bool,
    /// Right after an answer, in a sentence.
    thanks: String,
    /// Where to book another time after cancelling; empty if nowhere.
    again: String,
}

/// The address is a secret: it stays out of caches, search engines and
/// the addresses other sites see.
const PRIVATE: [(HeaderName, &str); 3] =
    [(header::CACHE_CONTROL, "no-store"), (header::REFERRER_POLICY, "no-referrer"), (HeaderName::from_static("x-robots-tag"), "noindex")];

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PublicQuery {
    done: String,
    occurrence: String,
}

/// What someone outside reads instead of the page.
fn refusal(tr: Tr, e: AppError) -> AppResult<Response> {
    let (status, text) = match e {
        AppError::NotFound(_) => (StatusCode::NOT_FOUND, tr.t("public-not-there")),
        AppError::BadRequestCode { .. } => (StatusCode::BAD_REQUEST, e.localized(&tr)),
        other => return Err(other),
    };
    let title = tr.t("public-closed");
    Ok((status, PRIVATE, HtmlTemplate(ClosedTemplate { tr, title, text })).into_response())
}

/// Looking changes nothing, since mail servers open links to check them.
pub async fn public(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
    Query(q): Query<PublicQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let found = match invitations::by_token(&state, &token).await {
        Ok(found) => found,
        Err(e) => return refusal(tr, e),
    };
    let all_day = found.invitation.event.time.all_day;
    let zone = found.zone;
    let again = found.again.unwrap_or_default();
    let mut i = view(&tr, &zone, found.invitation, if found.booked.is_some() { "booked" } else { "public" }, &q.occurrence)?;
    if found.booked.is_some() {
        // An appointment is kept or cancelled, and nothing in between.
        i.dates.clear();
    }
    let name = zone.iana_name().filter(|_| !all_day).unwrap_or_default().to_string();
    let thanks = match (found.booked, i.answer.as_str()) {
        _ if q.done.is_empty() || (i.answer == ANSWER_OPEN && i.date_state.is_empty()) => String::new(),
        (Some(true), ANSWER_ACCEPTED) => tr.t("booked-thanks-mail"),
        (Some(false), ANSWER_ACCEPTED) => tr.t("booked-thanks"),
        _ => tr.t("public-thanks"),
    };
    Ok((PRIVATE, HtmlTemplate(PublicTemplate { tr, i, token, zone: name, over: found.over, thanks, again })).into_response())
}

pub async fn answer_public(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
    Form(form): Form<AnswerForm>,
) -> AppResult<Response> {
    let date = match invitations::answer_by_token(&state, &token, &form.answer, form.date()).await {
        Ok(date) => date,
        Err(e) => return refusal(tr(&headers), e),
    };
    let date = date.map(|at| format!("&occurrence={at}")).unwrap_or_default();
    Ok((PRIVATE, Redirect::to(&format!("{}{token}?done=1{date}", invitations::PREFIX))).into_response())
}

pub async fn file(State(state): State<AppState>, headers: HeaderMap, Path(token): Path<String>) -> AppResult<Response> {
    let found = match invitations::by_token(&state, &token).await {
        Ok(found) => found,
        Err(e) => return refusal(tr(&headers), e),
    };
    let head =
        [(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"event.ics\"")];
    Ok((PRIVATE, head, found.series.to_ics()).into_response())
}

// ---- Settings ----

struct Mailbox {
    id: i64,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsTemplate {
    tr: Tr,
    current: &'static str,
    mailboxes: Vec<Mailbox>,
    privacy_url: String,
    /// tiny-crm doesn't answer, so the mailboxes aren't known.
    crm_down: bool,
    saved: bool,
    error: String,
    /// Those switched on, to be set up here.
    providers: Vec<&'static str>,
}

pub(super) fn admin(c: &CallerExt) -> AppResult<&Caller> {
    caller(c).filter(|c| c.is_admin()).ok_or_else(|| AppError::Forbidden("only for admins".into()))
}

pub async fn settings(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<PublicQuery>,
) -> AppResult<Response> {
    admin(&c)?;
    settings_page(&state, &headers, !q.done.is_empty(), None).await
}

/// `wrong`: an address that wasn't saved, and why.
async fn settings_page(state: &AppState, headers: &HeaderMap, saved: bool, wrong: Option<(String, String)>) -> AppResult<Response> {
    let tr = tr(headers);
    let mut conn = state.pool.acquire().await?;
    let chosen = db::send_mailbox(&mut conn).await?;
    let known = db::privacy_url(&mut conn).await?;
    drop(conn);
    let (privacy_url, error) = wrong.unwrap_or((known, String::new()));
    let senders = match invitations::crm(state) {
        Some(crm) => crm.mail_senders().await.ok(),
        None => None,
    };
    let crm_down = senders.is_none();
    let providers = OUTSIDE_PROVIDERS.iter().copied().filter(|p| crate::outside::is_on(p)).collect();
    let mut mailboxes: Vec<Mailbox> = senders
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.ready || Some(s.id) == chosen)
        .map(|s| Mailbox { id: s.id, label: format!("{} ({})", s.name, s.address), selected: Some(s.id) == chosen })
        .collect();
    // Saving must not lose what can't be shown right now.
    if let Some(id) = chosen.filter(|id| !mailboxes.iter().any(|m| m.id == *id)) {
        mailboxes.push(Mailbox { id, label: tr.t_var("settings-mailbox-unknown", "id", id), selected: true });
    }
    let status = form_status(&error);
    let page = SettingsTemplate { tr, current: "settings", mailboxes, privacy_url, crm_down, saved, error, providers };
    Ok((status, HtmlTemplate(page)).into_response())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct SettingsForm {
    mailbox: String,
}

pub async fn save_settings(State(state): State<AppState>, c: CallerExt, Form(form): Form<SettingsForm>) -> AppResult<Response> {
    let by = admin(&c)?.label();
    let mailbox = match form.mailbox.trim() {
        "" => None,
        id => Some(id.parse::<i64>().map_err(|_| AppError::BadRequest("not a mailbox".into()))?),
    };
    db::set_send_mailbox(&state.pool, mailbox).await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.settings_changed", send_mailbox_id = ?mailbox, by = %by);
    Ok((StatusCode::SEE_OTHER, [(header::LOCATION, "/settings?done=1")]).into_response())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct PrivacyForm {
    privacy_url: String,
}

/// Where booking pages say what becomes of the data (ADR 96).
pub async fn save_privacy(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(form): Form<PrivacyForm>,
) -> AppResult<Response> {
    let by = admin(&c)?.label();
    let url = form.privacy_url.trim().to_string();
    let web = ["https://", "http://"].iter().any(|s| url.strip_prefix(s).is_some_and(|rest| !rest.is_empty()));
    if !url.is_empty() && (!web || url.len() > MAX_LOCATION || url.contains(|c: char| c.is_whitespace() || c.is_control())) {
        let error = tr(&headers).t("settings-privacy-invalid");
        return settings_page(&state, &headers, false, Some((url, error))).await;
    }
    db::set_privacy_url(&state.pool, &url).await?;
    tracing::info!(target: "audit", log = "audit", event = "calendar.settings_changed", privacy_url = %url, by = %by);
    Ok(Redirect::to("/settings?done=1").into_response())
}
