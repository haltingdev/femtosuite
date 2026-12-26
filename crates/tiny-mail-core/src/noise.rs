//! Mail that must never become a ticket: auto-replies, bulk and list
//! mail, bounces, and mail from our own mailbox addresses (loop guard).

use crate::parse::ParsedMail;

/// Why a mail was dropped. The `as_str` value is logged and stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseReason {
    AutoReply,
    Bulk,
    Bounce,
    OwnAddress,
    NoSender,
}

impl NoiseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutoReply => "auto_reply",
            Self::Bulk => "bulk",
            Self::Bounce => "bounce",
            Self::OwnAddress => "own_address",
            Self::NoSender => "no_sender",
        }
    }
}

/// Classify a parsed mail; `None` means it is a real message.
/// `own_addresses` are the addresses of all configured mailboxes
/// (lowercased).
pub fn classify(mail: &ParsedMail, own_addresses: &[String]) -> Option<NoiseReason> {
    let Some(from) = &mail.from else {
        return Some(NoiseReason::NoSender);
    };
    let local = from.email.split('@').next().unwrap_or("");
    if mail.is_report || local.eq_ignore_ascii_case("mailer-daemon") || local.eq_ignore_ascii_case("postmaster") {
        return Some(NoiseReason::Bounce);
    }
    if own_addresses.iter().any(|a| a.eq_ignore_ascii_case(&from.email)) {
        return Some(NoiseReason::OwnAddress);
    }
    if let Some(v) = mail.header("auto-submitted") {
        if !v.trim().eq_ignore_ascii_case("no") {
            return Some(NoiseReason::AutoReply);
        }
    }
    if mail.header("x-autoreply").is_some() || mail.header("x-autorespond").is_some() {
        return Some(NoiseReason::AutoReply);
    }
    if let Some(p) = mail.header("precedence") {
        let p = p.trim().to_ascii_lowercase();
        if p == "auto_reply" {
            return Some(NoiseReason::AutoReply);
        }
        if matches!(p.as_str(), "bulk" | "list" | "junk") {
            return Some(NoiseReason::Bulk);
        }
    }
    None
}
