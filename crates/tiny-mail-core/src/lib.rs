//! Shared mail code for the Tiny suite (email-tickets plan, ADR 32):
//!
//! - [`smtp`] — sending (moved from tiny-auth; tiny-auth and tiny-crm
//!   both use it),
//! - [`parse`] — MIME parsing into the fields a ticket needs,
//! - [`noise`] — auto-replies, bulk mail, bounces and loops,
//! - [`thread`] — ticket tags, reply subjects, References and quote
//!   stripping,
//! - [`imap`] — fetching (async-imap, rustls),
//! - [`oauth`] — OAuth2 for Google and Microsoft mailboxes,
//! - [`authres`] — what the receiving server says about the sender
//!   (`Authentication-Results`),
//! - [`domain`] — the DNS records a mail provider needs: what is there,
//!   what to change,
//! - [`backend`] — the IMAP/SMTP operations behind a trait, with an
//!   in-memory [`backend::FakeBackend`] for tests.
//!
//! Everything here is about mail, nothing about tickets: tiny-crm owns
//! the pipeline that turns a parsed mail into a ticket message.

pub mod authres;
pub mod backend;
pub mod domain;
pub mod files;
pub mod imap;
pub mod noise;
pub mod oauth;
pub mod parse;
pub mod smtp;
pub mod thread;

pub use backend::{FakeBackend, ImapSession, MailBackend, RealBackend, Resolver};
pub use imap::{ImapAuth, ImapConfig, ImapTls};
pub use noise::{classify, NoiseReason};
pub use parse::{parse, Addr, ParsedMail};
pub use smtp::{MailAttachment, OutgoingMail, SmtpAuth, SmtpConfig, SmtpTls};

/// A boxed future of a mail operation.
pub type BoxFut<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, MailError>> + Send + 'a>>;

/// A mail operation failed. `Auth` means the login itself was refused
/// (wrong password, revoked token): retrying won't help until an admin
/// fixes the credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MailError {
    Auth(String),
    Connect(String),
    Protocol(String),
    /// The server refused the message permanently (5xx).
    Rejected(String),
    /// The mail could not be built (bad address, no recipient).
    Invalid(String),
}

impl MailError {
    pub fn is_auth(&self) -> bool {
        matches!(self, Self::Auth(_))
    }
}

impl std::fmt::Display for MailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auth(m) => write!(f, "login failed: {m}"),
            Self::Connect(m) | Self::Protocol(m) | Self::Rejected(m) | Self::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for MailError {}
