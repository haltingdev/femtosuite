//! API contract types for tiny-projects.
//!
//! Single source of truth for the shapes exchanged over tiny-projects'
//! REST API (and MCP tools). The server (`tiny-projects`) and every client
//! (`tiny-projects-client`, other suite apps, mobile apps) depend on these
//! types, so the contract cannot drift between them.
//!
//! Input types carry a `validate()` method so all interfaces (REST API,
//! web forms, MCP tools) apply identical validation rules.

mod types;

pub use types::*;
