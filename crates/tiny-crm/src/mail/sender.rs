//! Whether an incoming mail really comes from the team member its
//! `From` line names.
//!
//! Mail from staff may post into any ticket thread and may forward on a
//! customer's behalf (the requester becomes the forwarded message's
//! sender). `From` is trivial to forge, so those rights need the
//! mailbox's receiving server to vouch for the mail: its
//! `Authentication-Results` header must say `dmarc=pass` for the `From`
//! domain (`tiny_mail_core::authres` has the rule for which header is
//! believed). Everything else is handled like mail from any outside
//! sender.
//!
//! Which server is the mailbox's own, by its authserv-id:
//!
//! 1. `TINY_MAIL_AUTHSERV_ID` names it for one mailbox
//!    (`support@example.com=mx.example.com`),
//! 2. else a mailbox signed in with Google or Microsoft uses that
//!    provider's (`mx.google.com`; Microsoft 365 writes the header
//!    without an id),
//! 3. else `TINY_MAIL_AUTHSERV_ID` names it for all other mailboxes
//!    (`mx.example.com`).
//!
//! Several entries are separated by commas. An entry for all mailboxes
//! does not widen what a Google or Microsoft mailbox believes: its
//! provider would not remove a header claiming another server's id.
//! Without any of the three nobody gets staff rights by mail.

use std::collections::HashMap;

use tiny_crm_api::Mailbox;
use tiny_mail_core::authres::{dmarc_verdict, Trust};
use tiny_mail_core::ParsedMail;

use super::MailSettings;

/// The authserv-id of Gmail and Google Workspace.
const GOOGLE_AUTHSERV_ID: &str = "mx.google.com";

/// The authserv-id the dev "Simulate inbound mail" form writes, so a
/// simulated mail from a team member is one. Believed only in dev mode
/// (`TINY_DEV=1`), where sign-in is off anyway.
pub const DEV_AUTHSERV_ID: &str = "dev.tiny.invalid";

/// The authserv-ids of the receiving servers (`TINY_MAIL_AUTHSERV_ID`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthServers {
    /// For mailboxes without an entry of their own.
    all: Vec<String>,
    /// By mailbox address (lowercase).
    by_mailbox: HashMap<String, Vec<String>>,
}

impl AuthServers {
    pub fn from_env() -> Self {
        Self::parse(&tiny_core::config::env_or("TINY_MAIL_AUTHSERV_ID", ""))
    }

    /// `mx.example.com` or `support@example.com=mx.example.com`,
    /// separated by commas.
    pub fn parse(value: &str) -> Self {
        let mut servers = Self::default();
        for entry in value.split(',').map(str::trim).filter(|e| !e.is_empty()) {
            match entry.split_once('=') {
                Some((mailbox, id)) => {
                    let id = id.trim().to_ascii_lowercase();
                    if !id.is_empty() {
                        servers.by_mailbox.entry(mailbox.trim().to_ascii_lowercase()).or_default().push(id);
                    }
                }
                None => servers.all.push(entry.to_ascii_lowercase()),
            }
        }
        servers
    }

    /// Whose `Authentication-Results` header is believed for `mailbox`.
    pub fn trust_for(&self, mailbox: &Mailbox, dev: bool) -> Trust {
        self.trust_for_address(&mailbox.address, &mailbox.auth_kind, dev)
    }

    fn trust_for_address(&self, address: &str, auth_kind: &str, dev: bool) -> Trust {
        let mut trust = match (self.by_mailbox.get(&address.trim().to_ascii_lowercase()), auth_kind) {
            (Some(ids), _) => Trust::ids(ids),
            (None, "oauth_google") => Trust::ids([GOOGLE_AUTHSERV_ID]),
            (None, "oauth_microsoft") => Trust { authserv_ids: Vec::new(), without_id: true },
            (None, _) => Trust::ids(&self.all),
        };
        if dev {
            trust.authserv_ids.push(DEV_AUTHSERV_ID.to_string());
        }
        trust
    }
}

/// Whether `mail` gets a team member's rights: its `From` address is a
/// team member's and the mailbox's receiving server vouches for it.
pub fn is_staff_mail(settings: &MailSettings, mailbox: &Mailbox, mail: &ParsedMail) -> bool {
    let Some(from) = mail.from.as_ref().filter(|from| settings.staff.is_staff(&from.email)) else {
        return false;
    };
    let verdict = dmarc_verdict(mail, &settings.authserv.trust_for(mailbox, settings.dev));
    if !verdict.passed() {
        // Forged, or the server's header isn't known here: worth a look
        // either way. The mail goes on as an outside sender's.
        tracing::warn!(target: "audit", log = "audit", event = "mail.staff_sender_unverified", mailbox_id = mailbox.id,
            from = %from.email, reason = verdict.as_str());
    }
    verdict.passed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mailbox_entry_wins_then_the_provider_then_the_entry_for_all() {
        let servers = AuthServers::parse(" MX.Example.com , Sales@Example.com = mx.sales.example ,, broken= ");
        let trust = |address: &str, auth_kind: &str| servers.trust_for_address(address, auth_kind, false);
        assert_eq!(trust("support@example.com", "password"), Trust::ids(["mx.example.com"]));
        assert_eq!(trust("sales@example.com", "password"), Trust::ids(["mx.sales.example"]));
        assert_eq!(trust("sales@example.com", "oauth_google"), Trust::ids(["mx.sales.example"]));
        assert_eq!(trust("g@example.com", "oauth_google"), Trust::ids(["mx.google.com"]));
        assert_eq!(trust("m@example.com", "oauth_microsoft"), Trust { authserv_ids: vec![], without_id: true });
        // Nothing configured: nobody is believed.
        assert_eq!(AuthServers::default().trust_for_address("support@example.com", "password", false), Trust::default());
        // Dev mode adds the simulation form's id.
        assert_eq!(AuthServers::default().trust_for_address("support@example.com", "password", true), Trust::ids([DEV_AUTHSERV_ID]));
    }
}
