//! API contract types for tiny-orders.
//!
//! Single source of truth for the shapes exchanged over tiny-orders'
//! REST API (and MCP tools), plus the *external orders API* contract
//! that the sync client consumes (ADR 13). The server (`tiny-orders`)
//! and every client (`tiny-orders-client`, other suite apps, mobile
//! apps) depend on these types, so the contract cannot drift.
//!
//! Input types carry a `validate()` method so all interfaces (REST API,
//! web forms, MCP tools) apply identical validation rules.

mod bank;
mod billing;
mod invoice;
mod party;
mod quote;
mod rates;
mod receipt_line;
mod recurring;
mod types;

pub use bank::*;
pub use billing::*;
pub use invoice::*;
pub use party::*;
pub use quote::*;
pub use rates::*;
pub use receipt_line::*;
pub use recurring::*;
pub use types::*;
