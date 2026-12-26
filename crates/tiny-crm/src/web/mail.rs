//! Web UI: mail on tickets — the raw .eml download and the dev
//! toolbar's "Simulate inbound mail" page (ADR 19, TINY_DEV=1 only).

use super::*;

/// `GET /web/messages/{id}/raw`: the stored original mail.
pub(super) async fn message_raw(State(state): State<AppState>, caller: crate::CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    // The raw mail follows the ticket's visibility.
    db::message_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    let rel = db::message_raw_path(&state.pool, id).await?;
    if rel.is_empty() {
        return Err(AppError::NotFound("no raw mail stored".to_string()));
    }
    let bytes = crate::mail::raw::read(&state.pool, &state.mail.mail_dir, &rel)
        .await
        .map_err(AppError::Internal)?
        .ok_or_else(|| AppError::NotFound("raw mail not found".to_string()))?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "message/rfc822".to_string()),
            (axum::http::header::CONTENT_DISPOSITION, format!("attachment; filename=\"message-{id}.eml\"")),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Template)]
#[template(path = "dev_mail.html")]
pub(super) struct DevMailTemplate {
    pub(super) tr: Tr,
    pub(super) mailbox: String,
    pub(super) ticket_options: Vec<SelectOption>,
}

#[derive(Deserialize)]
pub(super) struct DevMailInput {
    pub(super) from_email: String,
    #[serde(default)]
    pub(super) from_name: String,
    #[serde(default)]
    pub(super) subject: String,
    #[serde(default)]
    pub(super) body: String,
    /// Reply to this ticket (threads via In-Reply-To), empty = new mail.
    #[serde(default)]
    pub(super) reply_to_ticket: Option<String>,
}

fn require_dev(state: &AppState) -> AppResult<()> {
    if state.mail.dev {
        Ok(())
    } else {
        Err(AppError::NotFound("not found".to_string()))
    }
}

pub(super) async fn dev_mail_page(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Response> {
    require_dev(&state)?;
    let tr = tr(&headers);
    let mailbox = db::ensure_dev_mailbox(&state.pool).await?;
    let mut ticket_options = vec![SelectOption { value: String::new(), label: tr.t("dev-mail-new-ticket"), selected: true }];
    ticket_options.extend(db::list_tickets(&state.pool, &crate::viewer(&caller), None).await?.into_iter().map(|t| SelectOption {
        value: t.id.to_string(),
        label: format!("#{} {}", t.id, t.subject),
        selected: false,
    }));
    Ok(HtmlTemplate(DevMailTemplate { tr, mailbox: format!("{} <{}>", mailbox.name, mailbox.address), ticket_options }).into_response())
}

pub(super) async fn dev_mail_submit(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(input): Form<DevMailInput>,
) -> AppResult<Response> {
    require_dev(&state)?;
    let mailbox = db::ensure_dev_mailbox(&state.pool).await?;
    let mut extra = String::new();
    let mut subject = input.subject.trim().to_string();
    if let Some(tid) = parse_optional_id(&input.reply_to_ticket) {
        let ticket = db::get_ticket(&state.pool, &crate::viewer(&caller), tid).await?;
        let last: Option<String> = sqlx::query_scalar(
            "SELECT message_id FROM messages WHERE ticket_id = ? AND message_id IS NOT NULL
             ORDER BY id DESC LIMIT 1",
        )
        .bind(tid)
        .fetch_optional(&state.pool)
        .await?
        .flatten();
        match last {
            Some(id) => extra = format!("In-Reply-To: <{id}>\r\nReferences: <{id}>\r\n"),
            None => subject = format!("{subject} [#{tid}]"),
        }
        if input.subject.trim().is_empty() {
            subject = tiny_mail_core::thread::reply_subject(&ticket.subject, tid);
        }
    }
    let nonce: u64 = rand_nonce();
    let from = if input.from_name.trim().is_empty() {
        input.from_email.trim().to_string()
    } else {
        format!("\"{}\" <{}>", input.from_name.trim().replace('"', ""), input.from_email.trim())
    };
    // The form stands in for the receiving server, so it vouches for the
    // sender as that server would: a simulated mail from a team member
    // is one. The id is believed in dev mode only.
    let vouch = match input.from_email.trim().rsplit_once('@') {
        Some((_, domain)) if !domain.contains(char::is_whitespace) => {
            format!("Authentication-Results: {}; dmarc=pass header.from={domain}\r\n", crate::mail::sender::DEV_AUTHSERV_ID)
        }
        _ => String::new(),
    };
    let raw = format!(
        "{vouch}From: {from}\r\nTo: {to}\r\nSubject: {subject}\r\nMessage-ID: <dev.{nonce:x}@localhost>\r\n{extra}\
         Content-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n",
        to = mailbox.address,
        body = input.body.replace('\n', "\r\n"),
    );
    let outcome = crate::mail::ingest_mail(&state.pool, &state.mail, &mailbox, raw.as_bytes()).await.map_err(AppError::Internal)?;
    let target = match outcome {
        crate::mail::Ingested::Created { ticket_id, .. } | crate::mail::Ingested::Appended { ticket_id, .. } => {
            format!("/tickets/{ticket_id}")
        }
        crate::mail::Ingested::Queued { inbox_id, .. } | crate::mail::Ingested::Blocked { inbox_id } => {
            let root: Option<i64> = sqlx::query_scalar("SELECT COALESCE(parent_id, id) FROM inbox_mails WHERE id = ?")
                .bind(inbox_id)
                .fetch_optional(&state.pool)
                .await?;
            format!("/inbox/{}", root.unwrap_or(inbox_id))
        }
        _ => "/tickets".to_string(),
    };
    Ok(redirect_response(&headers, &target))
}

fn rand_nonce() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    (t as u64) ^ ((t >> 64) as u64)
}
