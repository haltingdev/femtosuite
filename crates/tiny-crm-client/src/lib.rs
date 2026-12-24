//! Typed HTTP client for tiny-crm's REST API.
//!
//! This crate is how other Tiny suite apps — and a future smartphone
//! app — interop with tiny-crm. It speaks JSON over HTTP to the same
//! `/api/v1` endpoints the web UI uses, with request/response types
//! shared from [`tiny_crm_api`], so the contract can't drift.
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_crm_client::TinyCrmClient;
//! use tiny_crm_client::api::CreateContact;
//!
//! // Reads TINY_CRM_URL (default: http://127.0.0.1:3000)
//! let crm = TinyCrmClient::from_env();
//! let contact = crm
//!     .create_contact(&CreateContact {
//!         name: "Jane Doe".into(),
//!         company_id: None,
//!         email: "jane@acme.example".into(),
//!         phone: String::new(),
//!         notes: String::new(),
//!     })
//!     .await?;
//! # Ok(())
//! # }
//! ```

mod client;

pub use client::TinyCrmClient;

/// The API contract types, re-exported for convenience so callers only
/// need this one crate.
pub use tiny_crm_api as api;
