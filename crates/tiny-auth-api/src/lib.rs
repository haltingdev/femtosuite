//! API contract types for tiny-auth.
//!
//! Single source of truth for the shapes exchanged over tiny-auth's
//! REST API: the auth server (`tiny-auth`) and every app in the stack
//! (`tiny-auth-client` embedded in tiny-crm / tiny-projects /
//! tiny-orders) depend on these types. Input types carry `validate()`
//! so all interfaces apply identical rules (ADR 4).

mod app_passwords;
mod org;
mod types;

pub use app_passwords::*;
pub use org::*;
pub use types::*;
