//! The typed client itself.

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_crm_api::*;

/// HTTP client for a tiny-crm server.
///
/// Cheap to clone; shares one connection pool.
#[derive(Clone)]
pub struct TinyCrmClient {
    http: HttpClient,
    base_url: String,
    stack_secret: Option<String>,
}

impl TinyCrmClient {
    /// Create a client for the tiny-crm server at `base_url`
    /// (e.g. `http://127.0.0.1:3000`).
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), stack_secret: None }
    }

    /// Create a client with a request timeout. Useful when calling another
    /// suite app whose failure must not block the caller (e.g. enriching
    /// data): a hung or slow server then degrades instead of stalling.
    pub fn with_timeout(base_url: impl Into<String>, timeout: std::time::Duration) -> Self {
        Self {
            http: HttpClient::builder().timeout(timeout).build().expect("build reqwest client"),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            stack_secret: None,
        }
    }

    /// Create a client configured from the environment:
    /// `TINY_CRM_URL` (default `http://127.0.0.1:3000`).
    ///
    /// This is the suite-wide service discovery convention: every app
    /// exposes a `TINY_<APP>_URL` variable pointing at its REST API.
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_CRM_URL", "http://127.0.0.1:3000"))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    /// Require the stack secret on all requests (machine-to-machine
    /// inter-app calls within the stack, ADR 17). Applied by the app
    /// wrappers' `from_env` when `TINY_STACK_SECRET` is set.
    pub fn with_stack_secret(mut self, secret: impl Into<String>) -> Self {
        self.stack_secret = Some(secret.into());
        self
    }

    /// Call as a signed-in user (their session token), so their rights
    /// in tiny-crm apply (ADR 37). Replaces the stack secret on this
    /// client.
    pub fn with_user_token(mut self, token: impl Into<String>) -> Self {
        self.stack_secret = Some(token.into());
        self
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.stack_secret {
            Some(secret) => req.bearer_auth(secret),
            None => req,
        }
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        resp.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// For endpoints returning 204 No Content (deletes).
    async fn send_unit(&self, req: RequestBuilder) -> Result<(), ApiError> {
        let req = self.auth(req);
        let resp = req.send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(())
    }

    // ---- Meta ----

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    pub async fn stats(&self) -> Result<Stats, ApiError> {
        self.send(self.http.get(self.url("/api/v1/stats"))).await
    }

    // ---- Companies ----

    pub async fn list_companies(&self) -> Result<Vec<Company>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/companies"))).await
    }

    pub async fn create_company(&self, input: &CreateCompany) -> Result<Company, ApiError> {
        self.send(self.http.post(self.url("/api/v1/companies")).json(input)).await
    }

    // ---- Contacts ----

    pub async fn list_contacts(&self) -> Result<Vec<ContactWithCompany>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/contacts"))).await
    }

    /// Targeted lookup: only the contacts with the given ids (ADR 16).
    pub async fn list_contacts_by_ids(&self, ids: &[i64]) -> Result<Vec<ContactWithCompany>, ApiError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        self.send(self.http.get(self.url("/api/v1/contacts")).query(&[("ids", ids)])).await
    }

    /// Targeted lookup: the first contact with the given email
    /// (case-insensitive), or `None` when there is no match (ADR 16).
    pub async fn find_contact_by_email(&self, email: &str) -> Result<Option<ContactWithCompany>, ApiError> {
        let contacts: Vec<ContactWithCompany> = self.send(self.http.get(self.url("/api/v1/contacts")).query(&[("email", email)])).await?;
        Ok(contacts.into_iter().next())
    }

    /// Targeted lookup: contacts having any of the given emails
    /// (case-insensitive), batched in chunks of
    /// [`api::MAX_EMAILS_PER_LOOKUP`] — one call per chunk.
    pub async fn find_contacts_by_emails(&self, emails: &[String]) -> Result<Vec<ContactWithCompany>, ApiError> {
        let mut out = Vec::new();
        for chunk in emails.chunks(crate::api::MAX_EMAILS_PER_LOOKUP) {
            let joined = chunk.join(",");
            let mut found: Vec<ContactWithCompany> =
                self.send(self.http.get(self.url("/api/v1/contacts")).query(&[("emails", joined)])).await?;
            out.append(&mut found);
        }
        Ok(out)
    }

    pub async fn get_contact(&self, id: i64) -> Result<ContactWithCompany, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{id}")))).await
    }

    /// Marketing consent changes of a contact, newest first.
    pub async fn list_consent_events(&self, contact_id: i64) -> Result<Vec<ConsentEvent>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{contact_id}/consent")))).await
    }

    /// Record a marketing consent change (for everyone with the
    /// contact's address).
    pub async fn set_consent(&self, contact_id: i64, input: &SetConsent) -> Result<ContactWithCompany, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/contacts/{contact_id}/consent"))).json(input)).await
    }

    /// Reverse link: tasks from tiny-projects linked to this contact.
    pub async fn list_contact_tasks(&self, contact_id: i64) -> Result<Vec<LinkedTask>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{contact_id}/tasks")))).await
    }

    /// Reverse link: tasks from tiny-projects linked to this deal.
    pub async fn list_deal_tasks(&self, deal_id: i64) -> Result<Vec<LinkedTask>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/deals/{deal_id}/tasks")))).await
    }

    pub async fn create_contact(&self, input: &CreateContact) -> Result<Contact, ApiError> {
        self.send(self.http.post(self.url("/api/v1/contacts")).json(input)).await
    }

    // ---- Deals ----

    pub async fn list_deals(&self) -> Result<Vec<Deal>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/deals"))).await
    }

    /// Targeted lookup: only the deals with the given ids (ADR 16).
    pub async fn list_deals_by_ids(&self, ids: &[i64]) -> Result<Vec<Deal>, ApiError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids = ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",");
        self.send(self.http.get(self.url("/api/v1/deals")).query(&[("ids", ids)])).await
    }

    pub async fn create_deal(&self, input: &CreateDeal) -> Result<Deal, ApiError> {
        self.send(self.http.post(self.url("/api/v1/deals")).json(input)).await
    }

    // ---- Tickets ----

    /// List tickets, optionally filtered by status ("open", "pending", "closed").
    pub async fn list_tickets(&self, status: Option<&str>) -> Result<Vec<TicketWithContact>, ApiError> {
        let req = self.http.get(self.url("/api/v1/tickets"));
        let req = match status {
            Some(s) => req.query(&[("status", s)]),
            None => req,
        };
        self.send(req).await
    }

    pub async fn get_ticket(&self, id: i64) -> Result<TicketWithContact, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/tickets/{id}")))).await
    }

    pub async fn create_ticket(&self, input: &CreateTicket) -> Result<Ticket, ApiError> {
        self.send(self.http.post(self.url("/api/v1/tickets")).json(input)).await
    }

    pub async fn set_ticket_status(&self, id: i64, status: &str) -> Result<TicketWithContact, ApiError> {
        self.send(
            self.http.post(self.url(&format!("/api/v1/tickets/{id}/status"))).json(&UpdateTicketStatus { status: status.to_string() }),
        )
        .await
    }

    // ---- Messages ----

    pub async fn list_messages(&self, ticket_id: i64) -> Result<Vec<Message>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/tickets/{ticket_id}/messages")))).await
    }

    /// Add a message to a ticket thread. `direction` is "inbound" (customer
    /// wrote in) or "outbound" (our reply).
    pub async fn add_message(&self, ticket_id: i64, direction: &str, body: &str) -> Result<Message, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/tickets/{ticket_id}/messages"))).json(&CreateMessage {
            ticket_id,
            direction: direction.to_string(),
            body: body.to_string(),
        }))
        .await
    }

    // ---- Update / Delete ----

    /// A company's billing details (ADR 40); empty when none were saved.
    pub async fn company_billing(&self, id: i64) -> Result<BillingDetails, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/companies/{id}/billing")))).await
    }

    pub async fn save_company_billing(&self, id: i64, input: &BillingDetails) -> Result<BillingDetails, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/companies/{id}/billing"))).json(input)).await
    }

    /// A contact's billing details (ADR 40); empty when none were saved.
    /// The mailboxes (needs `crm.mailboxes.manage`, so a user's token).
    pub async fn list_mailboxes(&self) -> Result<Vec<Mailbox>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/mailboxes"))).await
    }

    pub async fn create_mailbox(&self, input: &MailboxInput) -> Result<Mailbox, ApiError> {
        self.send(self.http.post(self.url("/api/v1/mailboxes")).json(input)).await
    }

    pub async fn update_mailbox(&self, id: i64, input: &MailboxInput) -> Result<Mailbox, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/mailboxes/{id}"))).json(input)).await
    }

    /// Mailboxes other apps may send from (ADR 43).
    pub async fn mail_senders(&self) -> Result<Vec<MailSender>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/mailboxes/senders"))).await
    }

    /// Send one mail from a mailbox now. Attachments are given as
    /// `(file name, MIME type, bytes)`.
    pub async fn send_mail(
        &self,
        mailbox_id: i64,
        to: Vec<String>,
        subject: &str,
        body: &str,
        attachments: &[(String, String, Vec<u8>)],
    ) -> Result<SentMail, ApiError> {
        use base64::Engine as _;
        let input = SendMail {
            to,
            cc: Vec::new(),
            subject: subject.to_string(),
            body: body.to_string(),
            attachments: attachments
                .iter()
                .map(|(filename, content_type, data)| MailAttachmentInput {
                    filename: filename.clone(),
                    content_type: content_type.clone(),
                    data_base64: base64::engine::general_purpose::STANDARD.encode(data),
                })
                .collect(),
        };
        self.send(self.http.post(self.url(&format!("/api/v1/mailboxes/{mailbox_id}/send"))).json(&input)).await
    }

    pub async fn contact_billing(&self, id: i64) -> Result<BillingDetails, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/contacts/{id}/billing")))).await
    }

    pub async fn save_contact_billing(&self, id: i64, input: &BillingDetails) -> Result<BillingDetails, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/contacts/{id}/billing"))).json(input)).await
    }

    pub async fn update_company(&self, id: i64, input: &UpdateCompany) -> Result<Company, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/companies/{id}"))).json(input)).await
    }

    pub async fn delete_company(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/companies/{id}")))).await
    }

    pub async fn update_contact(&self, id: i64, input: &UpdateContact) -> Result<ContactWithCompany, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/contacts/{id}"))).json(input)).await
    }

    pub async fn delete_contact(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/contacts/{id}")))).await
    }

    pub async fn update_deal(&self, id: i64, input: &UpdateDeal) -> Result<Deal, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/deals/{id}"))).json(input)).await
    }

    /// Set only a deal's stage; the deal as it is afterwards.
    pub async fn set_deal_stage(&self, id: i64, input: &SetDealStage) -> Result<Deal, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/deals/{id}/stage"))).json(input)).await
    }

    pub async fn delete_deal(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/deals/{id}")))).await
    }

    pub async fn update_ticket(&self, id: i64, input: &UpdateTicket) -> Result<TicketWithContact, ApiError> {
        self.send(self.http.put(self.url(&format!("/api/v1/tickets/{id}"))).json(input)).await
    }

    pub async fn delete_ticket(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/tickets/{id}")))).await
    }

    pub async fn delete_message(&self, id: i64) -> Result<(), ApiError> {
        self.send_unit(self.http.delete(self.url(&format!("/api/v1/messages/{id}")))).await
    }
}
