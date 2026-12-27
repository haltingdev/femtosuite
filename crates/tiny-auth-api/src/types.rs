//! Domain and API types for tiny-auth (ADR 17).
//!
//! Passwordless auth for one isolated stack: magic links + 6-digit
//! codes delivered by email, session cookies shared by all apps in the
//! stack, invite-only account creation beyond the bootstrapped admin.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

pub const SESSION_COOKIE: &str = "tiny_session";
pub const ROLE_ADMIN: &str = "admin";
pub const ROLE_MEMBER: &str = "member";
/// Sees only what is shared with their groups (plan permissions.md).
pub const ROLE_GUEST: &str = "guest";
/// Every role, most rights first.
pub const ROLES: &[&str] = &[ROLE_ADMIN, ROLE_MEMBER, ROLE_GUEST];
/// Longest group name.
pub const MAX_GROUP_NAME: usize = 80;

/// A user account in this stack.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct User {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub role: String,
    /// Preferred display locale (BCP-47 tag, e.g. "de"); `None` =
    /// follow the browser/server default. Set on the settings page
    /// (i18n plan step 3); travels with the session response so every
    /// app's auth middleware can apply it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Preferred IANA time zone (e.g. "Europe/Berlin"); `None` =
    /// server default (`TINY_TZ`/`TINY_INVOICE_TZ`/UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
    /// The person's own meeting link (plan integrations.md), used while
    /// the `meeting_links` integration is on. Theirs alone: it is in the
    /// session answer, not in the user directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_url: Option<String>,
    pub created_at: String,
    /// The groups the user belongs to (ids). Filled in the session
    /// answer, so every app knows them without asking tiny-auth again.
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<i64>,
    /// Capabilities granted through the user's groups (keys such as
    /// `files.delete`). Admins have every capability without a grant.
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
}

/// An entry of the user directory (`GET /api/v1/users`): what other
/// apps need to name people and pick mailbox members — no role, no
/// sessions.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct UserSummary {
    pub id: i64,
    pub email: String,
    pub name: String,
    /// Guests can't open every app, tiny-mail for one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub guest: bool,
}

/// Most languages, longest subject and longest text of an [`AdminNotice`].
pub const MAX_NOTICE_LOCALES: usize = 10;
pub const MAX_NOTICE_SUBJECT: usize = 200;
pub const MAX_NOTICE_BODY: usize = 5000;

/// `POST /api/v1/admin-notice`: another app has something the admins
/// must hear of when they aren't looking (ADR 77). Plain text, by email,
/// each admin in their own language. Only for the stack's apps.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct AdminNotice {
    /// One per language; the first stands in for languages not in it.
    pub texts: Vec<NoticeText>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NoticeText {
    /// `en`, `de`.
    pub locale: String,
    pub subject: String,
    pub body: String,
}

/// `POST /api/v1/user-notice`: another app mails one person something that
/// is theirs (ADR 82), or that they asked for, such as a reminder
/// (ADR 90). tiny-auth looks up the address. Only for the stack's apps.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct UserNotice {
    pub user_id: i64,
    #[serde(flatten)]
    pub notice: AdminNotice,
    /// Refuse it for guests, who can't open every app.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub members_only: bool,
}

impl UserNotice {
    /// One text, for an app that knows the person's language.
    pub fn text(user_id: i64, locale: &str, subject: String, body: String) -> Self {
        let text = NoticeText { locale: locale.to_string(), subject, body };
        UserNotice { user_id, notice: AdminNotice { texts: vec![text] }, members_only: false }
    }
}

/// A subject of one line and a text, neither too long.
fn is_mailable(subject: &str, body: &str) -> bool {
    !subject.trim().is_empty()
        && subject.chars().count() <= MAX_NOTICE_SUBJECT
        && !subject.chars().any(char::is_control)
        && !body.trim().is_empty()
        && body.chars().count() <= MAX_NOTICE_BODY
}

/// How many people a notice went to.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NoticeSent {
    pub sent: usize,
}

impl AdminNotice {
    pub fn is_valid(&self) -> bool {
        (1..=MAX_NOTICE_LOCALES).contains(&self.texts.len()) && self.texts.iter().all(|t| is_mailable(&t.subject, &t.body))
    }

    /// The text for a reader's language.
    pub fn text_for(&self, locale: &str) -> Option<&NoticeText> {
        self.texts.iter().find(|t| t.locale == locale).or(self.texts.first())
    }
}

impl User {
    pub fn is_admin(&self) -> bool {
        self.role == ROLE_ADMIN
    }

    pub fn is_guest(&self) -> bool {
        self.role == ROLE_GUEST
    }

    /// Whether the user has a capability: admins have all of them,
    /// everyone else those granted to one of their groups.
    /// Guests hold no capabilities, whatever their groups are granted.
    pub fn can(&self, capability: &str) -> bool {
        if self.is_guest() {
            return false;
        }
        self.is_admin() || self.capabilities.iter().any(|c| c == capability)
    }
}

/// A group of users (plan permissions.md).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub created_at: String,
}

/// An entry of the group directory (`GET /api/v1/groups`), for pickers
/// in the apps.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema, PartialEq, Eq)]
pub struct GroupSummary {
    pub id: i64,
    pub name: String,
}

/// A group with its members and capabilities (admin API).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: Group,
    pub members: Vec<UserSummary>,
    pub capabilities: Vec<String>,
}

/// Create or rename a group.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GroupInput {
    pub name: String,
}

impl GroupInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ValidationError::new("group-name-required"));
        }
        if name.chars().count() > MAX_GROUP_NAME {
            return Err(ValidationError::new("group-name-too-long").arg("max", MAX_GROUP_NAME.to_string()));
        }
        Ok(())
    }
}

/// A capability the suite declares (`GET /api/v1/admin/capabilities`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct CapabilityInfo {
    pub key: String,
    pub app: String,
    pub description: String,
}

/// Replace a group's members.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GroupMembersInput {
    pub user_ids: Vec<i64>,
}

/// Replace a group's capabilities. Keys the suite doesn't declare are
/// refused (`capability-unknown`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GroupCapabilitiesInput {
    pub capabilities: Vec<String>,
}

/// A session as returned by the validate endpoint (no token material).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SessionInfo {
    pub user: User,
    pub expires_at: String,
}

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

/// Request a magic link + code for an email address.
///
/// The response is intentionally identical whether or not the email
/// belongs to a user (no account enumeration).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RequestLinkInput {
    pub email: String,
    /// Where to send the user after redeeming. Relative paths and the
    /// stack apps' public URLs are allowed; anything else is rejected.
    #[serde(default)]
    pub next: Option<String>,
}

impl RequestLinkInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let email = self.email.trim();
        if !is_plausible_email(email) {
            return Err(ValidationError::new("email-invalid").arg("value", email));
        }
        Ok(())
    }
}

/// Redeem a magic-link token or an email + 6-digit code pair.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RedeemInput {
    /// Magic-link token (from the emailed link).
    pub token: Option<String>,
    /// Email + code pair (from the emailed code).
    pub email: Option<String>,
    pub code: Option<String>,
}

impl RedeemInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match (&self.token, &self.email, &self.code) {
            (Some(t), _, _) if !t.trim().is_empty() => Ok(()),
            (None, Some(e), Some(c)) if !e.trim().is_empty() && !c.trim().is_empty() => Ok(()),
            _ => Err(ValidationError::new("redeem-input-required")),
        }
    }
}

/// Result of a successful redeem: the raw session token (set as a
/// cookie by the web flow, returned as JSON by the API flow).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RedeemResult {
    pub token: String,
    pub user: User,
    pub next: String,
}

/// Admin: invite an email address to create an account.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct InviteInput {
    pub email: String,
    #[serde(default)]
    pub name: String,
    /// Language for the invitation mail (BCP-47 tag, e.g. "de").
    /// `None` = the inviting admin's own preference, then the
    /// request/server default (i18n plan step 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// The role the account gets when the invitation is accepted:
    /// `admin`, `member` or `guest`. `None` = `member`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

impl InviteInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        let email = self.email.trim();
        if !is_plausible_email(email) {
            return Err(ValidationError::new("email-invalid").arg("value", email));
        }
        if let Some(role) = self.role.as_deref() {
            if !ROLES.contains(&role) {
                return Err(ValidationError::new("role-invalid").arg("allowed", ROLES.join(", ")));
            }
        }
        if let Some(tag) = self.locale.as_deref() {
            if !is_plausible_locale_tag(tag) {
                return Err(ValidationError::new("locale-invalid").arg("value", tag));
            }
        }
        Ok(())
    }
}

/// Admin: change a user's role (ADR 24).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateUserInput {
    /// `admin`, `member` or `guest`.
    pub role: String,
}

/// Format plausibility of a BCP-47 tag ("de", "en-US"). Which locales
/// are *supported* is suite configuration the contract must not depend
/// on (ADR 4); the app checks that and returns the same
/// `locale-invalid` code.
pub fn is_plausible_locale_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 35 && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Set the signed-in user's display language (`PUT /api/v1/me/locale`,
/// with the user's own session as bearer token). `None` clears it, so
/// the browser or server default applies again. Used by the suite's
/// language switch (ADR 30).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetLocaleInput {
    #[serde(default)]
    pub locale: Option<String>,
}

impl SetLocaleInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        match self.locale.as_deref() {
            Some(tag) if !is_plausible_locale_tag(tag) => Err(ValidationError::new("locale-invalid").arg("value", tag)),
            _ => Ok(()),
        }
    }
}

impl UpdateUserInput {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !ROLES.contains(&self.role.as_str()) {
            return Err(ValidationError::new("role-invalid").arg("allowed", ROLES.join(", ")));
        }
        Ok(())
    }
}

/// Generic ok response for endpoints that deliberately say nothing
/// about whether an email exists.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OkResponse {
    pub ok: bool,
}

impl OkResponse {
    pub fn ok() -> Self {
        Self { ok: true }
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
