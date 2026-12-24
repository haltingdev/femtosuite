//! Who is making a request (ADR 24): the middleware resolves it once
//! and stores it in the request extensions, so handlers can enforce
//! roles and the audit log can name the actor.

use axum::http::request::Parts;
use tiny_auth_api::User;
use tiny_core::error::AppError;

/// The authenticated caller of a request.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant, reason = "one per request, moved a few times: boxing the user buys nothing")]
pub enum Caller {
    /// A signed-in user (session cookie or bearer token).
    User(User),
    /// Another app in the stack, authenticated by the stack secret.
    /// Trusted for data access, but not an admin.
    Stack,
    /// Auth is disabled for this process (explicit dev mode, ADR 21):
    /// everyone is treated as an admin.
    AuthDisabled,
    /// Nobody: a request to a path the app serves publicly
    /// (`AuthClient::with_open_prefix`). No data access beyond what
    /// that page shows, never an admin.
    Public,
}

impl Caller {
    /// Whether the caller may perform admin-only actions.
    pub fn is_admin(&self) -> bool {
        match self {
            Caller::User(u) => u.is_admin(),
            Caller::AuthDisabled => true,
            Caller::Stack | Caller::Public => false,
        }
    }

    /// Whether the caller has a capability (plan permissions.md):
    /// admins and dev mode have all, users those of their groups, the
    /// stack secret and public pages none.
    pub fn can(&self, capability: &str) -> bool {
        debug_assert!(tiny_core::access::is_capability(capability), "undeclared capability {capability}");
        match self {
            Caller::User(u) => u.can(capability),
            Caller::AuthDisabled => true,
            Caller::Stack | Caller::Public => false,
        }
    }

    /// Whether the caller is a guest (sees only what is shared with
    /// their groups).
    pub fn is_guest(&self) -> bool {
        matches!(self, Caller::User(u) if u.is_guest())
    }

    /// The caller's groups (ids); empty for everyone but users.
    pub fn groups(&self) -> &[i64] {
        match self {
            Caller::User(u) => &u.groups,
            _ => &[],
        }
    }

    /// Who is reading, for restricted records. A public page sees only
    /// what it renders itself, so it is treated as a guest without
    /// groups: no restricted and no open records through this rule.
    pub fn viewer(&self) -> tiny_core::access::Viewer {
        use tiny_core::access::Viewer;
        match self {
            Caller::User(u) if u.is_admin() => Viewer::All,
            Caller::User(u) if u.is_guest() => Viewer::Guest { groups: u.groups.clone() },
            Caller::User(u) => Viewer::Member { groups: u.groups.clone() },
            Caller::Stack | Caller::AuthDisabled => Viewer::All,
            Caller::Public => Viewer::Guest { groups: Vec::new() },
        }
    }

    /// A short label for logs (`email`, `stack`, `dev`).
    pub fn label(&self) -> String {
        match self {
            Caller::User(u) => u.email.clone(),
            Caller::Stack => "stack".to_string(),
            Caller::AuthDisabled => "dev".to_string(),
            Caller::Public => "public".to_string(),
        }
    }

    /// The caller of a request, as stored by [`crate::auth_mw`].
    pub fn from_parts(parts: &Parts) -> Option<&Caller> {
        parts.extensions.get::<Caller>()
    }
}

/// Require an admin caller. A request without a resolved caller (the
/// middleware isn't mounted on this route) is refused — fail closed.
pub fn require_admin(caller: Option<&Caller>) -> Result<(), AppError> {
    match caller {
        Some(c) if c.is_admin() => Ok(()),
        Some(Caller::User(_)) | Some(Caller::Stack) => Err(AppError::Forbidden("admin role required".to_string())),
        _ => Err(AppError::Unauthorized("authentication required".to_string())),
    }
}

/// Require a capability (plan permissions.md). Like [`require_admin`]:
/// 403 for a signed-in caller without it, 401 without a caller.
pub fn require_capability(caller: Option<&Caller>, capability: &str) -> Result<(), AppError> {
    match caller {
        Some(c) if c.can(capability) => Ok(()),
        Some(Caller::User(_)) | Some(Caller::Stack) | Some(Caller::Public) => {
            Err(AppError::Forbidden(format!("capability {capability} required")))
        }
        _ => Err(AppError::Unauthorized("authentication required".to_string())),
    }
}
