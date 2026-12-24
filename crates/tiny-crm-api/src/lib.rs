//! API contract types for tiny-crm.
//!
//! This crate is the single source of truth for the shapes exchanged over
//! tiny-crm's REST API (and MCP tools). The server (`tiny-crm`) and every
//! client (`tiny-crm-client`, future suite apps, mobile apps) depend on
//! these types, so the contract cannot drift between them.
//!
//! Derives included here:
//! - `Serialize`/`Deserialize` — JSON over the REST API
//! - `JsonSchema` — MCP tool argument/result schemas
//! - `FromRow` — direct sqlx mapping on the server side

mod billing;
mod consent;
mod types;

pub use billing::*;
pub use consent::*;
pub use types::*;
