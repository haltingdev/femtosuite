//! Web UI: Templates.

use super::*;

// ---- Templates ----

/// Contact detail view (plain strings keep the template simple).
pub(super) struct ContactDetail {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) company: String,
    /// 0 when the contact has no company (the hours panel is left out).
    pub(super) company_id: i64,
    pub(super) email: String,
    pub(super) phone: String,
    pub(super) notes: String,
    pub(super) has_notes: bool,
    pub(super) tags: Vec<String>,
    pub(super) created_at: String,
}

impl ContactDetail {
    pub(super) fn from_contact(c: ContactWithCompany, fmt: &Fmt) -> Self {
        let has_notes = !c.notes.is_empty();
        Self {
            id: c.id,
            name: c.name,
            company: c.company_name.unwrap_or_default(),
            company_id: c.company_id.unwrap_or(0),
            email: c.email,
            phone: c.phone,
            notes: c.notes,
            has_notes,
            tags: c.tags,
            created_at: fmt.datetime(&c.created_at),
        }
    }
}

/// A synced order from tiny-orders, as shown in the buying history.
pub(super) struct OrderHistoryRow {
    pub(super) ordered_at: String,
    pub(super) status: String,
    pub(super) total: String,
    pub(super) invoice_label: String,
}

impl OrderHistoryRow {
    pub(super) fn from_order(o: &OrderWithCustomer, fmt: &Fmt, tr: &Tr) -> Self {
        // "{number} · {status}" — the separator stays, the status part
        // is the translated enum label (raw value as fallback).
        let invoice_label = match (&o.invoice_number, &o.invoice_status) {
            (Some(n), Some(s)) => format!("{n} · {}", tr.t_enum("status", s)),
            _ => "—".to_string(),
        };
        Self {
            ordered_at: fmt.datetime(&o.ordered_at),
            status: o.status.clone(),
            total: fmt.money(o.total_cents, &o.currency),
            invoice_label,
        }
    }
}

/// An invoice from tiny-orders, as shown in the buying history.
pub(super) struct InvoiceHistoryRow {
    pub(super) number: String,
    pub(super) status: String,
    pub(super) amount: String,
    pub(super) due_date: String,
}

impl InvoiceHistoryRow {
    pub(super) fn from_invoice(i: &InvoiceWithOrder, fmt: &Fmt) -> Self {
        Self {
            number: i.display_number(),
            status: i.status.clone(),
            amount: fmt.money(i.amount_cents, &i.currency),
            due_date: fmt.date(&i.due_date),
        }
    }
}

/// A linked task from tiny-projects, as shown on the contact page.
pub(super) struct LinkedTaskRow {
    pub(super) title: String,
    pub(super) project: String,
    pub(super) status: String,
    pub(super) priority: String,
}

impl From<LinkedTask> for LinkedTaskRow {
    fn from(t: LinkedTask) -> Self {
        Self { title: t.title, project: t.project_name.unwrap_or_default(), status: t.status, priority: t.priority }
    }
}

#[derive(Template)]
#[template(path = "dashboard.html")]
pub(super) struct DashboardTemplate {
    pub(super) tr: Tr,
    pub(super) stats: Stats,
    /// Open pipeline value, one line per currency (never summed across).
    pub(super) open_value_lines: Vec<String>,
    pub(super) has_open_value: bool,
    pub(super) recent_tickets: Vec<TicketRow>,
    pub(super) has_recent: bool,
}

#[derive(Template)]
#[template(path = "contacts.html")]
pub(super) struct ContactsTemplate {
    pub(super) tr: Tr,
    pub(super) contacts: Vec<ContactRow>,
    /// The tag the list is filtered by, empty for all.
    pub(super) tag: String,
    /// The marketing consent filter (GET form).
    pub(super) consent_filter: Vec<SelectOption>,
    pub(super) filtered: bool,
    /// This list with its filters, to come back to.
    pub(super) next: String,
}

/// A contact on the company page.
pub(super) struct CompanyContactRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) email: String,
    pub(super) phone: String,
    pub(super) tags: Vec<String>,
    /// The company's primary contact (ADR 49).
    pub(super) primary: bool,
}

#[derive(Template)]
#[template(path = "company_detail.html")]
pub(super) struct CompanyDetailTemplate {
    pub(super) tr: Tr,
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) tags: Vec<String>,
    pub(super) created_at: String,
    /// The primary contact first, then by name.
    pub(super) contacts: Vec<CompanyContactRow>,
    pub(super) tickets: Vec<TicketRow>,
    pub(super) deals: Vec<DealRow>,
}

#[derive(Template)]
#[template(path = "contact_detail.html")]
pub(super) struct ContactDetailTemplate {
    pub(super) tr: Tr,
    pub(super) contact: ContactDetail,
    /// "Call" and "Send meeting link" (plan integrations.md).
    pub(super) call: Option<CallButtons>,
    pub(super) notice: String,
    /// Marketing consent: the current status and its history.
    pub(super) consent: String,
    pub(super) consent_class: &'static str,
    pub(super) consent_history: Vec<ConsentRow>,
    pub(super) tickets: Vec<TicketRow>,
    pub(super) has_tickets: bool,
    pub(super) linked_tasks: Vec<LinkedTaskRow>,
    pub(super) has_linked: bool,
    pub(super) no_linked_note: bool,
    pub(super) projects_up: bool,
    pub(super) order_history: Vec<OrderHistoryRow>,
    pub(super) has_order_history: bool,
    pub(super) invoice_history: Vec<InvoiceHistoryRow>,
    pub(super) has_invoice_history: bool,
    pub(super) no_history_note: bool,
    pub(super) orders_up: bool,
}

#[derive(Template)]
#[template(path = "deals.html")]
pub(super) struct DealsTemplate {
    pub(super) tr: Tr,
    pub(super) deals: Vec<DealRow>,
    /// The tag the list is filtered by, empty for all.
    pub(super) tag: String,
    /// This list with its filters, to come back to.
    pub(super) next: String,
}

#[derive(Template)]
#[template(path = "tickets.html")]
pub(super) struct TicketsTemplate {
    pub(super) tr: Tr,
    pub(super) tickets: Vec<TicketRow>,
    /// Mailbox filter tabs; empty when there are no mailboxes.
    pub(super) mailbox_tabs: Vec<MailboxTab>,
    pub(super) mailbox_filter: String,
    /// The category and priority filter pickers (GET form).
    pub(super) category_filter: Vec<SelectOption>,
    pub(super) priority_filter: Vec<SelectOption>,
    /// Empty (no picker) while no ticket has a tag.
    pub(super) tag_filter: Vec<SelectOption>,
    /// Newest first, or by priority.
    pub(super) sort_options: Vec<SelectOption>,
    /// Some filter beyond the mailbox is set (shows "clear").
    pub(super) filtered: bool,
    /// This list with its filters, to come back to.
    pub(super) next: String,
}

/// One line of a ticket's history, ready to show.
pub(super) struct TicketEventView {
    pub(super) when: String,
    pub(super) actor: String,
    pub(super) field: String,
    pub(super) old: String,
    pub(super) new: String,
    /// Came from mail ingest (a reply reopened the ticket).
    pub(super) by_mail: bool,
    /// Accepted from the triage inbox.
    pub(super) by_triage: bool,
}

pub(super) struct FilterTab {
    pub(super) value: String,
    pub(super) label: String,
}

#[derive(Template)]
#[template(path = "ticket_detail.html")]
pub(super) struct TicketDetailTemplate {
    pub(super) tr: Tr,
    pub(super) ticket: TicketRow,
    pub(super) messages: Vec<MessageView>,
    pub(super) statuses: Vec<StatusChoice>,
    /// The change history, oldest first.
    pub(super) events: Vec<TicketEventView>,
    /// False on the page; the history partial is shared with the status
    /// action, which swaps it out of band.
    pub(super) oob: bool,
    /// What a reply does: "Sends an email to …" or "saved as a note".
    pub(super) reply_hint: String,
    pub(super) reply_sends_mail: bool,
}

#[derive(Template)]
#[template(path = "_message.html")]
pub(super) struct MessageTemplate {
    pub(super) tr: Tr,
    pub(super) message: MessageView,
}

#[derive(Template)]
#[template(path = "_status_badge.html")]
pub(super) struct StatusBadgeTemplate {
    pub(super) tr: Tr,
    pub(super) status: String,
    /// The history with the change, swapped in out of band: the page
    /// always has the `#ticket-history` slot (`_ticket_history.html`).
    pub(super) events: Vec<TicketEventView>,
    pub(super) oob: bool,
}

#[derive(Template)]
#[template(path = "companies.html")]
pub(super) struct CompaniesTemplate {
    pub(super) tr: Tr,
    pub(super) companies: Vec<CompanyRow>,
    /// The tag the list is filtered by, empty for all.
    pub(super) tag: String,
    /// This list with its filters, to come back to.
    pub(super) next: String,
}

/// Shared context for the ticket edit modal / page / form partial.
pub(super) struct TicketEditForm {
    /// Form target: `/tickets/new` or `/tickets/{{id}}/edit`.
    pub(super) action: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) subject: String,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) category_options: Vec<SelectOption>,
    pub(super) priority_options: Vec<SelectOption>,
    /// Comma-separated, as typed.
    pub(super) tags: String,
    pub(super) tag_hint: String,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

#[derive(Template)]
#[template(path = "_ticket_edit_modal.html")]
pub(super) struct TicketEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: TicketEditForm,
}

#[derive(Template)]
#[template(path = "ticket_edit.html")]
pub(super) struct TicketEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: TicketEditForm,
}

/// The billing section's fields, as text (ADR 40).
#[derive(Default, Clone)]
pub(super) struct BillingForm {
    pub(super) name: String,
    pub(super) street: String,
    pub(super) postcode: String,
    pub(super) city: String,
    pub(super) country: String,
    pub(super) vat_id: String,
    pub(super) email: String,
    pub(super) terms: String,
    pub(super) reference: String,
}

impl From<&BillingDetails> for BillingForm {
    fn from(b: &BillingDetails) -> Self {
        Self {
            name: b.name.clone(),
            street: b.street.clone(),
            postcode: b.postcode.clone(),
            city: b.city.clone(),
            country: b.country.clone(),
            vat_id: b.vat_id.clone(),
            email: b.invoice_email.clone(),
            terms: b.payment_terms_days.map(|d| d.to_string()).unwrap_or_default(),
            reference: b.buyer_reference.clone(),
        }
    }
}

/// Shared context for the contact edit modal / page / form partial.
pub(super) struct ContactEditForm {
    /// Form target: `/contacts/new` or `/contacts/{{id}}/edit`.
    pub(super) action: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) name: String,
    pub(super) company_options: Vec<SelectOption>,
    pub(super) email: String,
    pub(super) phone: String,
    pub(super) notes: String,
    /// Comma-separated, as typed.
    pub(super) tags: String,
    /// The tags already in use, so people reuse them.
    pub(super) tag_hint: String,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
    /// Editing (not creating): the billing section shows.
    pub(super) show_billing: bool,
    pub(super) billing: BillingForm,
}

#[derive(Template)]
#[template(path = "_contact_edit_modal.html")]
pub(super) struct ContactEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: ContactEditForm,
}

#[derive(Template)]
#[template(path = "contact_edit.html")]
pub(super) struct ContactEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: ContactEditForm,
}

/// Shared context for the deal edit modal / page / form partial.
pub(super) struct DealEditForm {
    /// Form target: `/deals/new` or `/deals/{{id}}/edit`.
    pub(super) action: String,
    /// `crm:deal:{id}` for the attachments panel; empty for a new deal.
    pub(super) attachments_target: String,
    /// Where the panel with its quotes comes from; empty for a new deal.
    pub(super) quotes_url: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) title: String,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) value: String,
    pub(super) currency_options: Vec<SelectOption>,
    pub(super) stage_options: Vec<SelectOption>,
    /// Comma-separated, as typed.
    pub(super) tags: String,
    pub(super) tag_hint: String,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
}

#[derive(Template)]
#[template(path = "_deal_edit_modal.html")]
pub(super) struct DealEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: DealEditForm,
}

pub(super) struct DealQuoteRow {
    pub(super) url: String,
    pub(super) number: String,
    pub(super) tag: &'static str,
    pub(super) status_label: String,
    pub(super) amount: String,
}

#[derive(Template)]
#[template(path = "_deal_quotes.html")]
pub(super) struct DealQuotesTemplate {
    pub(super) tr: Tr,
    pub(super) quotes: Vec<DealQuoteRow>,
    /// "New quote" in tiny-orders; empty without the right to write one.
    pub(super) new_url: String,
}

#[derive(Template)]
#[template(path = "deal_edit.html")]
pub(super) struct DealEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: DealEditForm,
}

pub(super) struct CompanyEditForm {
    /// Form target: `/companies/new` or `/companies/{id}/edit`.
    pub(super) action: String,
    /// `crm:company:{id}` for the attachments panel; empty for a new one.
    pub(super) attachments_target: String,
    pub(super) heading: String,
    pub(super) submit_label: String,
    pub(super) name: String,
    /// Comma-separated, as typed.
    pub(super) tags: String,
    pub(super) tag_hint: String,
    /// The primary-contact picker (edit only: the company's contacts).
    pub(super) primary_options: Vec<SelectOption>,
    pub(super) next: String,
    pub(super) cancel_url: String,
    pub(super) in_modal: bool,
    pub(super) has_error: bool,
    pub(super) error: String,
    /// Editing (not creating): the billing section shows.
    pub(super) show_billing: bool,
    pub(super) billing: BillingForm,
}

#[derive(Template)]
#[template(path = "_company_edit_modal.html")]
pub(super) struct CompanyEditModalTemplate {
    pub(super) tr: Tr,
    pub(super) form: CompanyEditForm,
}

#[derive(Template)]
#[template(path = "company_edit.html")]
pub(super) struct CompanyEditPageTemplate {
    pub(super) tr: Tr,
    pub(super) form: CompanyEditForm,
}

/// A mailbox tab above the ticket list; its link keeps the other filters.
pub(super) struct MailboxTab {
    pub(super) href: String,
    pub(super) label: String,
    pub(super) current: bool,
}
