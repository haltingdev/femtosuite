//! Web UI: the admin-only mailboxes page (ADR 24) — list, Add/Edit
//! modal (ADR 7), Test connection, Fetch now, Connect/Reconnect with
//! Google or Microsoft. Secrets are write-only: the form never shows
//! a stored password, a blank field keeps it while the server stays
//! the same (ADR 74).

use super::*;
use crate::mail::{fetch, mailboxes, oauth_flow};
use crate::{require_capability, CallerExt};

pub(super) struct MailboxRowView {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) address: String,
    pub(super) auth_label: String,
    pub(super) is_oauth: bool,
    pub(super) oauth_connected: bool,
    pub(super) oauth_account: String,
    pub(super) enabled: bool,
    pub(super) needs_reconnect: bool,
    pub(super) members_only: bool,
    pub(super) server: String,
    pub(super) after_import_label: String,
    pub(super) last_polled: String,
    pub(super) last_error: String,
    /// At its daily limit: nothing is fetched until tomorrow.
    pub(super) paused: bool,
    pub(super) can_fetch: bool,
}

#[derive(Template)]
#[template(path = "mailboxes.html")]
pub(super) struct MailboxesTemplate {
    pub(super) tr: Tr,
    pub(super) mailboxes: Vec<MailboxRowView>,
    pub(super) flash: String,
    pub(super) flash_is_error: bool,
    pub(super) redirect_uri: String,
    pub(super) has_key: bool,
    /// "N mailboxes still use the older member list" ("" = none, ADR 37).
    pub(super) legacy_notice: String,
    /// The caller can convert them (an admin, auth on).
    pub(super) can_convert: bool,
}

pub(super) struct MemberChoice {
    pub(super) id: i64,
    pub(super) label: String,
    pub(super) checked: bool,
}

pub(super) struct MailboxFormView {
    pub(super) action: String,
    pub(super) in_modal: bool,
    pub(super) is_edit: bool,
    pub(super) title: String,
    pub(super) has_error: bool,
    pub(super) error: String,
    /// The wizard step the error belongs to (ADR 33), or empty.
    pub(super) error_step: String,
    pub(super) name: String,
    pub(super) address: String,
    pub(super) enabled: bool,
    pub(super) auto_create_contacts: bool,
    pub(super) triage_options: Vec<SelectOption>,
    pub(super) auth_options: Vec<SelectOption>,
    pub(super) imap_host: String,
    pub(super) imap_port: String,
    pub(super) imap_tls_options: Vec<SelectOption>,
    pub(super) imap_user: String,
    pub(super) has_imap_password: bool,
    pub(super) imap_folder: String,
    pub(super) after_import_options: Vec<SelectOption>,
    pub(super) move_folder: String,
    pub(super) append_sent: bool,
    pub(super) sent_folder: String,
    pub(super) visibility_options: Vec<SelectOption>,
    /// Groups that see a members-only mailbox (ADR 37).
    pub(super) groups: Vec<MemberChoice>,
    /// No group directory (auth off, or tiny-auth unreachable).
    pub(super) directory_missing: bool,
    /// The older per-user list, as names ("" = none): shown, kept, and
    /// converted to a group from the mailbox list.
    pub(super) legacy_members: String,
    pub(super) smtp_host: String,
    pub(super) smtp_port: String,
    pub(super) smtp_tls_options: Vec<SelectOption>,
    pub(super) smtp_user: String,
    pub(super) has_smtp_password: bool,
    pub(super) oauth_client_id: String,
    pub(super) has_oauth_client_secret: bool,
    pub(super) oauth_tenant: String,
    pub(super) redirect_uri: String,
}

#[derive(Template)]
#[template(path = "_mailbox_edit_modal.html")]
pub(super) struct MailboxModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: MailboxFormView,
}

#[derive(Template)]
#[template(path = "mailbox_edit.html")]
pub(super) struct MailboxPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: MailboxFormView,
}

fn enum_options(values: &[&str], current: &str, prefix: &str, tr: &Tr) -> Vec<SelectOption> {
    values.iter().map(|v| SelectOption { value: v.to_string(), label: tr.t_enum(prefix, v), selected: *v == current }).collect()
}

fn form_view(state: &AppState, input: &MailboxInput, existing: Option<&Mailbox>, in_modal: bool, tr: &Tr) -> MailboxFormView {
    let port = |p: Option<i64>| p.map(|p| p.to_string()).unwrap_or_default();
    MailboxFormView {
        action: existing.map(|m| format!("/mailboxes/{}/edit", m.id)).unwrap_or_else(|| "/mailboxes/new".into()),
        in_modal,
        is_edit: existing.is_some(),
        title: match existing {
            Some(m) => tr.t_var("mailbox-edit-heading", "name", m.name.clone()),
            None => tr.t("mailbox-add"),
        },
        has_error: false,
        error: String::new(),
        error_step: String::new(),
        name: input.name.clone(),
        address: input.address.clone(),
        enabled: input.enabled,
        auto_create_contacts: input.auto_create_contacts,
        triage_options: enum_options(
            &MAILBOX_TRIAGE_MODES,
            if input.triage.is_empty() { "off" } else { &input.triage },
            "mailbox-triage",
            tr,
        ),
        auth_options: enum_options(&MAILBOX_AUTH_KINDS, &input.auth_kind, "mailbox-auth", tr),
        imap_host: input.imap_host.clone(),
        imap_port: port(input.imap_port),
        imap_tls_options: enum_options(&IMAP_TLS_MODES, &input.imap_tls, "mailbox-tls", tr),
        imap_user: input.imap_user.clone(),
        has_imap_password: existing.is_some_and(|m| m.has_imap_password),
        imap_folder: input.imap_folder.clone(),
        after_import_options: enum_options(&AFTER_IMPORT_MODES, &input.after_import, "mailbox-after", tr),
        move_folder: input.move_folder.clone(),
        append_sent: input.append_sent,
        sent_folder: input.sent_folder.clone(),
        visibility_options: enum_options(
            &MAILBOX_VISIBILITIES,
            if input.visibility.is_empty() { "everyone" } else { &input.visibility },
            "mailbox-visibility",
            tr,
        ),
        groups: group_choices(state, input.group_ids.as_deref().unwrap_or(existing.map(|m| m.group_ids.as_slice()).unwrap_or(&[]))),
        directory_missing: state.mail.staff.groups().is_none(),
        legacy_members: existing.map(|m| member_names(state, &m.member_ids)).unwrap_or_default(),
        smtp_host: input.smtp_host.clone(),
        smtp_port: port(input.smtp_port),
        smtp_tls_options: enum_options(&SMTP_TLS_MODES, &input.smtp_tls, "mailbox-tls", tr),
        smtp_user: input.smtp_user.clone(),
        has_smtp_password: existing.is_some_and(|m| m.has_smtp_password),
        oauth_client_id: input.oauth_client_id.clone(),
        has_oauth_client_secret: existing.is_some_and(|m| m.has_oauth_client_secret),
        oauth_tenant: input.oauth_tenant.clone(),
        redirect_uri: state.mail.oauth_redirect_uri(),
    }
}

/// Everyone in the user directory, plus stored members it doesn't
/// list (shown by id, so saving doesn't drop them silently).
fn group_choices(state: &AppState, selected: &[i64]) -> Vec<MemberChoice> {
    let groups = state.mail.staff.groups().unwrap_or_default();
    let mut out: Vec<MemberChoice> =
        groups.iter().map(|g| MemberChoice { id: g.id, label: g.name.clone(), checked: selected.contains(&g.id) }).collect();
    for id in selected {
        if !groups.iter().any(|g| g.id == *id) {
            out.push(MemberChoice { id: *id, label: format!("#{id}"), checked: true });
        }
    }
    out
}

/// "Name, Name" for user ids from the directory (`#id` if unknown).
fn member_names(state: &AppState, ids: &[i64]) -> String {
    let users = state.mail.staff.users();
    ids.iter()
        .map(|id| {
            users
                .iter()
                .find(|u| u.id == *id)
                .map(|u| if u.name.trim().is_empty() { u.email.clone() } else { u.name.clone() })
                .unwrap_or_else(|| format!("#{id}"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The form step (`mb-step-<id>` in the template) whose fields an
/// error code is about, so the wizard opens there (ADR 33).
fn error_step(code: &str) -> &'static str {
    match code {
        "mailbox-oauth-client-required" => "oauth",
        "mailbox-smtp-host-required" => "smtp",
        "mailbox-visibility-invalid" => "access",
        "mailbox-tls-invalid"
        | "mailbox-port-invalid"
        | "mailbox-folder-required"
        | "mailbox-move-folder-required"
        | "mailbox-imap-host-required"
        | "mailbox-user-required"
        | "mailbox-host-invalid"
        | "mailbox-plaintext-remote"
        | "mailbox-host-internal"
        | "mailbox-after-import-invalid" => "imap",
        _ => "basics",
    }
}

fn render_form(form: MailboxFormView, tr: Tr) -> Response {
    if form.in_modal {
        HtmlTemplate(MailboxModalTemplate { tr, form }).into_response()
    } else {
        HtmlTemplate(MailboxPageTemplate { tr, form }).into_response()
    }
}

#[derive(Deserialize)]
pub(super) struct MailboxFormInput {
    name: String,
    address: String,
    #[serde(default)]
    enabled: Option<String>,
    #[serde(default)]
    auto_create_contacts: Option<String>,
    #[serde(default)]
    auth_kind: String,
    #[serde(default)]
    imap_host: String,
    #[serde(default)]
    imap_port: String,
    #[serde(default)]
    imap_tls: String,
    #[serde(default)]
    imap_user: String,
    #[serde(default)]
    imap_password: String,
    #[serde(default)]
    imap_folder: String,
    #[serde(default)]
    after_import: String,
    #[serde(default)]
    move_folder: String,
    #[serde(default)]
    append_sent: Option<String>,
    #[serde(default)]
    sent_folder: String,
    #[serde(default)]
    smtp_host: String,
    #[serde(default)]
    smtp_port: String,
    #[serde(default)]
    smtp_tls: String,
    #[serde(default)]
    smtp_user: String,
    #[serde(default)]
    smtp_password: String,
    #[serde(default)]
    clear_smtp_password: Option<String>,
    #[serde(default)]
    oauth_client_id: String,
    #[serde(default)]
    oauth_client_secret: String,
    #[serde(default)]
    oauth_tenant: String,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    triage: String,
    /// Set by the form, so an empty group list clears the groups.
    #[serde(default)]
    groups_present: Option<String>,
    /// Group checkboxes arrive as `group_<group id>=1`.
    #[serde(flatten)]
    rest: std::collections::HashMap<String, String>,
}

impl MailboxFormInput {
    /// The contract input; `Err` with a code when a port isn't a number.
    fn to_contract(&self) -> Result<MailboxInput, ValidationError> {
        self.convert(true)
    }

    /// Everything that was typed, with unreadable ports left blank:
    /// what the form shows again next to a port error.
    fn to_contract_lenient(&self) -> MailboxInput {
        self.convert(false).expect("lenient conversion never fails")
    }

    fn convert(&self, strict: bool) -> Result<MailboxInput, ValidationError> {
        let port = |s: &str| -> Result<Option<i64>, ValidationError> {
            let s = s.trim();
            if s.is_empty() {
                return Ok(None);
            }
            match s.parse::<i64>() {
                Ok(p) => Ok(Some(p)),
                Err(_) if strict => Err(ValidationError::new("mailbox-port-invalid").arg("value", s)),
                Err(_) => Ok(None),
            }
        };
        // Write-only: a blank field keeps the stored secret (None).
        let secret = |s: &str| if s.is_empty() { None } else { Some(s.to_string()) };
        Ok(MailboxInput {
            name: self.name.trim().to_string(),
            address: self.address.trim().to_string(),
            enabled: self.enabled.is_some(),
            auto_create_contacts: self.auto_create_contacts.is_some(),
            auth_kind: if self.auth_kind.is_empty() { "password".into() } else { self.auth_kind.clone() },
            imap_host: self.imap_host.trim().to_string(),
            imap_port: port(&self.imap_port)?,
            imap_tls: if self.imap_tls.is_empty() { "tls".into() } else { self.imap_tls.clone() },
            imap_user: self.imap_user.trim().to_string(),
            imap_password: secret(&self.imap_password),
            imap_folder: if self.imap_folder.trim().is_empty() { "INBOX".into() } else { self.imap_folder.trim().to_string() },
            after_import: if self.after_import.is_empty() { "track".into() } else { self.after_import.clone() },
            move_folder: self.move_folder.trim().to_string(),
            append_sent: self.append_sent.is_some(),
            sent_folder: self.sent_folder.trim().to_string(),
            smtp_host: self.smtp_host.trim().to_string(),
            smtp_port: port(&self.smtp_port)?,
            smtp_tls: if self.smtp_tls.is_empty() { "starttls".into() } else { self.smtp_tls.clone() },
            smtp_user: self.smtp_user.trim().to_string(),
            smtp_password: if self.clear_smtp_password.is_some() { Some(String::new()) } else { secret(&self.smtp_password) },
            oauth_client_id: self.oauth_client_id.trim().to_string(),
            oauth_client_secret: secret(&self.oauth_client_secret),
            oauth_tenant: self.oauth_tenant.trim().to_string(),
            visibility: if self.visibility.is_empty() { "everyone".into() } else { self.visibility.clone() },
            triage: if self.triage.is_empty() { "off".into() } else { self.triage.clone() },
            group_ids: self.groups_present.as_ref().map(|_| {
                let mut ids: Vec<i64> = self.rest.keys().filter_map(|k| k.strip_prefix("group_")?.parse().ok()).collect();
                ids.sort_unstable();
                ids
            }),
            // The older list is never edited here; the conversion
            // replaces it (ADR 37).
            member_ids: None,
        })
    }
}

#[derive(Deserialize)]
pub(super) struct MailboxFlash {
    #[serde(default)]
    done: Option<String>,
    #[serde(default)]
    created: Option<usize>,
    #[serde(default)]
    converted: Option<usize>,
    #[serde(default)]
    appended: Option<usize>,
    #[serde(default)]
    dropped: Option<usize>,
    #[serde(default)]
    queued: Option<usize>,
    #[serde(default)]
    failed: Option<String>,
}

fn flash_text(f: &MailboxFlash, tr: &Tr) -> (String, bool) {
    if let Some(code) = &f.failed {
        // Only known codes are rendered; anything else shows nothing.
        let known = [
            "mailbox-oauth-state-invalid",
            "mailbox-oauth-failed",
            "mailbox-oauth-denied",
            "mailbox-secret-key-missing",
            "mailbox-oauth-client-required",
            "mailbox-fetch-failed",
            "mailbox-fetch-busy",
            "mailbox-tickets-off",
            "mailbox-daily-limit-reached",
            "mailbox-needs-reconnect",
            "mailbox-delete-restricted",
            "mailbox-convert-not-admin",
            "mailbox-convert-failed",
        ];
        if known.contains(&code.as_str()) {
            return (tr.t(code), true);
        }
        return (String::new(), false);
    }
    match f.done.as_deref() {
        Some("saved") => (tr.t("mailbox-saved"), false),
        Some("deleted") => (tr.t("mailbox-deleted"), false),
        Some("connected") => (tr.t("mailbox-connected"), false),
        Some("converted") => (tr.t_var("mailbox-converted", "count", f.converted.unwrap_or(0) as i64), false),
        Some("fetched") => {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("created", f.created.unwrap_or(0));
            args.set("appended", f.appended.unwrap_or(0));
            args.set("dropped", f.dropped.unwrap_or(0));
            args.set("queued", f.queued.unwrap_or(0));
            (tr.t_args("mailbox-fetched", Some(&args)), false)
        }
        _ => (String::new(), false),
    }
}

async fn render_list(state: &AppState, caller: &CallerExt, headers: &HeaderMap, flash: (String, bool)) -> AppResult<Response> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let mailboxes = db::list_mailboxes(&state.pool).await?;
    let paused = crate::mail::usage::paused_today(&state.pool, &state.mail).await?;
    let legacy_count = mailboxes.iter().filter(|m| !m.member_ids.is_empty()).count();
    let can_convert = state.auth.is_enabled() && caller.as_ref().is_some_and(|c| c.is_admin());
    let rows = mailboxes
        .into_iter()
        .map(|m| MailboxRowView {
            id: m.id,
            auth_label: tr.t_enum("mailbox-auth", &m.auth_kind),
            is_oauth: m.auth_kind != "password",
            oauth_connected: m.oauth_connected,
            oauth_account: m.oauth_account.clone(),
            enabled: m.enabled,
            needs_reconnect: m.needs_reconnect,
            members_only: m.visibility == "members",
            server: if m.imap_host.is_empty() { String::new() } else { format!("{}:{} · {}", m.imap_host, m.imap_port, m.imap_folder) },
            after_import_label: tr.t_enum("mailbox-after", &m.after_import),
            last_polled: m.last_polled_at.as_deref().map(|t| fmt.datetime(t)).unwrap_or_default(),
            last_error: m.last_error.clone(),
            paused: paused.contains(&m.id),
            can_fetch: !m.imap_host.is_empty(),
            name: m.name,
            address: m.address,
        })
        .collect();
    let legacy_notice = if legacy_count == 0 { String::new() } else { tr.t_var("mailbox-legacy-notice", "count", legacy_count as i64) };
    Ok(HtmlTemplate(MailboxesTemplate {
        tr,
        mailboxes: rows,
        flash: flash.0,
        flash_is_error: flash.1,
        redirect_uri: state.mail.oauth_redirect_uri(),
        has_key: state.mail.secret_key.is_some(),
        legacy_notice,
        can_convert,
    })
    .into_response())
}

pub(super) async fn mailboxes_page(
    State(state): State<AppState>,
    caller: CallerExt,
    headers: HeaderMap,
    Query(flash): Query<MailboxFlash>,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let f = flash_text(&flash, &tr(&headers));
    render_list(&state, &caller, &headers, f).await
}

pub(super) async fn new_mailbox(State(state): State<AppState>, caller: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let tr = tr(&headers);
    let input = MailboxInput {
        enabled: true,
        auto_create_contacts: true,
        auth_kind: "password".into(),
        imap_tls: "tls".into(),
        imap_folder: "INBOX".into(),
        after_import: "track".into(),
        move_folder: "Tickets/Imported".into(),
        sent_folder: "Sent".into(),
        smtp_tls: "starttls".into(),
        ..Default::default()
    };
    state.mail.staff.refresh_groups(&state.auth).await;
    Ok(render_form(form_view(&state, &input, None, is_htmx(&headers), &tr), tr))
}

pub(super) async fn create_mailbox_web(
    State(state): State<AppState>,
    caller: CallerExt,
    headers: HeaderMap,
    Form(form): Form<MailboxFormInput>,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    save(&state, &headers, &form, None).await
}

pub(super) async fn edit_mailbox(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let tr = tr(&headers);
    let m = db::get_mailbox(&state.pool, id).await?;
    let input = mailboxes::input_from(&m);
    state.mail.staff.refresh_groups(&state.auth).await;
    Ok(render_form(form_view(&state, &input, Some(&m), is_htmx(&headers), &tr), tr))
}

pub(super) async fn save_mailbox_edit(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MailboxFormInput>,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let existing = db::get_mailbox(&state.pool, id).await?;
    save(&state, &headers, &form, Some(existing)).await
}

async fn save(state: &AppState, headers: &HeaderMap, form: &MailboxFormInput, existing: Option<Mailbox>) -> AppResult<Response> {
    let tr = tr(headers);
    let in_modal = is_htmx(headers);
    let input = form.to_contract();
    let result = match &input {
        Ok(i) => i.validate(),
        Err(e) => Err(e.clone()),
    };
    state.mail.staff.refresh_groups(&state.auth).await;
    let show_error = |code: &str, args: &[(String, String)], input: &MailboxInput| {
        let mut view = form_view(state, input, existing.as_ref(), in_modal, &tr);
        view.has_error = true;
        view.error = tr.t_code(code, args);
        view.error_step = error_step(code).to_string();
        render_form(view, tr.clone())
    };
    let fallback = form.to_contract_lenient();
    if let Err(e) = result {
        return Ok(show_error(e.code, &e.args, input.as_ref().unwrap_or(&fallback)));
    }
    let input = input.expect("validated");
    if let Err(e) = crate::mail::check_hosts(&input, state.mail.internal_hosts).await {
        return Ok(show_error(e.code, &e.args, &input));
    }
    let key = state.mail.secret_key.as_ref();
    let saved = match &existing {
        Some(m) => mailboxes::update(&state.pool, key, m.id, &input).await,
        None => mailboxes::create(&state.pool, key, &input).await,
    };
    match saved {
        Ok(_) => Ok(redirect_response(headers, "/mailboxes?done=saved")),
        Err(e) => match e.code() {
            Some(code) => Ok(show_error(code, &[], &input)),
            None => Err(AppError::Internal(anyhow::anyhow!("saving mailbox: {e:?}"))),
        },
    }
}

pub(super) async fn delete_mailbox_web(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    db::get_mailbox(&state.pool, id).await?;
    match mailboxes::delete(&state.pool, &state.mail.mail_dir, id).await {
        Ok(()) => Ok(redirect_response(&headers, "/mailboxes?done=deleted")),
        Err(mailboxes::DeleteError::RestrictedWithTickets) => {
            Ok(redirect_response(&headers, "/mailboxes?failed=mailbox-delete-restricted"))
        }
        Err(mailboxes::DeleteError::Db(e)) => Err(e.into()),
    }
}

pub(super) async fn test_mailbox_web(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let tr = tr(&headers);
    let m = db::get_mailbox(&state.pool, id).await?;
    let (imap, smtp) = fetch::test_connection(&state.pool, &state.mail, &m).await;
    let line = |label: &str, r: Result<String, String>| match r {
        Ok(detail) => format!("{label}: {} {detail}", tr.t("mailbox-test-ok")),
        Err(e) => format!("{label}: {e}"),
    };
    let ok = imap.is_ok() && smtp.is_ok();
    let text = format!(
        "{} · {}",
        line("IMAP", imap.map(|n| tr.t_var("mailbox-test-messages", "count", n as i64))),
        line("SMTP", smtp.map(|_| String::new())),
    );
    render_list(&state, &caller, &headers, (text, !ok)).await
}

pub(super) async fn fetch_mailbox_web(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    db::get_mailbox(&state.pool, id).await?;
    let target = match fetch::fetch_mailbox(&state.pool, &state.mail, id).await {
        Ok(r) if r.paused && r.created + r.appended + r.queued == 0 => "/mailboxes?failed=mailbox-daily-limit-reached".into(),
        Ok(r) => format!(
            "/mailboxes?done=fetched&created={}&appended={}&queued={}&dropped={}",
            r.created,
            r.appended,
            r.queued,
            r.dropped + r.skipped_too_large + r.failed
        ),
        Err(fetch::FetchError::TicketsOff) => "/mailboxes?failed=mailbox-tickets-off".into(),
        Err(fetch::FetchError::Busy) => "/mailboxes?failed=mailbox-fetch-busy".into(),
        Err(fetch::FetchError::NeedsReconnect) => "/mailboxes?failed=mailbox-needs-reconnect".into(),
        // The detail is on the mailbox row (last_error).
        Err(_) => "/mailboxes?failed=mailbox-fetch-failed".into(),
    };
    Ok(redirect_response(&headers, &target))
}

pub(super) async fn oauth_start_web(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let m = db::get_mailbox(&state.pool, id).await?;
    match oauth_flow::start(&state.mail, &m, &crate::caller_label(&caller)) {
        Ok(url) => Ok(Redirect::to(&url).into_response()),
        Err(e) => Ok(Redirect::to(&format!("/mailboxes?failed={}", e.code())).into_response()),
    }
}

#[derive(Deserialize)]
pub(super) struct OAuthCallback {
    #[serde(default)]
    state: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    error: Option<String>,
}

pub(super) async fn oauth_callback_web(
    State(state): State<AppState>,
    caller: CallerExt,
    Query(q): Query<OAuthCallback>,
) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    if q.error.is_some() || q.code.is_empty() {
        state.mail.oauth_pending.lock().unwrap().remove(&q.state);
        return Ok(Redirect::to("/mailboxes?failed=mailbox-oauth-denied").into_response());
    }
    match oauth_flow::finish(&state.pool, &state.mail, &q.state, &q.code, &crate::caller_label(&caller)).await {
        Ok(_) => Ok(Redirect::to("/mailboxes?done=connected").into_response()),
        Err(e) => {
            tracing::warn!(target: "audit", log = "audit", event = "mailbox.oauth_failed", error = ?e);
            Ok(Redirect::to(&format!("/mailboxes?failed={}", e.code())).into_response())
        }
    }
}

/// "Convert to groups": every mailbox's older member list becomes a
/// tiny-auth group, acting as the signed-in admin (ADR 37).
pub(super) async fn convert_members_web(State(state): State<AppState>, caller: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let token = tiny_core::web::session_token(&headers);
    let by = crate::caller_label(&caller);
    let to = match crate::mail::mailboxes::convert_members_to_groups(&state.pool, &state.auth, token.as_deref(), &by).await {
        Ok(done) => {
            state.mail.staff.refresh_groups(&state.auth).await;
            format!("/mailboxes?done=converted&converted={}", done.len())
        }
        Err(crate::mail::mailboxes::ConvertError::NotAdmin | crate::mail::mailboxes::ConvertError::NoAuth) => {
            "/mailboxes?failed=mailbox-convert-not-admin".to_string()
        }
        Err(e) => {
            tracing::warn!(error = ?e, "converting mailbox members to groups failed");
            "/mailboxes?failed=mailbox-convert-failed".to_string()
        }
    };
    Ok(Redirect::to(&to).into_response())
}
