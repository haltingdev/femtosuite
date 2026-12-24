//! Typed HTTP client for tiny-orders' REST API.
//!
//! Other suite apps (tiny-crm's buying history) and future mobile
//! clients depend on this crate instead of hand-rolling JSON — the
//! contract types come from `tiny-orders-api`, so the two cannot drift.
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! let client = tiny_orders_client::TinyOrdersClient::from_env();
//! let orders = client.list_orders(&Default::default()).await?;
//! # Ok(()) }
//! ```

mod client;

pub use client::TinyOrdersClient;
pub use tiny_orders_api as api;
