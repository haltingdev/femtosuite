//! Web UI: View models (plain strings keep the templates simple).
//!
//! All display formatting (money, dates) goes through `tiny_core::fmt::Fmt`,
//! built per request from the `Accept-Language` header — see the i18n plan.

use super::*;

// ---- View models (plain strings keep the templates simple) ----

pub(super) struct ContactRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) company: String,
    pub(super) company_id: Option<i64>,
    pub(super) email: String,
    pub(super) phone: String,
    pub(super) tags: Vec<String>,
    /// `agreed` or `unsubscribed`; empty for unknown (no tag shown).
    pub(super) consent: String,
    pub(super) consent_class: &'static str,
    pub(super) next: String,
}

impl ContactRow {
    pub(super) fn from_contact(c: ContactWithCompany, next: &str) -> Self {
        Self {
            consent_class: consent_class(&c.marketing_consent),
            consent: if c.marketing_consent == CONSENT_UNKNOWN { String::new() } else { c.marketing_consent },
            id: c.id,
            name: c.name,
            company_id: c.company_id,
            company: c.company_name.unwrap_or_default(),
            email: c.email,
            phone: c.phone,
            tags: c.tags,
            next: next.to_string(),
        }
    }
}

pub(super) struct TicketRow {
    pub(super) id: i64,
    pub(super) subject: String,
    /// The linked contact's name, else the requester's name or email.
    pub(super) contact: String,
    pub(super) contact_id: Option<i64>,
    /// `Name <email>` of who wrote in (mail tickets), else empty.
    pub(super) requester: String,
    pub(super) mailbox: String,
    pub(super) status: String,
    /// `low` / `normal` / `high` / `urgent`.
    pub(super) priority: String,
    /// Bulma tag modifier for the priority (empty for normal).
    pub(super) priority_class: &'static str,
    /// Category name, empty for none.
    pub(super) category: String,
    pub(super) tags: Vec<String>,
    pub(super) created_at: String,
    pub(super) next: String,
}

/// How a priority tag looks; `normal` gets no tag in lists.
pub(super) fn priority_class(priority: &str) -> &'static str {
    match priority {
        "urgent" => "is-danger",
        "high" => "is-warning",
        "low" => "is-light",
        _ => "",
    }
}

impl TicketRow {
    pub(super) fn from_ticket(t: TicketWithContact, next: &str, fmt: &Fmt, tr: &Tr) -> Self {
        let requester = match (t.requester_name.trim(), t.requester_email.trim()) {
            (_, "") => String::new(),
            ("", email) => email.to_string(),
            (name, email) => format!("{name} <{email}>"),
        };
        let contact = match t.contact_name {
            Some(name) => name,
            None if !t.requester_name.trim().is_empty() => t.requester_name.clone(),
            None => t.requester_email.clone(),
        };
        Self {
            id: t.id,
            subject: if t.subject.trim().is_empty() { tr.t("ticket-no-subject") } else { t.subject },
            contact,
            contact_id: t.contact_id,
            requester,
            mailbox: t.mailbox_name.unwrap_or_default(),
            status: t.status,
            priority_class: priority_class(&t.priority),
            priority: t.priority,
            category: t.category_name.unwrap_or_default(),
            tags: t.tags,
            created_at: fmt.datetime(&t.created_at),
            next: next.to_string(),
        }
    }
}

pub(super) struct CompanyRow {
    pub(super) id: i64,
    pub(super) name: String,
    pub(super) tags: Vec<String>,
    pub(super) created_at: String,
    pub(super) next: String,
}

impl CompanyRow {
    pub(super) fn from_company(c: Company, next: &str, fmt: &Fmt) -> Self {
        Self { id: c.id, name: c.name, tags: c.tags, created_at: fmt.datetime(&c.created_at), next: next.to_string() }
    }
}

pub(super) struct DealRow {
    pub(super) id: i64,
    pub(super) title: String,
    pub(super) contact: String,
    pub(super) contact_id: Option<i64>,
    pub(super) value: String,
    pub(super) stage: String,
    pub(super) tags: Vec<String>,
    pub(super) created_at: String,
    pub(super) next: String,
}

impl DealRow {
    pub(super) fn from_deal(d: DealWithContact, next: &str, fmt: &Fmt) -> Self {
        Self {
            id: d.id,
            title: d.title,
            contact: d.contact_name.unwrap_or_default(),
            contact_id: d.contact_id,
            value: fmt.money(d.value_cents, &d.currency),
            stage: d.stage,
            tags: d.tags,
            created_at: fmt.datetime(&d.created_at),
            next: next.to_string(),
        }
    }
}

pub(super) struct MessageView {
    pub(super) id: i64,
    pub(super) direction_label: String,
    pub(super) css_class: String,
    pub(super) body: String,
    /// The full mail text, when quoted history was cut from `body`.
    pub(super) body_full: String,
    pub(super) has_quoted: bool,
    /// `N attachments (not imported yet)`, empty without attachments.
    pub(super) attachments_note: String,
    /// Delivery state of an outbound mail: `queued`, `sent`, `failed`
    /// (empty for notes and inbound mail).
    pub(super) delivery_status: String,
    pub(super) delivery_label: String,
    pub(super) delivery_error: String,
    pub(super) can_retry: bool,
    /// A queued mail that already failed once: the last error and the
    /// attempt count, while the outbox keeps retrying.
    pub(super) retry_note: String,
    pub(super) has_raw: bool,
    pub(super) created_at: String,
    pub(super) next: String,
}

impl MessageView {
    pub(super) fn from_message(m: Message, fmt: &Fmt, tr: &Tr) -> Self {
        let inbound = m.direction == "inbound";
        let has_quoted = !m.body_full.trim().is_empty() && m.body_full.trim() != m.body.trim();
        let direction_label = match (inbound, m.from_name.trim(), m.from_email.trim()) {
            (true, "", "") => tr.t("direction-customer"),
            (true, "", email) => email.to_string(),
            (true, name, email) => format!("{name} <{email}>"),
            (false, _, _) if !m.author_label.trim().is_empty() => m.author_label.clone(),
            (false, _, _) => tr.t("direction-you"),
        };
        // Our own reasons in the reader's language; a server's answer as it came.
        let delivery_error = match m.delivery_error.as_str() {
            crate::mail::outbox::INTERRUPTED => tr.t("delivery-error-interrupted"),
            crate::mail::outbox::MAILBOX_DELETED => tr.t("delivery-error-mailbox-deleted"),
            crate::mail::outbox::NO_SMTP_SERVER => tr.t("delivery-error-no-smtp"),
            _ => m.delivery_error,
        };
        let delivery_status = if m.delivery_status == "none" { String::new() } else { m.delivery_status.clone() };
        Self {
            id: m.id,
            direction_label,
            css_class: if inbound { "inbound" } else { "outbound" }.to_string(),
            body: m.body,
            body_full: if has_quoted { m.body_full } else { String::new() },
            has_quoted,
            attachments_note: if m.attachments > 0 {
                tr.t_var("message-attachments-not-imported", "count", m.attachments)
            } else {
                String::new()
            },
            delivery_label: if delivery_status.is_empty() { String::new() } else { tr.t_enum("delivery", &delivery_status) },
            can_retry: delivery_status == "failed",
            retry_note: if delivery_status == "queued" && !delivery_error.is_empty() {
                format!("{} · {}", delivery_error, tr.t_var("message-delivery-attempts", "count", m.attempts))
            } else {
                String::new()
            },
            delivery_status,
            delivery_error,
            has_raw: m.message_id.is_some() && inbound,
            created_at: fmt.datetime(&m.created_at),
            next: String::new(),
        }
    }
}

/// A ticket-status choice on the ticket detail page: the raw value, for
/// the form POST and as the `$status` selector of `ticket-mark-status`
/// (the button text is a whole phrase per status, not "Mark as" + label).
pub(super) struct StatusChoice {
    pub(super) value: String,
}
