//! Interop with tiny-crm.
//!
//! Orders carry a loose reference to a tiny-crm contact
//! (`crm_contact_id`), matched by email at sync time and resolved to
//! display names at read time through tiny-crm's REST API (via the
//! `tiny-crm-client` crate) — the suite's interop pattern (ADR 5).
//!
//! Everything degrades gracefully: when tiny-crm is unreachable,
//! syncing still works (orders stay unlinked) and name resolution
//! yields `None` ( ADR 6). Availability is cached (ADR 6/11).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tiny_core::http::ApiError;
use tiny_crm_client::api::ContactWithCompany;
use tiny_crm_client::TinyCrmClient;
use tiny_orders_api::{Invoice, InvoiceWithOrder, Order, OrderWithCustomer, Party, Seller, Totals};

use crate::db;

/// How long an availability result is cached before re-checking.
const AVAILABILITY_TTL: Duration = Duration::from_secs(5);

/// Link to a tiny-crm server.
#[derive(Clone)]
pub struct CrmLink {
    client: TinyCrmClient,
    /// For sending mail (ADR 43): SMTP may take its time, far more than
    /// the 2 s that reads get.
    mail_client: TinyCrmClient,
    available: Arc<Mutex<Option<(Instant, bool)>>>,
}

impl CrmLink {
    /// Create a link to the tiny-crm server at `base_url`.
    ///
    /// Uses a short timeout: a hung CRM must degrade, not stall
    /// tiny-orders requests.
    pub fn new(base_url: impl Into<String>) -> Self {
        let base_url = base_url.into();
        Self {
            mail_client: TinyCrmClient::with_timeout(base_url.clone(), Duration::from_secs(90)),
            client: TinyCrmClient::with_timeout(base_url, Duration::from_secs(2)),
            available: Arc::new(Mutex::new(None)),
        }
    }

    /// Create a link configured from `TINY_CRM_URL`
    /// (default `http://127.0.0.1:3000`).
    pub fn from_env() -> Self {
        let mut link = Self::new(tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"));
        // Machine-to-machine inter-app calls authenticate with the
        // stack secret when auth is enabled (ADR 17).
        if let Some(secret) = tiny_core::config::stack_secret_from_env() {
            link.client = link.client.with_stack_secret(secret.clone());
            link.mail_client = link.mail_client.with_stack_secret(secret);
        }
        link
    }

    /// Whether tiny-crm is reachable right now (cached for a few
    /// seconds).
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

    /// This link acting as the signed-in user whose session token this
    /// is, so their rights in tiny-crm apply (ADR 37). Without a token
    /// it stays as it is.
    pub fn as_user(&self, token: Option<String>) -> Self {
        let mut link = self.clone();
        if let Some(t) = token {
            link.client = link.client.with_user_token(t);
        }
        link
    }

    pub async fn set_deal_stage(
        &self,
        id: i64,
        input: &tiny_crm_client::api::SetDealStage,
    ) -> Result<tiny_crm_client::api::Deal, ApiError> {
        self.client.set_deal_stage(id, input).await
    }

    /// One deal; `None` when it is gone, the CRM is down or the org
    /// doesn't use deals (ADR 97).
    pub async fn deal(&self, id: i64) -> Option<tiny_crm_client::api::Deal> {
        if !tiny_core::features::on("crm.deals") {
            return None;
        }
        match self.client.list_deals_by_ids(&[id]).await {
            Ok(deals) => deals.into_iter().find(|d| d.id == id),
            Err(e) => {
                tracing::warn!("tiny-crm unreachable, deal {id} unresolved: {e}");
                None
            }
        }
    }

    /// All CRM contacts. Errors are returned so callers can
    /// distinguish "CRM down" from "no contacts".
    pub async fn contacts(&self) -> Result<Vec<ContactWithCompany>, ApiError> {
        self.client.list_contacts().await
    }

    /// Targeted lookup: the CRM contact with the given email
    /// (case-insensitive), if any (ADR 16).
    pub async fn find_contact_by_email(&self, email: &str) -> Result<Option<ContactWithCompany>, ApiError> {
        self.client.find_contact_by_email(email).await
    }

    /// Targeted batch lookup: contacts having any of the given emails
    /// (one `?emails=` call per 100, ADR 25).
    pub async fn find_contacts_by_emails(&self, emails: &[String]) -> Result<Vec<ContactWithCompany>, ApiError> {
        self.client.find_contacts_by_emails(emails).await
    }

    /// All CRM companies (for the recipient pickers).
    pub async fn companies(&self) -> Result<Vec<tiny_crm_client::api::Company>, ApiError> {
        self.client.list_companies().await
    }

    /// Map of company id → name for the given ids; empty when the CRM
    /// is down (ADR 5).
    pub async fn company_names(&self, ids: &[i64]) -> HashMap<i64, String> {
        if ids.is_empty() {
            return HashMap::new();
        }
        match self.client.list_companies().await {
            Ok(all) => all.into_iter().filter(|c| ids.contains(&c.id)).map(|c| (c.id, c.name)).collect(),
            Err(e) => {
                tracing::warn!("tiny-crm unreachable, company names unresolved: {e}");
                HashMap::new()
            }
        }
    }

    /// The contacts with these ids, or an error when the CRM is down.
    pub async fn contacts_by_ids(&self, ids: &[i64]) -> Result<Vec<ContactWithCompany>, ApiError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.client.list_contacts_by_ids(ids).await
    }

    /// The recipient as it is now, for the snapshot written on issue
    /// (ADR 39, 40): names, and the buyer's billing details. A company's
    /// details win; its contact is then the person addressed. `None`
    /// when a referenced company or contact can't be resolved (CRM
    /// down, or deleted): an invoice isn't issued to an unknown
    /// recipient.
    pub async fn snapshot(&self, company_id: Option<i64>, contact_id: Option<i64>, totals: Totals, seller: Seller) -> Option<Snapshot> {
        let mut snap = Snapshot { totals, seller: Some(seller), ..Default::default() };
        let mut buyer = Party::default();
        let mut billing = None;
        if let Some(id) = company_id {
            let companies = self.client.list_companies().await.ok()?;
            let name = companies.into_iter().find(|c| c.id == id)?.name;
            billing = Some(self.client.company_billing(id).await.ok()?);
            buyer.name = name.clone();
            snap.company_name = Some(name);
        }
        if let Some(id) = contact_id {
            let contact = self.contacts_by_ids(&[id]).await.ok()?.into_iter().find(|c| c.id == id)?;
            if billing.is_none() {
                billing = Some(self.client.contact_billing(id).await.ok()?);
                buyer.name = contact.name.clone();
            } else {
                buyer.attention = contact.name.clone();
            }
            buyer.email = contact.email.clone();
            snap.contact_name = Some(contact.name);
            snap.contact_email = Some(contact.email);
        }
        if let Some(b) = billing {
            apply_billing(&mut buyer, b);
        }
        snap.buyer = Some(buyer);
        Some(snap)
    }

    /// The tiny-crm mailboxes invoices may be sent from (ADR 43);
    /// `None` when the CRM can't be asked.
    pub async fn mail_senders(&self) -> Option<Vec<tiny_crm_client::api::MailSender>> {
        match self.client.mail_senders().await {
            Ok(s) => Some(s),
            Err(e) => {
                tracing::warn!(error = %e, "tiny-crm mail senders unavailable");
                None
            }
        }
    }

    /// Send one mail through a tiny-crm mailbox; the message id, or why
    /// it didn't go out.
    pub async fn send_mail(
        &self,
        mailbox_id: i64,
        to: &str,
        subject: &str,
        body: &str,
        attachments: &[(String, String, Vec<u8>)],
    ) -> Result<String, String> {
        match self.mail_client.send_mail(mailbox_id, vec![to.to_string()], subject, body, attachments).await {
            Ok(sent) => Ok(sent.message_id),
            Err(tiny_core::http::ApiError::Status { body, .. }) => Err(serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or(body)),
            Err(e) => Err(format!("tiny-crm not reachable: {e}")),
        }
    }

    /// The buyer's payment terms in days, if their billing details have
    /// any (new drafts, ADR 40). CRM failures count as none.
    pub async fn payment_terms(&self, company_id: Option<i64>, contact_id: Option<i64>) -> Option<i64> {
        let billing = match (company_id, contact_id) {
            (Some(id), _) => self.client.company_billing(id).await.ok()?,
            (None, Some(id)) => self.client.contact_billing(id).await.ok()?,
            _ => return None,
        };
        billing.payment_terms_days
    }

    /// Map of contact id → display name for the given ids. Targeted
    /// fetch (ADR 16): one batched `?ids=` call for exactly the
    /// referenced contacts, never the full collection. CRM failures
    /// degrade to an empty map with a logged warning (ADR 5).
    pub async fn contact_names(&self, ids: &[i64]) -> HashMap<i64, String> {
        if ids.is_empty() {
            return HashMap::new();
        }
        match self.client.list_contacts_by_ids(ids).await {
            Ok(contacts) => contacts.into_iter().map(|c| (c.id, c.name)).collect(),
            Err(e) => {
                tracing::warn!("tiny-crm unreachable, customer names unresolved: {e}");
                HashMap::new()
            }
        }
    }
}

/// Assemble display-ready orders: local invoice summary + CRM customer
/// names resolved at read time (ADR 5).
pub async fn enrich_orders(pool: &SqlitePool, crm: &CrmLink, orders: Vec<Order>) -> Vec<OrderWithCustomer> {
    let ids: Vec<i64> = orders.iter().filter_map(|o| o.crm_contact_id).collect();
    let names = crm.contact_names(&ids).await;
    let order_ids: Vec<i64> = orders.iter().map(|o| o.id).collect();
    let invoices = db::invoices_for_orders(pool, &order_ids).await.unwrap_or_default();

    orders
        .into_iter()
        .map(|o| {
            let invoice = invoices.iter().find(|i| i.order_id == Some(o.id));
            OrderWithCustomer {
                id: o.id,
                external_id: o.external_id,
                customer_email: o.customer_email.clone(),
                customer_name: o.crm_contact_id.and_then(|id| names.get(&id).cloned()),
                crm_contact_id: o.crm_contact_id,
                status: o.status,
                total_cents: o.total_cents,
                currency: o.currency,
                ordered_at: o.ordered_at,
                invoice_number: invoice.map(|i| i.display_number()),
                invoice_status: invoice.map(|i| i.status.clone()),
            }
        })
        .collect()
}

/// Billing details from tiny-crm onto the buyer: set fields win over
/// the names and email the buyer already has.
fn apply_billing(buyer: &mut Party, b: tiny_crm_client::api::BillingDetails) {
    if !b.name.trim().is_empty() {
        buyer.name = b.name;
    }
    if !b.invoice_email.trim().is_empty() {
        buyer.email = b.invoice_email;
    }
    buyer.street = b.street;
    buyer.postcode = b.postcode;
    buyer.city = b.city;
    buyer.country = b.country;
    buyer.vat_id = b.vat_id;
    buyer.buyer_reference = b.buyer_reference;
    buyer.payment_terms_days = b.payment_terms_days;
}

/// What an issued invoice keeps of its parties and totals (ADR 39, 40).
/// Invoices issued before ADR 40 have no `seller` and `buyer`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub company_name: Option<String>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub totals: Totals,
    #[serde(default)]
    pub seller: Option<Seller>,
    #[serde(default)]
    pub buyer: Option<Party>,
    /// The org logo at issue time, by its version in `invoice_logos`
    /// (plan settings.md, step 6); `None` without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// A credit note's invoice, as it was at issue (plan B18).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrects: Option<crate::einvoice::Corrected>,
}

impl Snapshot {
    pub fn of(invoice: &Invoice) -> Option<Snapshot> {
        invoice.snapshot.as_deref().and_then(|s| serde_json::from_str(s).ok())
    }
}

/// The totals an issued document shows. A credit note's tax depends on
/// the credit notes before it (ADR 69), so its own are kept in its
/// snapshot; an invoice's follow from its lines.
pub fn issued_totals(invoice: &Invoice, lines: &[tiny_orders_api::InvoiceLine]) -> Totals {
    Snapshot::of(invoice)
        .map(|s| s.totals)
        .filter(|t| invoice.is_credit_note() && t.gross_cents == invoice.amount_cents && !t.groups.is_empty())
        .unwrap_or_else(|| tiny_orders_api::invoice_totals(lines))
}

/// Assemble display-ready invoices: order context and recipient names,
/// live for drafts, from the snapshot for issued invoices.
pub async fn enrich_invoices(pool: &SqlitePool, crm: &CrmLink, invoices: Vec<Invoice>) -> Vec<InvoiceWithOrder> {
    let order_ids: Vec<i64> = invoices.iter().filter_map(|i| i.order_id).collect();
    let orders = db::orders_by_ids(pool, &order_ids).await.unwrap_or_default();
    let live: Vec<&Invoice> = invoices.iter().filter(|i| Snapshot::of(i).is_none()).collect();
    let contact_ids: Vec<i64> = live.iter().filter_map(|i| i.crm_contact_id).collect();
    let company_ids: Vec<i64> = live.iter().filter_map(|i| i.crm_company_id).collect();
    let names = crm.contact_names(&contact_ids).await;
    let companies = crm.company_names(&company_ids).await;
    let ids: Vec<i64> = invoices.iter().map(|i| i.id).collect();
    let open = db::open_amounts(pool, &ids).await.unwrap_or_default();
    let corrected: Vec<i64> = invoices.iter().filter_map(|i| i.corrects_id).collect();
    let corrected_numbers = db::invoice_numbers(pool, &corrected).await.unwrap_or_default();

    invoices
        .into_iter()
        .map(|inv| {
            let order = inv.order_id.and_then(|id| orders.iter().find(|o| o.id == id));
            let snap = Snapshot::of(&inv);
            let (company_name, customer_name) = match &snap {
                Some(s) => (s.company_name.clone(), s.contact_name.clone()),
                None => (
                    inv.crm_company_id.and_then(|id| companies.get(&id).cloned()),
                    inv.crm_contact_id.and_then(|id| names.get(&id).cloned()),
                ),
            };
            InvoiceWithOrder {
                id: inv.id,
                order_id: inv.order_id,
                order_external_id: order.map(|o| o.external_id.clone()).unwrap_or_default(),
                number: inv.number,
                status: inv.status,
                net_cents: inv.net_cents,
                tax_cents: inv.tax_cents,
                amount_cents: inv.amount_cents,
                currency: inv.currency,
                tax_case: inv.tax_case,
                service_from: inv.service_from,
                service_to: inv.service_to,
                issued_at: inv.issued_at,
                due_date: inv.due_date,
                crm_company_id: inv.crm_company_id,
                company_name,
                crm_contact_id: inv.crm_contact_id,
                customer_name,
                customer_email: snap.and_then(|s| s.contact_email).or_else(|| order.map(|o| o.customer_email.clone())).unwrap_or_default(),
                open_cents: open.get(&inv.id).copied(),
                corrects_number: inv.corrects_id.and_then(|id| corrected_numbers.get(&id).cloned().flatten()),
                corrects_id: inv.corrects_id,
                quote_id: inv.quote_id,
                kind: inv.kind,
            }
        })
        .collect()
}
