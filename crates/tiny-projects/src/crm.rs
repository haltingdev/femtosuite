//! Interop with tiny-crm.
//!
//! Tasks can carry loose references to tiny-crm contacts and deals
//! (`crm_contact_id` / `crm_deal_id`). This module resolves their display
//! names at read time by calling tiny-crm's REST API through the
//! `tiny-crm-client` crate — the suite's interop pattern.
//!
//! Everything degrades gracefully: when tiny-crm is unreachable, callers
//! get empty/None values (and a logged warning) instead of failed
//! requests. The link ids are always preserved.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tiny_core::http::ApiError;
use tiny_crm_client::api::{Company, ContactWithCompany, Deal};
use tiny_crm_client::TinyCrmClient;
use tiny_projects_api::{Task, TaskWithCrm};

use crate::access::Reader;

/// How long an availability result is cached before re-checking, so a
/// down CRM never stalls page renders on repeated timeouts.
const AVAILABILITY_TTL: Duration = Duration::from_secs(5);

/// Link to a tiny-crm server.
#[derive(Clone)]
pub struct CrmLink {
    client: TinyCrmClient,
    available: Arc<Mutex<Option<(Instant, bool)>>>,
}

impl CrmLink {
    /// Create a link to the tiny-crm server at `base_url`.
    ///
    /// Uses a short timeout: a hung CRM must degrade, not stall
    /// tiny-projects requests.
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { client: TinyCrmClient::with_timeout(base_url, std::time::Duration::from_secs(2)), available: Arc::new(Mutex::new(None)) }
    }

    /// Whether tiny-crm is reachable right now (cached for a few
    /// seconds). Used by the web UI to hide CRM-dependent fields when
    /// the CRM is down, instead of rendering empty pickers/columns.
    pub async fn is_available(&self) -> bool {
        if !tiny_core::features::on("crm") {
            return false;
        }
        if let Some((at, up)) = *self.available.lock().unwrap() {
            if at.elapsed() < AVAILABILITY_TTL {
                return up;
            }
        }
        let up = self.client.health().await.is_ok();
        *self.available.lock().unwrap() = Some((Instant::now(), up));
        up
    }

    /// Create a link configured from `TINY_CRM_URL`
    /// (default `http://127.0.0.1:3000`).
    pub fn from_env() -> Self {
        let mut link = Self::new(tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"));
        // Machine-to-machine inter-app calls authenticate with the
        // stack secret when auth is enabled (ADR 17).
        if let Some(secret) = tiny_core::config::stack_secret_from_env() {
            link.client = link.client.with_stack_secret(secret);
        }
        link
    }

    /// All CRM contacts (for form pickers). Errors are returned so
    /// callers can distinguish "CRM down" from "no contacts".
    pub async fn contacts(&self) -> Result<Vec<ContactWithCompany>, ApiError> {
        self.client.list_contacts().await
    }

    /// All CRM companies (the project's customer picker and name).
    pub async fn companies(&self) -> Result<Vec<Company>, ApiError> {
        self.client.list_companies().await
    }

    /// All CRM deals (for form pickers); none while the org doesn't use
    /// deals (ADR 97).
    pub async fn deals(&self) -> Result<Vec<Deal>, ApiError> {
        if !tiny_core::features::on("crm.deals") {
            return Ok(Vec::new());
        }
        self.client.list_deals().await
    }

    /// Targeted lookup: only the contacts with the given ids (ADR 16).
    pub async fn contacts_by_ids(&self, ids: &[i64]) -> Result<Vec<ContactWithCompany>, ApiError> {
        self.client.list_contacts_by_ids(ids).await
    }

    /// Targeted lookup: only the deals with the given ids (ADR 16).
    pub async fn deals_by_ids(&self, ids: &[i64]) -> Result<Vec<Deal>, ApiError> {
        if !tiny_core::features::on("crm.deals") {
            return Ok(Vec::new());
        }
        self.client.list_deals_by_ids(ids).await
    }

    /// Enrich tasks with CRM display names.
    ///
    /// Targeted fetches (ADR 16): only the contacts/deals actually
    /// referenced by the tasks are requested — one batched call per
    /// entity type with `?ids=`, never the full collections. CRM
    /// failures degrade to `None` names with a logged warning.
    ///
    /// The lookups use the stack secret, which reads all CRM data, so
    /// the reader decides: the CRM is closed to guests (ADR 37) and a
    /// guest gets the tasks without names.
    pub async fn enrich(&self, r: &Reader, tasks: Vec<Task>) -> Vec<TaskWithCrm> {
        let mut out: Vec<TaskWithCrm> = tasks.into_iter().map(TaskWithCrm::from).collect();
        if r.is_guest() {
            return out;
        }

        let mut contact_ids: Vec<i64> = out.iter().filter_map(|t| t.crm_contact_id).collect();
        contact_ids.sort_unstable();
        contact_ids.dedup();
        let mut deal_ids: Vec<i64> = out.iter().filter_map(|t| t.crm_deal_id).collect();
        deal_ids.sort_unstable();
        deal_ids.dedup();

        let contacts = if contact_ids.is_empty() {
            Vec::new()
        } else {
            self.contacts_by_ids(&contact_ids)
                .await
                .inspect_err(|e| tracing::warn!("tiny-crm unreachable, contact names unresolved: {e}"))
                .unwrap_or_default()
        };
        let deals = if deal_ids.is_empty() {
            Vec::new()
        } else {
            self.deals_by_ids(&deal_ids)
                .await
                .inspect_err(|e| tracing::warn!("tiny-crm unreachable, deal titles unresolved: {e}"))
                .unwrap_or_default()
        };

        for t in &mut out {
            if let Some(id) = t.crm_contact_id {
                t.crm_contact_name = contacts.iter().find(|c| c.id == id).map(|c| c.name.clone());
            }
            if let Some(id) = t.crm_deal_id {
                t.crm_deal_title = deals.iter().find(|d| d.id == id).map(|d| d.title.clone());
            }
        }
        out
    }
}
