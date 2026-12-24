//! Web UI: the Brevo setup (plan integrations.md, step 3; rules in
//! `super`). Three steps, each a plain page: key, list and fields,
//! preview. Only while the `brevo` integration is on, and only for
//! `crm.settings.manage`.

use askama::Template;
use axum::extract::{Extension, Form, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

use super::client::{ApiError, Client, List};
use super::sync::{self, Status};
use super::{Brevo, Connection, Mapping, Skip};
use crate::i18n::tr;
use crate::integrations::brevo;
use crate::secrets::SecretError;
use crate::web::{redirect_response, HtmlTemplate, SelectOption};
use crate::AppState;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;

/// Rows shown of those who would be sent.
const PREVIEW_ROWS: usize = 10;
/// Contacts shown per reason for being skipped.
const SKIPPED_ROWS: usize = 5;

pub(super) fn routes(brevo: Brevo) -> Router<AppState> {
    Router::new()
        .route("/settings/brevo", get(brevo_page))
        .route("/settings/brevo/key", get(brevo_key_page).post(brevo_key_save))
        .route("/settings/brevo/list", get(brevo_list_page).post(brevo_list_save))
        .route("/settings/brevo/preview", get(brevo_preview_page))
        .route("/settings/brevo/confirm", post(brevo_confirm))
        .route("/settings/brevo/sync", post(brevo_sync_now))
        .route("/settings/brevo/disconnect", post(brevo_disconnect))
        .layer(Extension(brevo))
}

/// 404 while the integration is off, 403 without the capability.
fn allowed(caller: &crate::CallerExt) -> AppResult<()> {
    if !tiny_core::integrations::enabled(tiny_core::integrations::BREVO) {
        return Err(AppError::NotFound("the Brevo integration is off".to_string()));
    }
    crate::require_capability(caller, "crm.settings.manage")
}

fn api_error(tr: &Tr, e: &ApiError) -> String {
    match e {
        ApiError::BadKey => tr.t("brevo-error-key"),
        ApiError::IpBlocked(Some(ip)) => tr.t_var("brevo-error-ip", "ip", ip.to_string()),
        ApiError::IpBlocked(None) => tr.t("brevo-error-ip-unnamed"),
        ApiError::NoPermission => tr.t("brevo-error-permission"),
        ApiError::NotActivated => tr.t("brevo-error-activation"),
        ApiError::RateLimited(_) => tr.t("brevo-error-rate"),
        ApiError::Unreachable => tr.t("brevo-error-unreachable"),
        ApiError::NotFound => tr.t_var("brevo-error-unexpected", "status", "404"),
        ApiError::Refused(status, _) | ApiError::Unexpected(status) => tr.t_var("brevo-error-unexpected", "status", status.to_string()),
    }
}

fn secret_error(tr: &Tr, e: &SecretError) -> String {
    match e {
        SecretError::NoKey => tr.t("brevo-error-secret-key"),
        SecretError::Undecryptable => tr.t("brevo-error-undecryptable"),
    }
}

/// What went wrong in the last run (`Stop::problem` in the sync).
fn problem_text(tr: &Tr, s: &Status) -> String {
    let detail = s.problem_detail.clone();
    match s.problem.as_str() {
        "" => String::new(),
        "key" => tr.t("brevo-error-key"),
        "ip" if !detail.is_empty() => tr.t_var("brevo-error-ip", "ip", detail),
        "ip" => tr.t("brevo-error-ip-unnamed"),
        "permission" => tr.t("brevo-error-permission"),
        "activation" => tr.t("brevo-error-activation"),
        "rate" => tr.t("brevo-problem-rate"),
        "unreachable" => tr.t("brevo-problem-unreachable"),
        "unexpected" => tr.t_var("brevo-problem-unexpected", "status", detail),
        "secret-key" => tr.t("brevo-problem-secret-key"),
        "undecryptable" => tr.t("brevo-error-undecryptable"),
        "list-gone" => tr.t("brevo-problem-list-gone"),
        "attribute-gone" => tr.t_var("brevo-problem-attribute-gone", "attribute", detail),
        "refusals" => tr.t_var("brevo-problem-refusals", "message", detail),
        _ => tr.t("brevo-problem-other"),
    }
}

/// The sync part of the overview.
struct SyncView {
    attention: bool,
    problem: String,
    /// Paused: only a person starts it again.
    paused: bool,
    running: bool,
    last_run: String,
    next_run: String,
    on_list: String,
    refused: Vec<(String, String)>,
    refused_more: usize,
    blocked: usize,
}

/// Refused addresses listed at most.
const REFUSED_ROWS: usize = 20;

async fn sync_view(state: &AppState, tr: &Tr, fmt: &Fmt, fields: &Mapping) -> AppResult<Option<SyncView>> {
    let Some(s) = sync::status(&state.pool).await? else { return Ok(None) };
    let selection = brevo::selection(&state.pool, fields).await?;
    let mut refused = sync::refused(&state.pool).await?;
    let refused_more = refused.len().saturating_sub(REFUSED_ROWS);
    refused.truncate(REFUSED_ROWS);
    let time = |t: &Option<String>| t.as_deref().map(|t| fmt.datetime(t)).unwrap_or_default();
    Ok(Some(SyncView {
        attention: s.needs_attention(),
        problem: problem_text(tr, &s),
        paused: s.paused,
        running: s.running,
        last_run: time(&s.last_run_at),
        next_run: if s.paused { String::new() } else { time(&s.next_run_at) },
        on_list: tr.t_code(
            "brevo-sync-on-list-count",
            &[("done".to_string(), s.on_list.to_string()), ("total".to_string(), selection.recipients.len().to_string())],
        ),
        refused,
        refused_more,
        blocked: selection.skipped.iter().filter(|(r, _)| *r == Skip::BlockedInBrevo).count(),
    }))
}

fn account_label(c: &Connection) -> String {
    if c.account_name.trim().is_empty() {
        c.account_email.clone()
    } else {
        format!("{} ({})", c.account_name.trim(), c.account_email)
    }
}

/// What goes where, for the summary: "First name → VORNAME".
struct FieldRow {
    label: String,
    attribute: String,
}

fn field_rows(tr: &Tr, fields: &Mapping) -> Vec<FieldRow> {
    brevo::FIELDS
        .iter()
        .filter_map(|f| fields.get(*f).map(|a| FieldRow { label: tr.t_enum("brevo-field", f), attribute: a.clone() }))
        .collect()
}

#[derive(Deserialize)]
pub(super) struct DoneQuery {
    #[serde(default)]
    done: Option<String>,
}

// ---- Overview, and step 1: the key ----

#[derive(Template)]
#[template(path = "brevo.html")]
struct BrevoTemplate {
    tr: Tr,
    notice: String,
    account: String,
    list_name: String,
    fields: Vec<FieldRow>,
    has_list: bool,
    confirmed: bool,
    confirmed_note: String,
    /// Once confirmed.
    sync: Option<SyncView>,
}

/// While the integration is off. Someone who just switched it on lands
/// here too: this app hears of it within a minute.
#[derive(Template)]
#[template(path = "brevo_off.html")]
struct BrevoOffTemplate {
    tr: Tr,
}

#[derive(Template)]
#[template(path = "brevo_key.html")]
struct BrevoKeyTemplate {
    tr: Tr,
    /// The account a new key replaces the old one of; empty at first.
    account: String,
    no_secret_key: bool,
    error: String,
}

fn key_page(module: &Brevo, tr: Tr, connection: Option<&Connection>, error: String) -> Response {
    let account = connection.map(account_label).unwrap_or_default();
    HtmlTemplate(BrevoKeyTemplate { account, no_secret_key: module.secret_key.is_none(), error, tr }).into_response()
}

pub(super) async fn brevo_page(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<DoneQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    if !tiny_core::integrations::enabled(tiny_core::integrations::BREVO) {
        crate::require_capability(&caller, "crm.settings.manage")?;
        return Ok((StatusCode::NOT_FOUND, HtmlTemplate(BrevoOffTemplate { tr })).into_response());
    }
    allowed(&caller)?;
    let Some(c) = brevo::connection(&state.pool).await? else {
        return Ok(key_page(&module, tr, None, String::new()));
    };
    let notice = match q.done.as_deref() {
        Some("key") => tr.t("brevo-key-saved"),
        Some("confirmed") => tr.t("brevo-confirmed-notice"),
        Some("sync") => tr.t("brevo-sync-requested"),
        _ => String::new(),
    };
    let fmt = Fmt::from_headers(&headers);
    let confirmed_note = match &c.confirmed_at {
        Some(at) => tr.t_code("brevo-confirmed-note", &[("at".to_string(), fmt.datetime(at)), ("by".to_string(), c.confirmed_by.clone())]),
        None => String::new(),
    };
    let fields = brevo::mapping(&state.pool).await?;
    let sync = if c.confirmed_at.is_some() { sync_view(&state, &tr, &fmt, &fields).await? } else { None };
    Ok(HtmlTemplate(BrevoTemplate {
        notice,
        sync,
        account: account_label(&c),
        fields: field_rows(&tr, &fields),
        has_list: c.list_id.is_some(),
        list_name: c.list_name,
        confirmed: c.confirmed_at.is_some(),
        confirmed_note,
        tr,
    })
    .into_response())
}

pub(super) async fn brevo_key_page(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<Response> {
    allowed(&caller)?;
    let connection = brevo::connection(&state.pool).await?;
    Ok(key_page(&module, tr(&headers), connection.as_ref(), String::new()))
}

#[derive(Deserialize)]
pub(super) struct KeyForm {
    #[serde(default)]
    api_key: String,
}

pub(super) async fn brevo_key_save(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(form): Form<KeyForm>,
) -> AppResult<Response> {
    allowed(&caller)?;
    let tr = tr(&headers);
    let before = brevo::connection(&state.pool).await?;
    let key = form.api_key.trim();
    let error = if key.is_empty() {
        Some(tr.t("brevo-error-key-empty"))
    } else if key.starts_with("xsmtpsib-") {
        // Brevo shows SMTP keys on the same page.
        Some(tr.t("brevo-error-key-smtp"))
    } else if key.len() > 500 || !key.chars().all(|c| c.is_ascii_graphic()) {
        Some(tr.t("brevo-error-key"))
    } else {
        None
    };
    if let Some(error) = error {
        return Ok(key_page(&module, tr, before.as_ref(), error));
    }
    // Before asking Brevo: a key that can't be stored needs no check.
    let sealed = match brevo::seal_key(module.secret_key.as_ref(), key) {
        Ok(s) => s,
        Err(e) => {
            let error = secret_error(&tr, &e);
            return Ok(key_page(&module, tr, before.as_ref(), error));
        }
    };
    let account = match Client::new(&module.url, key).account().await {
        Ok(a) => a,
        Err(e) => {
            let error = api_error(&tr, &e);
            return Ok(key_page(&module, tr, before.as_ref(), error));
        }
    };
    brevo::connect(&state.pool, &sealed, &account).await?;
    tracing::info!(target: "audit", log = "audit", event = "brevo.connected", account = %account.email, by = %crate::caller_label(&caller));
    module.wake.notify_one();
    let ready = brevo::connection(&state.pool).await?.is_some_and(|c| c.list_id.is_some());
    Ok(redirect_response(&headers, if ready { "/settings/brevo?done=key" } else { "/settings/brevo/list" }))
}

pub(super) async fn brevo_disconnect(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    allowed(&caller)?;
    brevo::disconnect(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "brevo.disconnected", by = %crate::caller_label(&caller));
    Ok(redirect_response(&headers, "/settings/brevo"))
}

// ---- Step 2: list and fields ----

struct MapRow {
    field: &'static str,
    label: String,
    options: Vec<SelectOption>,
}

#[derive(Template)]
#[template(path = "brevo_list.html")]
struct BrevoListTemplate {
    tr: Tr,
    account: String,
    revision: i64,
    lists: Vec<SelectOption>,
    rows: Vec<MapRow>,
    error: String,
    /// Brevo didn't answer: only the error shows.
    unavailable: bool,
}

/// What the account offers to choose from.
struct Choices {
    lists: Vec<List>,
    attributes: Vec<String>,
}

async fn choices(state: &AppState, module: &Brevo, tr: &Tr) -> AppResult<Result<Choices, String>> {
    let key = match brevo::api_key(&state.pool, module.secret_key.as_ref()).await? {
        Ok(k) => k,
        Err(e) => return Ok(Err(secret_error(tr, &e))),
    };
    let client = Client::new(&module.url, &key);
    Ok(match tokio::try_join!(client.lists(), client.text_attributes()) {
        Ok((lists, attributes)) => Ok(Choices { lists, attributes }),
        Err(e) => Err(api_error(tr, &e)),
    })
}

/// A first guess for the fields, from the attribute names Brevo and
/// German accounts commonly have. The admin sees and saves it.
fn suggested(attributes: &[String]) -> Mapping {
    [("first_name", ["FIRSTNAME", "VORNAME"].as_slice()), ("last_name", &["LASTNAME", "NACHNAME"]), ("company", &["COMPANY", "FIRMA"])]
        .iter()
        .filter_map(|(field, names)| {
            let found = attributes.iter().find(|a| names.contains(&a.to_uppercase().as_str()))?;
            Some((field.to_string(), found.clone()))
        })
        .collect()
}

fn list_page(tr: Tr, c: &Connection, choices: &Choices, list_id: Option<i64>, fields: &Mapping, error: String) -> Response {
    let mut lists: Vec<SelectOption> = choices
        .lists
        .iter()
        .map(|l| SelectOption { value: l.id.to_string(), label: l.name.clone(), selected: list_id == Some(l.id) })
        .collect();
    if !lists.iter().any(|l| l.selected) {
        lists.insert(0, SelectOption { value: String::new(), label: tr.t("brevo-list-choose"), selected: true });
    }
    let rows = brevo::FIELDS
        .iter()
        .map(|field| {
            let current = fields.get(*field);
            let none = SelectOption { value: String::new(), label: tr.t("brevo-field-not-sent"), selected: current.is_none() };
            let attributes =
                choices.attributes.iter().map(|a| SelectOption { value: a.clone(), label: a.clone(), selected: current == Some(a) });
            MapRow { field, label: tr.t_enum("brevo-field", field), options: std::iter::once(none).chain(attributes).collect() }
        })
        .collect();
    let error = if choices.lists.is_empty() { tr.t("brevo-no-lists") } else { error };
    HtmlTemplate(BrevoListTemplate { account: account_label(c), revision: c.revision, lists, rows, error, unavailable: false, tr })
        .into_response()
}

fn list_unavailable(tr: Tr, c: &Connection, error: String) -> Response {
    HtmlTemplate(BrevoListTemplate {
        account: account_label(c),
        revision: c.revision,
        lists: Vec::new(),
        rows: Vec::new(),
        error,
        unavailable: true,
        tr,
    })
    .into_response()
}

pub(super) async fn brevo_list_page(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<Response> {
    allowed(&caller)?;
    let tr = tr(&headers);
    let Some(c) = brevo::connection(&state.pool).await? else {
        return Ok(redirect_response(&headers, "/settings/brevo"));
    };
    let choices = match choices(&state, &module, &tr).await? {
        Ok(x) => x,
        Err(e) => return Ok(list_unavailable(tr, &c, e)),
    };
    let fields = if c.list_id.is_some() { brevo::mapping(&state.pool).await? } else { suggested(&choices.attributes) };
    Ok(list_page(tr, &c, &choices, c.list_id, &fields, String::new()))
}

/// `revision`, `list` and one `field_<name>` per contact field.
pub(super) async fn brevo_list_save(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(form): Form<std::collections::HashMap<String, String>>,
) -> AppResult<Response> {
    allowed(&caller)?;
    let tr = tr(&headers);
    let Some(c) = brevo::connection(&state.pool).await? else {
        return Ok(redirect_response(&headers, "/settings/brevo"));
    };
    let choices = match choices(&state, &module, &tr).await? {
        Ok(x) => x,
        Err(e) => return Ok(list_unavailable(tr, &c, e)),
    };
    let list_id = form.get("list").and_then(|v| v.parse::<i64>().ok());
    let fields: Mapping = brevo::FIELDS
        .iter()
        .filter_map(|f| form.get(&format!("field_{f}")).filter(|a| !a.is_empty()).map(|a| (f.to_string(), a.clone())))
        .collect();
    let Some(list) = choices.lists.iter().find(|l| Some(l.id) == list_id) else {
        let error = tr.t("brevo-error-list");
        return Ok(list_page(tr, &c, &choices, None, &fields, error));
    };
    let mut used = std::collections::HashSet::new();
    let twice = fields.values().find(|a| !used.insert(a.as_str())).map(|a| ("brevo-error-attribute-twice", a));
    let gone = fields.values().find(|a| !choices.attributes.contains(a)).map(|a| ("brevo-error-attribute-gone", a));
    if let Some((code, attribute)) = twice.or(gone) {
        let error = tr.t_var(code, "attribute", attribute.clone());
        return Ok(list_page(tr, &c, &choices, Some(list.id), &fields, error));
    }
    let revision = form.get("revision").and_then(|v| v.parse().ok()).unwrap_or(-1);
    if !brevo::choose(&state.pool, revision, list, &fields).await? {
        // Someone else changed the setup meanwhile: show the choices
        // again, against the setup as it is now.
        let Some(c) = brevo::connection(&state.pool).await? else {
            return Ok(redirect_response(&headers, "/settings/brevo"));
        };
        let error = tr.t("brevo-error-changed");
        return Ok(list_page(tr, &c, &choices, Some(list.id), &fields, error));
    }
    let sent = fields.iter().map(|(f, a)| format!("{f}={a}")).collect::<Vec<_>>().join(",");
    tracing::info!(target: "audit", log = "audit", event = "brevo.settings_changed", list_id = list.id, list = %list.name, fields = %sent,
        by = %crate::caller_label(&caller));
    Ok(redirect_response(&headers, "/settings/brevo/preview"))
}

// ---- Step 3: preview and confirmation ----

struct PreviewRow {
    contact_id: i64,
    email: String,
    /// One per mapped attribute, in the order of the columns.
    values: Vec<String>,
}

struct SkippedGroup {
    reason: String,
    count: usize,
    /// `(contact id, name)` of the first few.
    contacts: Vec<(i64, String)>,
    more: usize,
}

#[derive(Template)]
#[template(path = "brevo_preview.html")]
struct BrevoPreviewTemplate {
    tr: Tr,
    changed: bool,
    account: String,
    list_name: String,
    revision: i64,
    confirmed: bool,
    total: usize,
    columns: Vec<FieldRow>,
    rows: Vec<PreviewRow>,
    rows_more: usize,
    skipped_total: usize,
    skipped: Vec<SkippedGroup>,
}

pub(super) async fn brevo_preview_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<DoneQuery>,
) -> AppResult<Response> {
    allowed(&caller)?;
    let tr = tr(&headers);
    let c = brevo::connection(&state.pool).await?;
    let Some(c) = c.filter(|c| c.list_id.is_some()) else {
        return Ok(redirect_response(&headers, "/settings/brevo"));
    };
    let fields = brevo::mapping(&state.pool).await?;
    let selection = brevo::selection(&state.pool, &fields).await?;
    let columns = field_rows(&tr, &fields);
    let total = selection.recipients.len();
    let rows: Vec<PreviewRow> = selection
        .recipients
        .into_iter()
        .take(PREVIEW_ROWS)
        .map(|r| PreviewRow {
            contact_id: r.contact_id,
            values: columns.iter().map(|c| r.attributes.get(&c.attribute).cloned().unwrap_or_default()).collect(),
            email: r.email,
        })
        .collect();
    let skipped = Skip::ALL
        .iter()
        .filter_map(|reason| {
            let of: Vec<_> = selection.skipped.iter().filter(|(r, _)| r == reason).collect();
            (!of.is_empty()).then(|| SkippedGroup {
                reason: tr.t_enum("brevo-skip", reason.as_str()),
                count: of.len(),
                contacts: of.iter().take(SKIPPED_ROWS).map(|(_, c)| (c.id, c.name.clone())).collect(),
                more: of.len().saturating_sub(SKIPPED_ROWS),
            })
        })
        .collect();
    Ok(HtmlTemplate(BrevoPreviewTemplate {
        changed: q.done.as_deref() == Some("changed"),
        account: account_label(&c),
        list_name: c.list_name,
        revision: c.revision,
        confirmed: c.confirmed_at.is_some(),
        total,
        rows_more: total - rows.len(),
        columns,
        rows,
        skipped_total: selection.skipped.len(),
        skipped,
        tr,
    })
    .into_response())
}

#[derive(Deserialize)]
pub(super) struct ConfirmForm {
    revision: i64,
}

pub(super) async fn brevo_confirm(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(form): Form<ConfirmForm>,
) -> AppResult<Response> {
    allowed(&caller)?;
    let by = crate::caller_label(&caller);
    if brevo::confirm(&state.pool, form.revision, &by).await? {
        module.wake.notify_one();
        tracing::info!(target: "audit", log = "audit", event = "brevo.confirmed", revision = form.revision, by = %by);
    } else {
        // A second click on the same preview is fine; anything else was
        // made for a setup that is gone.
        let same = brevo::connection(&state.pool).await?.is_some_and(|c| c.revision == form.revision && c.confirmed_at.is_some());
        if !same {
            return Ok(redirect_response(&headers, "/settings/brevo/preview?done=changed"));
        }
    }
    Ok(redirect_response(&headers, "/settings/brevo?done=confirmed"))
}

/// "Sync now", also the way out of a pause.
pub(super) async fn brevo_sync_now(
    State(state): State<AppState>,
    Extension(module): Extension<Brevo>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<Response> {
    allowed(&caller)?;
    sync::request_run(&state.pool, &module).await?;
    tracing::info!(target: "audit", log = "audit", event = "brevo.sync_requested", by = %crate::caller_label(&caller));
    Ok(redirect_response(&headers, "/settings/brevo?done=sync"))
}
