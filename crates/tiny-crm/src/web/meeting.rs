//! Web UI: the call button on contacts (plan integrations.md, step 1).
//! "Call" opens the signed-in person's own meeting link; "Send meeting
//! link" mails it to the contact from a mailbox they may see, after
//! they checked the text. Only while the `meeting_links` integration
//! is on, and only for people: the stack secret has no link.

use super::*;
use tiny_auth_client::Caller;

/// The call buttons on the contact page.
pub(super) struct CallButtons {
    /// The person's link; empty = none yet, offer the setting instead.
    pub(super) url: String,
    /// Where they enter their link (tiny-auth).
    pub(super) settings_url: String,
}

/// The buttons, or `None` when the integration is off or nobody is
/// signed in.
pub(super) fn call_buttons(state: &AppState, caller: &crate::CallerExt) -> Option<CallButtons> {
    if !tiny_core::integrations::enabled(tiny_core::integrations::MEETING_LINKS) {
        return None;
    }
    let Some(Caller::User(user)) = caller.as_ref().map(|c| &c.0) else {
        return None;
    };
    // tiny-auth checked it when it was saved; check again before it
    // becomes a link here.
    let url = user.meeting_url.as_deref().and_then(|u| tiny_auth_client::api::check_meeting_url(u).ok().flatten()).unwrap_or_default();
    Some(CallButtons { url, settings_url: format!("{}/settings#preferences", state.auth.public_url().trim_end_matches('/')) })
}

#[derive(Template)]
#[template(path = "meeting_link.html")]
pub(super) struct MeetingLinkTemplate {
    tr: Tr,
    contact_id: i64,
    contact_name: String,
    to: String,
    mailboxes: Vec<SelectOption>,
    subject: String,
    body: String,
    error: String,
}

#[derive(Deserialize)]
pub(super) struct MeetingLinkForm {
    mailbox_id: i64,
    subject: String,
    body: String,
}

/// Mailboxes the person may write from: those whose tickets they see
/// (as for replies), if they can send right now.
async fn sending_mailboxes(state: &AppState, caller: &crate::CallerExt) -> AppResult<Vec<Mailbox>> {
    Ok(db::list_visible_mailboxes(&state.pool, &crate::viewer(caller))
        .await?
        .into_iter()
        .filter(|m| m.enabled && !m.needs_reconnect && !m.smtp_host.trim().is_empty())
        .collect())
}

fn mailbox_options(mailboxes: &[Mailbox], selected: Option<i64>) -> Vec<SelectOption> {
    mailboxes
        .iter()
        .map(|m| SelectOption {
            value: m.id.to_string(),
            label: if m.name.trim().is_empty() { m.address.clone() } else { format!("{} <{}>", m.name, m.address) },
            selected: selected == Some(m.id),
        })
        .collect()
}

/// The person's link, or 404 as if the page weren't there.
fn own_link(state: &AppState, caller: &crate::CallerExt) -> AppResult<String> {
    call_buttons(state, caller).map(|b| b.url).filter(|u| !u.is_empty()).ok_or_else(|| AppError::NotFound("no meeting link".to_string()))
}

pub(super) async fn meeting_link_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    // No link of their own yet: to where they enter it, as the contact
    // page's button does.
    if let Some(buttons) = call_buttons(&state, &caller).filter(|b| b.url.is_empty()) {
        return Ok(Redirect::to(&buttons.settings_url).into_response());
    }
    let url = own_link(&state, &caller)?;
    let tr = tr(&headers);
    let contact = db::get_contact(&state.pool, id).await?;
    let mailboxes = sending_mailboxes(&state, &caller).await?;
    let sender = match caller.as_ref().map(|c| &c.0) {
        Some(Caller::User(u)) if !u.name.trim().is_empty() => u.name.trim().to_string(),
        _ => String::new(),
    };
    let body = format!(
        "{}\n\n{}\n{}\n\n{}\n{}",
        tr.t_var("meeting-mail-greeting", "name", contact.name.as_str()),
        tr.t("meeting-mail-text"),
        url,
        tr.t("meeting-mail-closing"),
        sender
    );
    let page = MeetingLinkTemplate {
        contact_id: id,
        contact_name: contact.name,
        to: contact.email,
        mailboxes: mailbox_options(&mailboxes, mailboxes.first().map(|m| m.id)),
        subject: tr.t("meeting-mail-subject"),
        body: body.trim_end().to_string(),
        error: String::new(),
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn meeting_link_send(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<MeetingLinkForm>,
) -> AppResult<Response> {
    own_link(&state, &caller)?;
    let tr = tr(&headers);
    // The recipient is the contact, never a form field.
    let contact = db::get_contact(&state.pool, id).await?;
    let mailboxes = sending_mailboxes(&state, &caller).await?;
    let result = send(&state, &caller, &contact, &mailboxes, &form, &tr).await;
    match result {
        Ok(()) => Ok(redirect_response(&headers, &format!("/contacts/{id}?done=meeting-link-sent"))),
        Err(error) => Ok(HtmlTemplate(MeetingLinkTemplate {
            contact_id: id,
            contact_name: contact.name,
            to: contact.email,
            mailboxes: mailbox_options(&mailboxes, Some(form.mailbox_id)),
            subject: form.subject,
            body: form.body,
            error,
            tr,
        })
        .into_response()),
    }
}

/// Sends the mail; the error is a translated sentence for the form.
async fn send(
    state: &AppState,
    caller: &crate::CallerExt,
    contact: &ContactWithCompany,
    mailboxes: &[Mailbox],
    form: &MeetingLinkForm,
    tr: &Tr,
) -> Result<(), String> {
    let mailbox = mailboxes.iter().find(|m| m.id == form.mailbox_id).ok_or_else(|| tr.t("meeting-mailbox-gone"))?;
    let input = SendMail {
        to: vec![contact.email.trim().to_string()],
        subject: form.subject.trim().to_string(),
        body: form.body.replace("\r\n", "\n"),
        ..Default::default()
    };
    input.validate().map_err(|e| tr.t_code(e.code, &e.args))?;
    let message_id = tiny_mail_core::thread::new_message_id(0, &mailbox.address);
    let mail = tiny_mail_core::OutgoingMail {
        to: input.to,
        subject: input.subject,
        body: input.body,
        message_id: Some(message_id.clone()),
        ..Default::default()
    };
    crate::mail::outbox::send_from(&state.pool, &state.mail, mailbox, mail)
        .await
        .map_err(|e| tr.t_var("meeting-send-failed", "error", e.to_string()))?;
    tracing::info!(target: "audit", log = "audit", event = "contact.meeting_link_sent", contact_id = contact.id, mailbox_id = mailbox.id,
        by = %crate::caller_label(caller), message_id = %message_id);
    Ok(())
}
