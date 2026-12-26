//! Domain and API types for tiny-crm.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// A validation failure with a stable machine-readable `code` and
/// interpolation `args`. Each contract crate carries its own copy
/// (ADR 4 dependency rule); the shape is identical across crates so
/// apps render them uniformly via `Tr::t_code`. The ftl key equals
/// the code exactly; apps without a translation fall back to English.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub args: Vec<(String, String)>,
}

impl ValidationError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ValidationError {}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Company {
    pub id: i64,
    pub name: String,
    /// The company's default addressee (one of its contacts).
    #[serde(default)]
    pub primary_contact_id: Option<i64>,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Contact {
    pub id: i64,
    pub company_id: Option<i64>,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub notes: String,
    /// `manual` (typed in) or `email` (auto-created from an inbound mail).
    #[serde(default = "default_contact_source")]
    pub source: String,
    /// The mailbox whose mail created this contact (`source = email`).
    #[serde(default)]
    pub source_mailbox_id: Option<i64>,
    /// Marketing consent: `unknown`, `agreed` or `unsubscribed`. Changed
    /// only through `PUT /contacts/{id}/consent`.
    #[serde(default = "crate::consent::default_consent")]
    pub marketing_consent: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A contact joined with its company name, for display purposes.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct ContactWithCompany {
    pub id: i64,
    pub company_id: Option<i64>,
    pub company_name: Option<String>,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub notes: String,
    /// `manual` (typed in) or `email` (auto-created from an inbound mail).
    #[serde(default = "default_contact_source")]
    pub source: String,
    /// The mailbox whose mail created this contact (`source = email`).
    #[serde(default)]
    pub source_mailbox_id: Option<i64>,
    /// Marketing consent: `unknown`, `agreed` or `unsubscribed`. Changed
    /// only through `PUT /contacts/{id}/consent`.
    #[serde(default = "crate::consent::default_consent")]
    pub marketing_consent: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Deal {
    pub id: i64,
    pub contact_id: Option<i64>,
    pub title: String,
    pub value_cents: i64,
    /// ISO 4217 currency code of `value_cents` (e.g. "EUR", "USD").
    pub currency: String,
    pub stage: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A deal joined with its contact name, for display purposes.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct DealWithContact {
    pub id: i64,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub title: String,
    pub value_cents: i64,
    /// ISO 4217 currency code of `value_cents` (e.g. "EUR", "USD").
    pub currency: String,
    pub stage: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Ticket {
    pub id: i64,
    pub contact_id: Option<i64>,
    pub subject: String,
    pub status: String,
    /// The mailbox the ticket came in through (`None` = entered by hand).
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    /// Who wrote in, when no contact is linked (or before it was).
    #[serde(default)]
    pub requester_email: String,
    #[serde(default)]
    pub requester_name: String,
    /// One of the admin-managed ticket categories (`None` = not set).
    #[serde(default)]
    pub category_id: Option<i64>,
    /// `low`, `normal`, `high` or `urgent`.
    #[serde(default = "default_priority")]
    pub priority: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

/// A ticket joined with its contact name, for display purposes.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct TicketWithContact {
    pub id: i64,
    pub contact_id: Option<i64>,
    pub contact_name: Option<String>,
    pub subject: String,
    pub status: String,
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    #[serde(default)]
    pub mailbox_name: Option<String>,
    #[serde(default)]
    pub requester_email: String,
    #[serde(default)]
    pub requester_name: String,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub category_name: Option<String>,
    /// `low`, `normal`, `high` or `urgent`.
    #[serde(default = "default_priority")]
    pub priority: String,
    pub created_at: String,
    /// Tag names, sorted (filled by the queries that need them).
    #[sqlx(skip)]
    #[serde(default)]
    pub tags: Vec<String>,
}

fn default_priority() -> String {
    "normal".to_string()
}

/// A tag on one kind of record (`scope`). Names are unique per scope,
/// ignoring case.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Tag {
    pub id: i64,
    /// `company`, `contact`, `ticket` or `deal`.
    pub scope: String,
    pub name: String,
    pub created_at: String,
    /// How many records carry the tag (in lists that count it).
    #[sqlx(default)]
    #[serde(default)]
    pub uses: i64,
}

/// A ticket category from the admin-managed list.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct TicketCategory {
    pub id: i64,
    pub name: String,
    /// Sort order in pickers (ascending).
    pub position: i64,
    /// Archived categories stay on old tickets but are not offered.
    pub archived: bool,
    pub created_at: String,
    /// How many tickets use it (in lists that count it).
    #[sqlx(default)]
    #[serde(default)]
    pub uses: i64,
}

/// One change on a ticket: who set which field from what to what.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct TicketEvent {
    pub id: i64,
    pub ticket_id: i64,
    /// `status`, `category` or `priority`.
    pub field: String,
    /// The status or priority value, or the category id; `""` = none.
    pub old_value: String,
    pub new_value: String,
    /// tiny-auth user id of who made the change, if a person did.
    pub actor_user_id: Option<i64>,
    /// Display label of who made the change (name, email, `stack`, `dev`).
    pub actor_label: String,
    /// `manual` (web, REST, MCP) or `mail` (an inbound mail reopened it).
    pub source: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Message {
    pub id: i64,
    pub ticket_id: i64,
    pub direction: String,
    /// The text shown in the thread; for mail, quoted history is cut.
    pub body: String,
    /// The full text of a mail, quoted history included (empty for
    /// messages typed in by hand).
    #[serde(default)]
    pub body_full: String,
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    /// The `Message-ID` header (without brackets).
    #[serde(default)]
    pub message_id: Option<String>,
    #[serde(default)]
    pub from_email: String,
    #[serde(default)]
    pub from_name: String,
    /// Comma-separated recipients.
    #[serde(default)]
    pub to_emails: String,
    #[serde(default)]
    pub cc_emails: String,
    #[serde(default)]
    pub subject: String,
    /// Attachments in the mail (kept in the raw .eml, not imported yet).
    #[serde(default)]
    pub attachments: i64,
    /// tiny-auth user id of who wrote an outbound message.
    #[serde(default)]
    pub author_user_id: Option<i64>,
    /// Display label of the author (email, `stack` or `dev`).
    #[serde(default)]
    pub author_label: String,
    /// `none` (not mailed), `queued`, `sent` or `failed`.
    #[serde(default = "default_delivery_status")]
    pub delivery_status: String,
    #[serde(default)]
    pub delivery_error: String,
    #[serde(default)]
    pub attempts: i64,
    /// When an outbound mail was handed to the SMTP server.
    #[serde(default)]
    pub sent_at: Option<String>,
    pub created_at: String,
}

fn default_delivery_status() -> String {
    "none".to_string()
}

fn default_contact_source() -> String {
    "manual".to_string()
}

/// A mailbox tickets come in through. Secrets (passwords, OAuth client
/// secret and refresh token) are write-only: only `has_*` flags show
/// whether one is stored.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Mailbox {
    pub id: i64,
    pub name: String,
    /// The address replies are sent from.
    pub address: String,
    pub enabled: bool,
    /// Unknown senders become contacts.
    pub auto_create_contacts: bool,
    /// `password`, `oauth_google` or `oauth_microsoft`.
    #[serde(default = "default_auth_kind")]
    pub auth_kind: String,
    #[serde(default)]
    pub imap_host: String,
    #[serde(default)]
    pub imap_port: i64,
    /// `tls`, `starttls` or `none` (local hosts only).
    #[serde(default)]
    pub imap_tls: String,
    #[serde(default)]
    pub imap_user: String,
    #[serde(default)]
    pub imap_folder: String,
    /// `track`, `move` or `flag`.
    #[serde(default)]
    pub after_import: String,
    #[serde(default)]
    pub move_folder: String,
    /// Copy sent replies into `sent_folder` over IMAP.
    #[serde(default)]
    pub append_sent: bool,
    #[serde(default)]
    pub sent_folder: String,
    /// `everyone` or `members` (admins always see every ticket).
    #[serde(default = "default_visibility")]
    pub visibility: String,
    /// Triage inbox: `off`, `unknown_senders` or `all` (plan mail-triage.md).
    #[serde(default = "default_triage")]
    pub triage: String,
    /// tiny-auth groups whose members see a `members` mailbox's tickets.
    #[serde(default)]
    #[sqlx(skip)]
    pub group_ids: Vec<i64>,
    /// The older per-user list (tiny-auth user ids), still honoured
    /// until an admin converts it to a group (ADR 37).
    #[serde(default)]
    #[sqlx(skip)]
    pub member_ids: Vec<i64>,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: i64,
    #[serde(default)]
    pub smtp_tls: String,
    /// Empty = the IMAP user.
    #[serde(default)]
    pub smtp_user: String,
    #[serde(default)]
    pub oauth_client_id: String,
    #[serde(default)]
    pub oauth_tenant: String,
    /// The account that signed in with OAuth.
    #[serde(default)]
    pub oauth_account: String,
    #[serde(default)]
    pub has_imap_password: bool,
    #[serde(default)]
    pub has_smtp_password: bool,
    #[serde(default)]
    pub has_oauth_client_secret: bool,
    #[serde(default)]
    pub oauth_connected: bool,
    #[serde(default)]
    pub last_uid: i64,
    #[serde(default)]
    pub last_polled_at: Option<String>,
    #[serde(default)]
    pub last_error: String,
    /// The login was refused: fetching and sending pause until new
    /// credentials are saved or the OAuth account is reconnected.
    #[serde(default)]
    pub needs_reconnect: bool,
    pub created_at: String,
}

fn default_auth_kind() -> String {
    "password".to_string()
}

pub const MAILBOX_AUTH_KINDS: [&str; 3] = ["password", "oauth_google", "oauth_microsoft"];
pub const IMAP_TLS_MODES: [&str; 3] = ["tls", "starttls", "none"];
pub const SMTP_TLS_MODES: [&str; 3] = ["tls", "starttls", "none"];
pub const AFTER_IMPORT_MODES: [&str; 3] = ["track", "move", "flag"];
/// Who sees a mailbox's tickets.
pub const MAILBOX_VISIBILITIES: [&str; 2] = ["everyone", "members"];

fn default_visibility() -> String {
    "everyone".to_string()
}

/// Which new mail waits in the triage inbox. Replies to tickets never do.
pub const MAILBOX_TRIAGE_MODES: [&str; 3] = ["off", "unknown_senders", "all"];

fn default_triage() -> String {
    "off".to_string()
}

/// Create or update a mailbox. Secrets are write-only: `None` keeps the
/// stored value on update (and means "none" on create), `Some("")`
/// clears it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct MailboxInput {
    pub name: String,
    pub address: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub auto_create_contacts: bool,
    #[serde(default = "default_auth_kind")]
    pub auth_kind: String,
    /// Empty for OAuth kinds = the provider's preset.
    #[serde(default)]
    pub imap_host: String,
    /// `None` = the usual port for `imap_tls`.
    #[serde(default)]
    pub imap_port: Option<i64>,
    #[serde(default = "default_imap_tls")]
    pub imap_tls: String,
    #[serde(default)]
    pub imap_user: String,
    #[serde(default)]
    pub imap_password: Option<String>,
    #[serde(default = "default_folder")]
    pub imap_folder: String,
    #[serde(default = "default_after_import")]
    pub after_import: String,
    #[serde(default)]
    pub move_folder: String,
    /// Copy sent replies into `sent_folder` over IMAP.
    #[serde(default)]
    pub append_sent: bool,
    /// Defaults to `Sent`.
    #[serde(default)]
    pub sent_folder: String,
    /// `everyone` (default) or `members`.
    #[serde(default)]
    pub visibility: String,
    /// `off` (default, also when empty), `unknown_senders` or `all`.
    #[serde(default)]
    pub triage: String,
    /// Replaces the groups that see a `members` mailbox; `None` keeps them.
    #[serde(default)]
    pub group_ids: Option<Vec<i64>>,
    /// Replaces the older per-user list; `None` keeps it. Prefer groups.
    #[serde(default)]
    pub member_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: Option<i64>,
    #[serde(default = "default_smtp_tls")]
    pub smtp_tls: String,
    #[serde(default)]
    pub smtp_user: String,
    #[serde(default)]
    pub smtp_password: Option<String>,
    #[serde(default)]
    pub oauth_client_id: String,
    #[serde(default)]
    pub oauth_client_secret: Option<String>,
    #[serde(default)]
    pub oauth_tenant: String,
}

fn default_true() -> bool {
    true
}
fn default_imap_tls() -> String {
    "tls".to_string()
}
fn default_smtp_tls() -> String {
    "starttls".to_string()
}
fn default_folder() -> String {
    "INBOX".to_string()
}
fn default_after_import() -> String {
    "track".to_string()
}

/// A host on this machine or the compose network (localhost, loopback,
/// a dotless service name): the only hosts plaintext mail may go to.
/// Same rule as tiny-mail-core's SMTP/IMAP (ADR 27); a copy, so the contract
/// stays free of shared dependencies.
pub fn is_stack_local_host(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return false;
    }
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        || (!host.contains('.') && !host.contains(':'))
}

fn plausible_host(host: &str) -> bool {
    let host = host.trim();
    !host.is_empty() && host.len() <= 253 && !host.contains(|c: char| c.is_whitespace() || matches!(c, '/' | '@' | '?' | '#'))
}

impl MailboxInput {
    pub fn is_oauth(&self) -> bool {
        self.auth_kind != "password"
    }

    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        if !is_plausible_email(&self.address) {
            return Err(ValidationError::new("email-invalid").arg("value", self.address.trim()));
        }
        if !MAILBOX_AUTH_KINDS.contains(&self.auth_kind.as_str()) {
            return Err(ValidationError::new("mailbox-auth-invalid").arg("allowed", MAILBOX_AUTH_KINDS.join(", ")));
        }
        if !IMAP_TLS_MODES.contains(&self.imap_tls.as_str()) || !SMTP_TLS_MODES.contains(&self.smtp_tls.as_str()) {
            return Err(ValidationError::new("mailbox-tls-invalid").arg("allowed", IMAP_TLS_MODES.join(", ")));
        }
        if !self.visibility.is_empty() && !MAILBOX_VISIBILITIES.contains(&self.visibility.as_str()) {
            return Err(ValidationError::new("mailbox-visibility-invalid").arg("allowed", MAILBOX_VISIBILITIES.join(", ")));
        }
        if !self.triage.is_empty() && !MAILBOX_TRIAGE_MODES.contains(&self.triage.as_str()) {
            return Err(ValidationError::new("mailbox-triage-invalid").arg("allowed", MAILBOX_TRIAGE_MODES.join(", ")));
        }
        if !AFTER_IMPORT_MODES.contains(&self.after_import.as_str()) {
            return Err(ValidationError::new("mailbox-after-import-invalid").arg("allowed", AFTER_IMPORT_MODES.join(", ")));
        }
        for port in [self.imap_port, self.smtp_port].into_iter().flatten() {
            if !(1..=65535).contains(&port) {
                return Err(ValidationError::new("mailbox-port-invalid").arg("value", port.to_string()));
            }
        }
        if self.imap_folder.trim().is_empty() {
            return Err(ValidationError::new("mailbox-folder-required"));
        }
        if self.after_import == "move" && self.move_folder.trim().is_empty() {
            return Err(ValidationError::new("mailbox-move-folder-required"));
        }
        // OAuth kinds have preset hosts; password logins need both.
        if !self.is_oauth() {
            if !plausible_host(&self.imap_host) {
                return Err(ValidationError::new("mailbox-imap-host-required"));
            }
            if !plausible_host(&self.smtp_host) {
                return Err(ValidationError::new("mailbox-smtp-host-required"));
            }
            if self.imap_user.trim().is_empty() {
                return Err(ValidationError::new("mailbox-user-required"));
            }
        } else {
            for host in [&self.imap_host, &self.smtp_host] {
                if !host.trim().is_empty() && !plausible_host(host) {
                    return Err(ValidationError::new("mailbox-host-invalid").arg("value", host.trim()));
                }
            }
            if self.oauth_client_id.trim().is_empty() {
                return Err(ValidationError::new("mailbox-oauth-client-required"));
            }
        }
        // Plaintext only to a relay/server on this machine or network.
        for (tls, host) in [(&self.imap_tls, &self.imap_host), (&self.smtp_tls, &self.smtp_host)] {
            if tls == "none" && !is_stack_local_host(host) {
                return Err(ValidationError::new("mailbox-plaintext-remote").arg("host", host.trim()));
            }
        }
        Ok(())
    }
}

/// Query of `GET /api/v1/tickets`: `mailbox` filters by mailbox id
/// (`none` = tickets entered by hand).
pub const TICKETS_WITHOUT_MAILBOX: &str = "none";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Stats {
    pub companies: i64,
    pub contacts: i64,
    pub deals: i64,
    /// Open pipeline value, grouped by currency (never sum different
    /// currencies together — same rule as tiny-orders, ADR 15).
    pub open_deal_value: Vec<CurrencyAmount>,
    pub tickets_open: i64,
    pub tickets_pending: i64,
    pub tickets_closed: i64,
}

/// A monetary total in a single currency.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct CurrencyAmount {
    pub currency: String,
    pub cents: i64,
}

// ---- Input types (API / web forms / MCP tool arguments) ----

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateCompany {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateContact {
    pub name: String,
    pub company_id: Option<i64>,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateDeal {
    pub title: String,
    pub contact_id: Option<i64>,
    #[serde(default)]
    pub value_cents: i64,
    /// ISO 4217 currency code. Empty or omitted = the CRM server's
    /// default (`TINY_DEFAULT_CURRENCY`, else EUR), filled in by the
    /// server, so the contract itself never reads configuration (ADR 4).
    #[serde(default)]
    pub currency: String,
    #[serde(default = "default_stage")]
    pub stage: String,
}

fn default_stage() -> String {
    "lead".to_string()
}

/// Currencies offered in the deal form's picker. Deals in any other
/// valid currency keep working; the picker also lists the current value.
pub const COMMON_CURRENCIES: [&str; 6] = ["EUR", "USD", "GBP", "CHF", "CAD", "AUD"];

/// A plausibility check for ISO 4217 currency codes: exactly three
/// ASCII letters, uppercased before comparison.
pub fn is_plausible_currency(code: &str) -> bool {
    let code = code.trim();
    code.len() == 3 && code.chars().all(|c| c.is_ascii_alphabetic())
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTicket {
    pub subject: String,
    pub contact_id: Option<i64>,
    /// `low`, `normal`, `high` or `urgent`; omitted = `normal`.
    #[serde(default)]
    pub priority: Option<String>,
    /// A ticket category id; omitted = none.
    #[serde(default)]
    pub category_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateMessage {
    pub ticket_id: i64,
    /// "inbound" (customer wrote in) or "outbound" (we replied).
    pub direction: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTicketStatus {
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketPriority {
    /// `low`, `normal`, `high` or `urgent`.
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketCategory {
    /// A ticket category id, or `null` to clear it.
    pub category_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListTicketsParams {
    /// Optional filter: "open", "pending" or "closed".
    pub status: Option<String>,
    /// Optional filter: a mailbox id, or "none" for tickets entered by hand.
    #[serde(default)]
    pub mailbox: Option<String>,
    /// Optional filter: "low", "normal", "high" or "urgent".
    #[serde(default)]
    pub priority: Option<String>,
    /// Optional filter: a ticket category id.
    #[serde(default)]
    pub category_id: Option<i64>,
    /// Optional tag name (case-insensitive) — only tickets with that tag.
    #[serde(default)]
    pub tag: Option<String>,
    /// Order: "newest" (the default) or "priority" (urgent first, then
    /// newest within a priority).
    #[serde(default)]
    pub sort: Option<String>,
}

/// How a ticket list is ordered.
pub const TICKET_SORTS: [&str; 2] = ["newest", "priority"];

/// A parsed mailbox filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MailboxFilter {
    #[default]
    Any,
    None,
    Id(i64),
}

impl ListTicketsParams {
    pub fn mailbox_filter(&self) -> Result<MailboxFilter, ValidationError> {
        match self.mailbox.as_deref().map(str::trim) {
            None | Some("") => Ok(MailboxFilter::Any),
            Some(TICKETS_WITHOUT_MAILBOX) => Ok(MailboxFilter::None),
            Some(v) => v.parse::<i64>().map(MailboxFilter::Id).map_err(|_| ValidationError::new("mailbox-filter-invalid").arg("value", v)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TicketIdParam {
    pub ticket_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketStatusParams {
    pub ticket_id: i64,
    /// "open", "pending" or "closed".
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketPriorityParams {
    pub ticket_id: i64,
    /// "low", "normal", "high" or "urgent".
    pub priority: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketCategoryParams {
    pub ticket_id: i64,
    /// A ticket category id (see list_ticket_categories), or null to clear it.
    pub category_id: Option<i64>,
}

/// Replace the tags of a company, contact, ticket or deal. Unknown names become new
/// tags; names are matched ignoring case.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTags {
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetCompanyTagsParams {
    pub company_id: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetContactTagsParams {
    pub contact_id: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTicketTagsParams {
    pub ticket_id: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetDealTagsParams {
    pub deal_id: i64,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListTagsParams {
    /// "company", "contact", "ticket" or "deal".
    pub scope: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RenameTag {
    pub name: String,
}

/// Merge a tag into another of the same scope: its records get `into`,
/// then the tag is deleted.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MergeTag {
    pub into: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTicketCategory {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTicketCategory {
    pub name: String,
    #[serde(default)]
    pub archived: bool,
}

/// A ticket together with its full message thread.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TicketThread {
    pub ticket: TicketWithContact,
    pub messages: Vec<Message>,
    /// Who changed status, category and priority, oldest first.
    #[serde(default)]
    pub events: Vec<TicketEvent>,
}

pub const DEAL_STAGES: [&str; 5] = ["lead", "qualified", "proposal", "won", "lost"];
pub const TICKET_STATUSES: [&str; 3] = ["open", "pending", "closed"];
pub const TICKET_PRIORITIES: [&str; 4] = ["low", "normal", "high", "urgent"];
pub const TAG_SCOPES: [&str; 4] = ["company", "contact", "ticket", "deal"];
/// Longest tag name, in characters.
pub const MAX_TAG_LEN: usize = 40;
/// Most tags on one record.
pub const MAX_TAGS_PER_RECORD: usize = 20;
/// Longest ticket category name, in characters.
pub const MAX_CATEGORY_LEN: usize = 60;
pub const MESSAGE_DIRECTIONS: [&str; 2] = ["inbound", "outbound"];
pub const CONTACT_SOURCES: [&str; 2] = ["manual", "email"];
pub const DELIVERY_STATUSES: [&str; 4] = ["none", "queued", "sent", "failed"];

// ---- Validation (shared by REST API, web forms and MCP tools) ----

impl CreateCompany {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        Ok(())
    }
}

impl CreateContact {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        if !self.email.trim().is_empty() && !is_plausible_email(&self.email) {
            return Err(ValidationError::new("email-invalid").arg("value", self.email.trim()));
        }
        Ok(())
    }
}

impl CreateDeal {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.title.trim().is_empty() {
            return Err(ValidationError::new("title-required"));
        }
        // Empty = the server's default currency.
        if !self.currency.trim().is_empty() && !is_plausible_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid").arg("value", self.currency.trim()));
        }
        if !DEAL_STAGES.contains(&self.stage.as_str()) {
            return Err(ValidationError::new("stage-invalid").arg("allowed", DEAL_STAGES.join(", ")));
        }
        Ok(())
    }
}

impl CreateTicket {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.subject.trim().is_empty() {
            return Err(ValidationError::new("subject-required"));
        }
        if let Some(p) = &self.priority {
            validate_priority(p)?;
        }
        Ok(())
    }
}

fn validate_priority(priority: &str) -> Result<(), ValidationError> {
    if !TICKET_PRIORITIES.contains(&priority) {
        return Err(ValidationError::new("priority-invalid").arg("allowed", TICKET_PRIORITIES.join(", ")));
    }
    Ok(())
}

impl SetTicketPriority {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_priority(&self.priority)
    }
}

impl SetTicketPriorityParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_priority(&self.priority)
    }
}

/// Trimmed, de-duplicated (ignoring case) tag names, in the order given.
/// Empty names are dropped.
pub fn normalize_tags(names: &[String]) -> Result<Vec<String>, ValidationError> {
    let mut out: Vec<String> = Vec::new();
    for raw in names {
        let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            continue;
        }
        if name.chars().count() > MAX_TAG_LEN {
            return Err(ValidationError::new("tag-too-long").arg("max", MAX_TAG_LEN.to_string()));
        }
        if name.contains(',') {
            return Err(ValidationError::new("tag-comma").arg("value", name));
        }
        if !out.iter().any(|t| t.to_lowercase() == name.to_lowercase()) {
            out.push(name);
        }
    }
    if out.len() > MAX_TAGS_PER_RECORD {
        return Err(ValidationError::new("tags-too-many").arg("max", MAX_TAGS_PER_RECORD.to_string()));
    }
    Ok(out)
}

/// Tags typed as one comma-separated field (web forms).
pub fn parse_tag_list(raw: &str) -> Result<Vec<String>, ValidationError> {
    let parts: Vec<String> = raw.split(',').map(str::to_string).collect();
    normalize_tags(&parts)
}

impl SetTags {
    pub fn normalized(&self) -> Result<Vec<String>, ValidationError> {
        normalize_tags(&self.tags)
    }
}

impl RenameTag {
    pub fn normalized(&self) -> Result<String, ValidationError> {
        let tags = normalize_tags(std::slice::from_ref(&self.name))?;
        tags.into_iter().next().ok_or_else(|| ValidationError::new("name-required"))
    }
}

fn validate_category_name(name: &str) -> Result<(), ValidationError> {
    if name.trim().is_empty() {
        return Err(ValidationError::new("name-required"));
    }
    if name.trim().chars().count() > MAX_CATEGORY_LEN {
        return Err(ValidationError::new("category-too-long").arg("max", MAX_CATEGORY_LEN.to_string()));
    }
    Ok(())
}

impl CreateTicketCategory {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_category_name(&self.name)
    }
}

impl UpdateTicketCategory {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_category_name(&self.name)
    }
}

impl CreateMessage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.body.trim().is_empty() {
            return Err(ValidationError::new("body-required"));
        }
        if !MESSAGE_DIRECTIONS.contains(&self.direction.as_str()) {
            return Err(ValidationError::new("direction-invalid").arg("allowed", MESSAGE_DIRECTIONS.join(", ")));
        }
        Ok(())
    }
}

impl UpdateTicketStatus {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !TICKET_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", TICKET_STATUSES.join(", ")));
        }
        Ok(())
    }
}

impl ListTicketsParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.mailbox_filter()?;
        if let Some(p) = &self.priority {
            validate_priority(p)?;
        }
        if let Some(s) = &self.sort {
            if !TICKET_SORTS.contains(&s.as_str()) {
                return Err(ValidationError::new("sort-invalid").arg("allowed", TICKET_SORTS.join(", ")));
            }
        }
        if let Some(s) = &self.status {
            if !TICKET_STATUSES.contains(&s.as_str()) {
                return Err(ValidationError::new("status-invalid").arg("allowed", TICKET_STATUSES.join(", ")));
            }
        }
        Ok(())
    }
}

impl SetTicketStatusParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !TICKET_STATUSES.contains(&self.status.as_str()) {
            return Err(ValidationError::new("status-invalid").arg("allowed", TICKET_STATUSES.join(", ")));
        }
        Ok(())
    }
}

// ---- Reverse links: tasks from tiny-projects linked to CRM records ----

/// A task from tiny-projects that links back to a CRM contact or deal.
/// Resolved at read time via tiny-projects' REST API.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LinkedTask {
    pub task_id: i64,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub project_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct LinkedTasksParams {
    pub contact_id: Option<i64>,
    pub deal_id: Option<i64>,
}

impl LinkedTasksParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match (self.contact_id, self.deal_id) {
            (Some(_), Some(_)) => Err(ValidationError::new("linked-task-exactly-one")),
            (None, None) => Err(ValidationError::new("linked-task-required")),
            _ => Ok(()),
        }
    }
}

// ---- Update types (full-replace PUT payloads) ----

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateContact {
    pub name: String,
    pub company_id: Option<i64>,
    pub email: String,
    pub phone: String,
    pub notes: String,
}

impl From<&ContactWithCompany> for UpdateContact {
    fn from(c: &ContactWithCompany) -> Self {
        Self { name: c.name.clone(), company_id: c.company_id, email: c.email.clone(), phone: c.phone.clone(), notes: c.notes.clone() }
    }
}

impl UpdateContact {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        if !self.email.trim().is_empty() && !is_plausible_email(&self.email) {
            return Err(ValidationError::new("email-invalid").arg("value", self.email.trim()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateCompany {
    pub name: String,
    /// One of the company's contacts, or `null` for none. Omitted in
    /// older clients = none.
    #[serde(default)]
    pub primary_contact_id: Option<i64>,
}

impl From<&Company> for UpdateCompany {
    fn from(c: &Company) -> Self {
        Self { name: c.name.clone(), primary_contact_id: c.primary_contact_id }
    }
}

impl UpdateCompany {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() {
            return Err(ValidationError::new("name-required"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateDeal {
    pub title: String,
    pub contact_id: Option<i64>,
    pub value_cents: i64,
    /// ISO 4217 currency code of `value_cents`.
    pub currency: String,
    pub stage: String,
}

/// `PUT /api/v1/deals/{id}/stage`: sets only the stage, so another
/// app can move a deal on without writing back the rest of it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SetDealStage {
    /// One of [`DEAL_STAGES`].
    pub stage: String,
    /// Only if the deal is at one of these stages now; empty is always.
    /// Otherwise the deal comes back as it is.
    #[serde(default)]
    pub only_from: Vec<String>,
}

impl SetDealStage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if [&self.stage].into_iter().chain(&self.only_from).all(|s| DEAL_STAGES.contains(&s.as_str())) {
            return Ok(());
        }
        Err(ValidationError::new("stage-invalid").arg("allowed", DEAL_STAGES.join(", ")))
    }
}

impl From<&Deal> for UpdateDeal {
    fn from(d: &Deal) -> Self {
        Self {
            title: d.title.clone(),
            contact_id: d.contact_id,
            value_cents: d.value_cents,
            currency: d.currency.clone(),
            stage: d.stage.clone(),
        }
    }
}

impl UpdateDeal {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.title.trim().is_empty() {
            return Err(ValidationError::new("title-required"));
        }
        if !is_plausible_currency(&self.currency) {
            return Err(ValidationError::new("currency-invalid").arg("value", self.currency.trim()));
        }
        if !DEAL_STAGES.contains(&self.stage.as_str()) {
            return Err(ValidationError::new("stage-invalid").arg("allowed", DEAL_STAGES.join(", ")));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTicket {
    pub subject: String,
    pub contact_id: Option<i64>,
}

impl From<&TicketWithContact> for UpdateTicket {
    fn from(t: &TicketWithContact) -> Self {
        Self { subject: t.subject.clone(), contact_id: t.contact_id }
    }
}

impl UpdateTicket {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.subject.trim().is_empty() {
            return Err(ValidationError::new("subject-required"));
        }
        Ok(())
    }
}

// ---- Filtered list params (targeted lookups, ADR 16) ----
//
// Enrichment and sync must not fetch entire collections when only a
// few records are needed: callers pass `ids` (comma-separated) or
// `email` (exact, case-insensitive) and get just the matching rows.

/// Parse a comma-separated id list (`"1,2,3"`) into ids.
/// Empty/blank entries are skipped; non-numeric entries are an error.
pub fn parse_ids(raw: &Option<String>) -> Result<Option<Vec<i64>>, ValidationError> {
    let Some(raw) = raw else { return Ok(None) };
    let ids: Result<Vec<i64>, _> = raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| s.parse::<i64>()).collect();
    match ids {
        Ok(v) if v.is_empty() => Ok(None),
        Ok(v) => Ok(Some(v)),
        Err(_) => Err(ValidationError::new("ids-invalid")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListContactsParams {
    /// Optional comma-separated contact ids — returns only those contacts.
    pub ids: Option<String>,
    /// Optional exact email match (case-insensitive).
    pub email: Option<String>,
    /// Optional comma-separated emails (case-insensitive) — returns the
    /// contacts having any of them; at most [`MAX_EMAILS_PER_LOOKUP`].
    pub emails: Option<String>,
    /// Optional tag name (case-insensitive) — only contacts with that tag.
    #[serde(default)]
    pub tag: Option<String>,
    /// Optional marketing consent (`unknown`, `agreed`, `unsubscribed`) —
    /// only contacts with that status; combines with `tag`.
    #[serde(default)]
    pub consent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListCompaniesParams {
    /// Optional tag name (case-insensitive) — only companies with that tag.
    #[serde(default)]
    pub tag: Option<String>,
}

/// Upper bound for one `?emails=` lookup; clients batch above it.
pub const MAX_EMAILS_PER_LOOKUP: usize = 100;

/// Split a comma-separated email list (trimmed, lowercased, empties
/// dropped); errors above [`MAX_EMAILS_PER_LOOKUP`].
pub fn parse_emails(raw: &Option<String>) -> Result<Option<Vec<String>>, ValidationError> {
    let Some(raw) = raw else { return Ok(None) };
    let emails: Vec<String> = raw.split(',').map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()).collect();
    if emails.len() > MAX_EMAILS_PER_LOOKUP {
        return Err(ValidationError::new("emails-limit").arg("max", MAX_EMAILS_PER_LOOKUP.to_string()));
    }
    Ok(Some(emails))
}

impl ListContactsParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        parse_ids(&self.ids)?;
        parse_emails(&self.emails)?;
        match self.consent.as_deref() {
            Some(c) if !crate::CONSENT_STATUSES.contains(&c) => {
                Err(ValidationError::new("consent-status-invalid").arg("allowed", crate::CONSENT_STATUSES.join(", ")))
            }
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, Default)]
pub struct ListDealsParams {
    /// Optional comma-separated deal ids — returns only those deals.
    pub ids: Option<String>,
    /// Optional tag name (case-insensitive) — only deals with that tag.
    #[serde(default)]
    pub tag: Option<String>,
}

impl ListDealsParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        parse_ids(&self.ids).map(|_| ())
    }
}

/// A plausibility check for email addresses: one `@`, a non-empty local
/// part, a domain with a dot and no empty labels, no whitespace or
/// control characters, at most 254 characters. Deliberately not RFC 5322:
/// the real check is whether mail arrives. Each contract crate carries
/// its own copy so the contracts stay free of shared dependencies.
pub fn is_plausible_email(email: &str) -> bool {
    let email = email.trim();
    if email.is_empty() || email.len() > 254 {
        return false;
    }
    if email.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | ',' | ';' | '"')) {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !domain.contains('@')
        && domain.contains('.')
        && domain.split('.').all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

/// `POST /api/v1/mailboxes/{id}/fetch`: what one fetch round did.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MailboxFetchResult {
    pub created: usize,
    pub appended: usize,
    pub duplicates: usize,
    pub dropped: usize,
    /// New mail now waiting in the triage inbox.
    #[serde(default)]
    pub queued: usize,
    pub skipped_too_large: usize,
    /// Mail skipped because importing it kept failing.
    #[serde(default)]
    pub failed: usize,
    /// More messages are waiting (the per-poll limit was reached).
    pub more: bool,
}

/// `POST /api/v1/mailboxes/{id}/test`: IMAP and SMTP login checks.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MailboxTestResult {
    pub imap_ok: bool,
    /// Messages in the watched folder (when IMAP worked).
    pub imap_messages: Option<u32>,
    pub imap_error: Option<String>,
    pub smtp_ok: bool,
    pub smtp_error: Option<String>,
}

// ---- Mail for other apps (ADR 43) ----

/// A mailbox other apps may send from: `GET /api/v1/mailboxes/senders`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MailSender {
    pub id: i64,
    pub name: String,
    pub address: String,
    /// Enabled, with an SMTP server, and its login not refused.
    pub ready: bool,
}

/// A file to send, base64 in JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MailAttachmentInput {
    pub filename: String,
    pub content_type: String,
    pub data_base64: String,
}

/// `POST /api/v1/mailboxes/{id}/send`: one mail, sent now.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct SendMail {
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub attachments: Vec<MailAttachmentInput>,
}

/// Limits of [`SendMail`].
pub const MAX_SEND_RECIPIENTS: usize = 10;
pub const MAX_SEND_SUBJECT: usize = 300;
pub const MAX_SEND_BODY: usize = 20_000;
pub const MAX_SEND_ATTACHMENTS: usize = 5;
/// Base64 characters over all attachments (about 7.5 MB of files).
pub const MAX_SEND_ATTACHMENT_CHARS: usize = 10_000_000;

impl SendMail {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let recipients = self.to.iter().chain(&self.cc);
        if self.to.is_empty() {
            return Err(ValidationError::new("send-recipient-required"));
        }
        if self.to.len() + self.cc.len() > MAX_SEND_RECIPIENTS {
            return Err(ValidationError::new("send-too-many-recipients").arg("max", MAX_SEND_RECIPIENTS.to_string()));
        }
        for r in recipients {
            if !is_plausible_email(r.trim()) {
                return Err(ValidationError::new("email-invalid").arg("value", r.as_str()));
            }
        }
        if self.subject.trim().is_empty() || self.subject.chars().count() > MAX_SEND_SUBJECT {
            return Err(ValidationError::new("send-subject-invalid").arg("max", MAX_SEND_SUBJECT.to_string()));
        }
        if self.body.chars().count() > MAX_SEND_BODY {
            return Err(ValidationError::new("send-body-too-long").arg("max", MAX_SEND_BODY.to_string()));
        }
        if self.attachments.len() > MAX_SEND_ATTACHMENTS
            || self.attachments.iter().map(|a| a.data_base64.len()).sum::<usize>() > MAX_SEND_ATTACHMENT_CHARS
        {
            return Err(ValidationError::new("send-attachments-too-large"));
        }
        if self.attachments.iter().any(|a| a.filename.trim().is_empty() || a.filename.contains(['/', '\\', '"'])) {
            return Err(ValidationError::new("send-attachment-name-invalid"));
        }
        Ok(())
    }
}

/// What `POST /api/v1/mailboxes/{id}/send` answers when the mail is out.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct SentMail {
    /// Without angle brackets.
    pub message_id: String,
    pub from: String,
}

// ---- Triage inbox (plan mail-triage.md) ----

/// Why a mail was not a ticket.
pub const INBOX_DISMISS_REASONS: [&str; 4] = ["marketing", "newsletter", "spam", "other"];

/// What to do about the sender: `create` a contact, `link` an existing
/// one (`contact_id`), or `none`.
pub const INBOX_CONTACT_ACTIONS: [&str; 3] = ["create", "link", "none"];

/// A mail in the triage inbox, waiting or decided.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct InboxMail {
    pub id: i64,
    pub mailbox_id: i64,
    #[sqlx(default)]
    #[serde(default)]
    pub mailbox_name: Option<String>,
    /// Set on a follow-up: the waiting mail it joins.
    pub parent_id: Option<i64>,
    /// `waiting`, `accepted` or `dismissed`.
    pub status: String,
    pub from_email: String,
    pub from_name: String,
    /// Who wrote in (the original sender of a mail forwarded by staff).
    pub requester_email: String,
    pub requester_name: String,
    pub to_emails: String,
    pub cc_emails: String,
    pub subject: String,
    /// The text without quoted history; empty once stripped.
    pub body: String,
    pub attachments: i64,
    pub received_at: String,
    /// `marketing`, `newsletter`, `spam` or `other` (dismissed only).
    pub dismiss_reason: String,
    /// `created`, `linked` or `none` once decided.
    pub contact_action: String,
    pub contact_id: Option<i64>,
    pub ticket_id: Option<i64>,
    pub joined_existing: bool,
    pub category_id: Option<i64>,
    pub priority: String,
    pub decided_by_label: String,
    pub decided_at: Option<String>,
    pub stripped_at: Option<String>,
    /// Dismissed on arrival because the sender is blocked.
    #[sqlx(default)]
    #[serde(default)]
    pub by_rule: bool,
    /// A contact whose email matches the requester, if any.
    #[sqlx(default)]
    #[serde(default)]
    pub known_contact_id: Option<i64>,
    #[sqlx(default)]
    #[serde(default)]
    pub known_contact_name: Option<String>,
    /// How many follow-ups joined this mail.
    #[sqlx(default)]
    #[serde(default)]
    pub follow_ups: i64,
}

/// A waiting mail with its follow-ups, oldest first.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InboxThread {
    pub mail: InboxMail,
    #[serde(default)]
    pub follow_ups: Vec<InboxMail>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ListInboxParams {
    /// Only this mailbox.
    #[serde(default)]
    pub mailbox_id: Option<i64>,
    /// `waiting` (default), `accepted` or `dismissed`.
    #[serde(default)]
    pub status: Option<String>,
}

impl ListInboxParams {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match self.status.as_deref() {
            None | Some("waiting" | "accepted" | "dismissed") => Ok(()),
            Some(_) => Err(ValidationError::new("inbox-status-invalid").arg("allowed", "waiting, accepted, dismissed")),
        }
    }
}

fn validate_contact_choice(contact: &str, contact_id: Option<i64>) -> Result<(), ValidationError> {
    if !contact.is_empty() && !INBOX_CONTACT_ACTIONS.contains(&contact) {
        return Err(ValidationError::new("inbox-contact-invalid").arg("allowed", INBOX_CONTACT_ACTIONS.join(", ")));
    }
    if contact == "link" && contact_id.is_none() {
        return Err(ValidationError::new("inbox-contact-required"));
    }
    Ok(())
}

/// "This is a ticket": open a new one, or add the mail to `ticket_id`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AcceptInboxMail {
    /// Add the mail to this existing ticket instead of opening one.
    #[serde(default)]
    pub ticket_id: Option<i64>,
    /// New tickets only.
    #[serde(default)]
    pub category_id: Option<i64>,
    /// New tickets only; default "normal".
    #[serde(default)]
    pub priority: Option<String>,
    /// "create", "link" (with contact_id) or "none". Empty: link the
    /// sender's existing contact, else follow the mailbox's
    /// auto-create setting.
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub contact_id: Option<i64>,
}

impl AcceptInboxMail {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(p) = &self.priority {
            validate_priority(p)?;
        }
        validate_contact_choice(&self.contact, self.contact_id)
    }
}

/// "Not a ticket".
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DismissInboxMail {
    /// "marketing", "newsletter", "spam" or "other".
    pub reason: String,
    /// "create", "link" (with contact_id) or "none" (default).
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub contact_id: Option<i64>,
    /// Also dismiss this sender's future mail to this mailbox, with the
    /// same reason. Replies to tickets still arrive.
    #[serde(default)]
    pub block_sender: bool,
}

impl DismissInboxMail {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !INBOX_DISMISS_REASONS.contains(&self.reason.as_str()) {
            return Err(ValidationError::new("inbox-reason-invalid").arg("allowed", INBOX_DISMISS_REASONS.join(", ")));
        }
        validate_contact_choice(&self.contact, self.contact_id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InboxIdParam {
    pub inbox_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AcceptInboxMailParams {
    pub inbox_id: i64,
    #[serde(flatten)]
    pub decision: AcceptInboxMail,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DismissInboxMailParams {
    pub inbox_id: i64,
    #[serde(flatten)]
    pub decision: DismissInboxMail,
}

/// Most mails one bulk decision takes (as many as the inbox lists).
pub const MAX_INBOX_BULK: usize = 500;

fn validate_bulk_ids(ids: &[i64]) -> Result<(), ValidationError> {
    if ids.is_empty() || ids.len() > MAX_INBOX_BULK {
        return Err(ValidationError::new("inbox-bulk-size").arg("max", MAX_INBOX_BULK.to_string()));
    }
    Ok(())
}

/// Open a new ticket for each of these waiting mails. Senders are
/// handled as in [`AcceptInboxMail`] without a contact choice.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AcceptInboxMails {
    pub ids: Vec<i64>,
    #[serde(default)]
    pub category_id: Option<i64>,
    /// Default "normal".
    #[serde(default)]
    pub priority: Option<String>,
}

impl AcceptInboxMails {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_bulk_ids(&self.ids)?;
        self.priority.as_deref().map_or(Ok(()), validate_priority)
    }
}

/// None of these waiting mails is a ticket.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct DismissInboxMails {
    pub ids: Vec<i64>,
    /// "marketing", "newsletter", "spam" or "other".
    pub reason: String,
    /// Also block each sender, as in [`DismissInboxMail`].
    #[serde(default)]
    pub block_sender: bool,
}

impl DismissInboxMails {
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_bulk_ids(&self.ids)?;
        self.each().validate()
    }

    /// The decision made on each mail.
    pub fn each(&self) -> DismissInboxMail {
        DismissInboxMail { reason: self.reason.clone(), block_sender: self.block_sender, ..Default::default() }
    }
}

/// What a bulk decision did. Each mail is decided on its own.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InboxBulkResult {
    pub decided: Vec<i64>,
    /// Left alone: already decided, or no mail the caller can see.
    pub skipped: Vec<i64>,
}

/// A sender whose mail to one mailbox is dismissed on arrival.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct BlockedSender {
    pub id: i64,
    pub mailbox_id: i64,
    pub mailbox_name: String,
    pub email: String,
    /// The reason the mail is dismissed with.
    pub reason: String,
    pub created_by_label: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BlockedSenderIdParam {
    pub blocked_sender_id: i64,
}
