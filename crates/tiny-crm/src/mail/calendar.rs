//! Answers to tiny-calendar's invitations (ADR 93). They come back to the
//! mailbox the invitation went out from, and tiny-calendar notes them. What
//! it doesn't recognise, or can't be asked about, is a mail like any other.

use std::time::Duration;

use tiny_calendar_client::api::InvitationReply;
use tiny_calendar_client::TinyCalendarClient;
use tiny_crm_api::Mailbox;
use tiny_mail_core::authres::{dmarc_verdict, Verdict};
use tiny_mail_core::ParsedMail;

use super::MailSettings;

pub fn client_from_env() -> TinyCalendarClient {
    let url = tiny_core::config::service_url("TINY_CALENDAR_URL", "http://127.0.0.1:3008");
    let client = TinyCalendarClient::with_timeout(url, Duration::from_secs(10));
    match tiny_core::config::stack_secret_from_env() {
        Some(secret) => client.with_token(secret),
        None => client,
    }
}

/// Whether tiny-calendar took the mail as an answer.
pub async fn take_reply(settings: &MailSettings, mailbox: &Mailbox, mail: &ParsedMail) -> bool {
    let (Some(client), Some(calendar), Some(from)) = (&settings.calendar, &mail.calendar, &mail.from) else { return false };
    if !calendar.contains("REPLY") {
        return false;
    }
    // Anyone can write anyone's address into a mail. Where our mail server
    // checked the sender and doesn't vouch for them, a person decides.
    let verdict = dmarc_verdict(mail, &settings.authserv.trust_for(mailbox, settings.dev));
    if matches!(verdict, Verdict::NoPass | Verdict::AmbiguousFrom) {
        return false;
    }
    let reply = InvitationReply { from: from.email.clone(), calendar: calendar.clone() };
    match client.reply_by_mail(&reply).await {
        Ok(answer) => answer.taken,
        Err(e) => {
            tracing::warn!(mailbox_id = mailbox.id, "an answer to an invitation couldn't be handed to tiny-calendar: {e}");
            false
        }
    }
}
