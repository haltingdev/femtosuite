//! Shared infrastructure for Tiny suite apps.
//!
//! Every app in the suite builds on this crate so that cross-cutting
//! concerns (errors, configuration, database setup, logging, API client
//! errors) stay consistent across the suite.

pub mod access;
pub mod availability;
pub mod bank;
pub mod client_addr;
pub mod commands;
pub mod config;
pub mod csv;
pub mod dates;
pub mod db;
pub mod error;
pub mod features;
pub mod fmt;
pub mod headers;
pub mod health;
pub mod http;
pub mod i18n;
pub mod integrations;
pub mod lease;
pub mod mcp;
pub mod money;
pub mod net;
pub mod org;
pub mod seal;
pub mod search;
pub mod security;
pub mod serve;
pub mod settings;
pub mod telemetry;
pub mod web;
