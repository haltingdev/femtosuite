//! Typed HTTP client for tiny-projects' REST API.
//!
//! This crate is how other Tiny suite apps — and a future smartphone
//! app — interop with tiny-projects. Request/response types are shared
//! from [`tiny_projects_api`], so the contract can't drift.
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_projects_client::TinyProjectsClient;
//! use tiny_projects_client::api::CreateTask;
//!
//! // Reads TINY_PROJECTS_URL (default: http://127.0.0.1:3001)
//! let projects = TinyProjectsClient::from_env();
//! let task = projects
//!     .create_task(&CreateTask {
//!         title: "Design mockups".into(),
//!         project_id: None,
//!         status: "todo".into(),
//!         priority: "normal".into(),
//!         due_date: None,
//!         notes: String::new(),
//!         crm_contact_id: None,
//!         crm_deal_id: None,
//!     })
//!     .await?;
//! # Ok(())
//! # }
//! ```

mod client;

pub use client::TinyProjectsClient;

/// The API contract types, re-exported for convenience so callers only
/// need this one crate.
pub use tiny_projects_api as api;
