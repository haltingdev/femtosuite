//! Database queries for tiny-crm.
//! Shared by the web UI, the REST API and the MCP server.
//! Pool setup lives in `tiny_core::db`; types in `tiny_crm_api`.

use std::collections::HashMap;

use sqlx::SqlitePool;

use tiny_crm_api::*;

use crate::mail::outbox::Author;

// ---- Companies ----

pub async fn list_companies(pool: &SqlitePool) -> Result<Vec<Company>, sqlx::Error> {
    list_companies_tagged(pool, None).await
}

/// Companies, optionally only those with `tag` (case-insensitive), with
/// their tags filled in.
pub async fn list_companies_tagged(pool: &SqlitePool, tag: Option<&str>) -> Result<Vec<Company>, sqlx::Error> {
    let mut companies: Vec<Company> = match tag.map(str::trim).filter(|t| !t.is_empty()) {
        None => sqlx::query_as("SELECT * FROM companies ORDER BY name").fetch_all(pool).await?,
        Some(tag) => {
            sqlx::query_as(
                "SELECT co.* FROM companies co
                 JOIN company_tags ct ON ct.company_id = co.id
                 JOIN tags t ON t.id = ct.tag_id
                 WHERE t.scope = 'company' AND t.name_key = ?1
                 ORDER BY co.name",
            )
            .bind(tag_key(tag))
            .fetch_all(pool)
            .await?
        }
    };
    companies.sort_by_cached_key(|c| name_sort_key(&c.name));
    let ids: Vec<i64> = companies.iter().map(|c| c.id).collect();
    let mut tags = tags_for(pool, TagScope::Company, &ids).await?;
    for c in &mut companies {
        c.tags = tags.remove(&c.id).unwrap_or_default();
    }
    Ok(companies)
}

pub async fn create_company(pool: &SqlitePool, input: &CreateCompany) -> Result<Company, sqlx::Error> {
    let id = sqlx::query("INSERT INTO companies (name) VALUES (?)").bind(&input.name).execute(pool).await?.last_insert_rowid();
    get_company(pool, id).await
}

pub async fn get_company(pool: &SqlitePool, id: i64) -> Result<Company, sqlx::Error> {
    let mut company: Company = sqlx::query_as("SELECT * FROM companies WHERE id = ?").bind(id).fetch_one(pool).await?;
    company.tags = tags_for(pool, TagScope::Company, &[id]).await?.remove(&id).unwrap_or_default();
    Ok(company)
}

/// Whether `contact_id` belongs to `company_id` (the primary-contact rule).
pub async fn contact_in_company(pool: &SqlitePool, contact_id: i64, company_id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE id = ? AND company_id = ?)")
        .bind(contact_id)
        .bind(company_id)
        .fetch_one(pool)
        .await
}

pub async fn update_company(pool: &SqlitePool, id: i64, input: &UpdateCompany) -> Result<Company, sqlx::Error> {
    // Callers check the primary contact with `contact_in_company` first.
    sqlx::query("UPDATE companies SET name = ?, primary_contact_id = ? WHERE id = ?")
        .bind(input.name.trim())
        .bind(input.primary_contact_id)
        .bind(id)
        .execute(pool)
        .await?;
    get_company(pool, id).await
}

pub async fn delete_company(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    // contacts.company_id is ON DELETE SET NULL, so contacts survive.
    sqlx::query("DELETE FROM companies WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

// ---- Contacts ----

pub async fn list_contacts(pool: &SqlitePool) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    list_contacts_filtered(pool, None, None).await
}

/// Contacts with their tags filled in, optionally only those with `tag`
/// (case-insensitive) and those with this marketing consent.
pub async fn list_contacts_filtered(
    pool: &SqlitePool,
    tag: Option<&str>,
    consent: Option<&str>,
) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    let tag = tag.map(str::trim).filter(|t| !t.is_empty()).map(tag_key);
    let contacts: Vec<ContactWithCompany> = sqlx::query_as(
        "SELECT c.*, co.name AS company_name
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id
         WHERE (?1 IS NULL OR c.id IN (
                SELECT ct.contact_id FROM contact_tags ct JOIN tags t ON t.id = ct.tag_id
                WHERE t.scope = 'contact' AND t.name_key = ?1))
           AND (?2 IS NULL OR c.marketing_consent = ?2)
         ORDER BY c.name",
    )
    .bind(tag)
    .bind(consent.filter(|c| !c.is_empty()))
    .fetch_all(pool)
    .await?;
    with_contact_tags(pool, contacts).await
}

async fn with_contact_tags(pool: &SqlitePool, mut contacts: Vec<ContactWithCompany>) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    contacts.sort_by_cached_key(|c| name_sort_key(&c.name));
    let ids: Vec<i64> = contacts.iter().map(|c| c.id).collect();
    let mut tags = tags_for(pool, TagScope::Contact, &ids).await?;
    for c in &mut contacts {
        c.tags = tags.remove(&c.id).unwrap_or_default();
    }
    Ok(contacts)
}

/// The contacts of one company (primary-contact picker, company page).
pub async fn list_company_contacts(pool: &SqlitePool, company_id: i64) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    let contacts = sqlx::query_as(
        "SELECT c.*, co.name AS company_name
         FROM contacts c JOIN companies co ON co.id = c.company_id
         WHERE c.company_id = ? ORDER BY c.name",
    )
    .bind(company_id)
    .fetch_all(pool)
    .await?;
    with_contact_tags(pool, contacts).await
}

/// Targeted lookup: only the contacts with the given ids (ADR 16).
pub async fn list_contacts_by_ids(pool: &SqlitePool, ids: &[i64]) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT c.*, co.name AS company_name
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id
         WHERE c.id IN ({placeholders})
         ORDER BY c.name"
    );
    let mut q = sqlx::query_as::<_, ContactWithCompany>(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    q.fetch_all(pool).await
}

/// Targeted lookup: contacts with the given email (case-insensitive).
pub async fn find_contacts_by_email(pool: &SqlitePool, email: &str) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.*, co.name AS company_name
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id
         WHERE lower(c.email) = lower(?1)
         ORDER BY c.name",
    )
    .bind(email.trim())
    .fetch_all(pool)
    .await
}

/// Targeted lookup: contacts having any of the given emails
/// (case-insensitive; callers pass lowercased emails).
pub async fn find_contacts_by_emails(pool: &SqlitePool, emails: &[String]) -> Result<Vec<ContactWithCompany>, sqlx::Error> {
    if emails.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = emails.iter().map(|_| "?").collect::<Vec<_>>().join(",");
    let sql = format!(
        "SELECT c.*, co.name AS company_name
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id
         WHERE lower(trim(c.email)) IN ({placeholders})
         ORDER BY c.id"
    );
    let mut q = sqlx::query_as::<_, ContactWithCompany>(sqlx::AssertSqlSafe(sql));
    for e in emails {
        q = q.bind(e);
    }
    q.fetch_all(pool).await
}

pub async fn get_contact(pool: &SqlitePool, id: i64) -> Result<ContactWithCompany, sqlx::Error> {
    let mut contact: ContactWithCompany = sqlx::query_as(
        "SELECT c.*, co.name AS company_name
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id
         WHERE c.id = ?",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    contact.tags = tags_for(pool, TagScope::Contact, &[id]).await?.remove(&id).unwrap_or_default();
    Ok(contact)
}

pub async fn create_contact(pool: &SqlitePool, input: &CreateContact) -> Result<Contact, sqlx::Error> {
    let id = sqlx::query("INSERT INTO contacts (company_id, name, email, phone, notes) VALUES (?, ?, ?, ?, ?)")
        .bind(input.company_id)
        .bind(&input.name)
        .bind(&input.email)
        .bind(&input.phone)
        .bind(&input.notes)
        .execute(pool)
        .await?
        .last_insert_rowid();
    sqlx::query_as("SELECT * FROM contacts WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn update_contact(pool: &SqlitePool, id: i64, input: &UpdateContact) -> Result<Contact, sqlx::Error> {
    sqlx::query("UPDATE contacts SET company_id = ?, name = ?, email = ?, phone = ?, notes = ? WHERE id = ?")
        .bind(input.company_id)
        .bind(input.name.trim())
        .bind(input.email.trim())
        .bind(input.phone.trim())
        .bind(input.notes.trim())
        .bind(id)
        .execute(pool)
        .await?;
    // A contact that left its company is no longer that company's
    // primary contact.
    sqlx::query("UPDATE companies SET primary_contact_id = NULL WHERE primary_contact_id = ?1 AND id IS NOT ?2")
        .bind(id)
        .bind(input.company_id)
        .execute(pool)
        .await?;
    sqlx::query_as("SELECT * FROM contacts WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn delete_contact(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    // tickets/deals reference contacts ON DELETE SET NULL, so they survive.
    sqlx::query("DELETE FROM contacts WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

// ---- Deals ----

pub async fn list_deals(pool: &SqlitePool) -> Result<Vec<Deal>, sqlx::Error> {
    list_deals_where(pool, None, None).await
}

/// Deals with their tags, newest first. `ids`: only these (targeted
/// lookup, ADR 16); `tag`: only those with it (case-insensitive).
pub async fn list_deals_where(pool: &SqlitePool, ids: Option<&[i64]>, tag: Option<&str>) -> Result<Vec<Deal>, sqlx::Error> {
    let ids = ids.map(|ids| serde_json::to_string(ids).expect("a list of integers"));
    let mut deals: Vec<Deal> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT d.* FROM deals d
         WHERE (?1 IS NULL OR d.id IN (SELECT value FROM json_each(?1))) AND {}
         ORDER BY d.created_at DESC",
        TagScope::Deal.tagged("d", "?2")
    )))
    .bind(ids)
    .bind(tag_filter(tag))
    .fetch_all(pool)
    .await?;
    let ids: Vec<i64> = deals.iter().map(|d| d.id).collect();
    let mut tags = tags_for(pool, TagScope::Deal, &ids).await?;
    for d in &mut deals {
        d.tags = tags.remove(&d.id).unwrap_or_default();
    }
    Ok(deals)
}

/// The deals page: every deal, or those with `tag`.
pub async fn list_deals_with_contact(pool: &SqlitePool, tag: Option<&str>) -> Result<Vec<DealWithContact>, sqlx::Error> {
    let deals = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT d.*, c.name AS contact_name
         FROM deals d LEFT JOIN contacts c ON c.id = d.contact_id
         WHERE {} ORDER BY d.created_at DESC",
        TagScope::Deal.tagged("d", "?1")
    )))
    .bind(tag_filter(tag))
    .fetch_all(pool)
    .await?;
    with_deal_tags(pool, deals).await
}

/// The deals of a company's contacts, newest first (company page).
pub async fn list_deals_for_company(pool: &SqlitePool, company_id: i64) -> Result<Vec<DealWithContact>, sqlx::Error> {
    let deals = sqlx::query_as(
        "SELECT d.*, c.name AS contact_name
         FROM deals d JOIN contacts c ON c.id = d.contact_id
         WHERE c.company_id = ?
         ORDER BY d.created_at DESC, d.id DESC",
    )
    .bind(company_id)
    .fetch_all(pool)
    .await?;
    with_deal_tags(pool, deals).await
}

async fn with_deal_tags(pool: &SqlitePool, mut deals: Vec<DealWithContact>) -> Result<Vec<DealWithContact>, sqlx::Error> {
    let ids: Vec<i64> = deals.iter().map(|d| d.id).collect();
    let mut tags = tags_for(pool, TagScope::Deal, &ids).await?;
    for d in &mut deals {
        d.tags = tags.remove(&d.id).unwrap_or_default();
    }
    Ok(deals)
}

pub async fn create_deal(pool: &SqlitePool, input: &CreateDeal) -> Result<Deal, sqlx::Error> {
    let id = sqlx::query("INSERT INTO deals (contact_id, title, value_cents, currency, stage) VALUES (?, ?, ?, ?, ?)")
        .bind(input.contact_id)
        .bind(input.title.trim())
        .bind(input.value_cents)
        .bind(match input.currency.trim() {
            "" => crate::default_deal_currency(),
            c => c.to_uppercase(),
        })
        .bind(&input.stage)
        .execute(pool)
        .await?
        .last_insert_rowid();
    sqlx::query_as("SELECT * FROM deals WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn get_deal(pool: &SqlitePool, id: i64) -> Result<Deal, sqlx::Error> {
    let mut deal: Deal = sqlx::query_as("SELECT * FROM deals WHERE id = ?").bind(id).fetch_one(pool).await?;
    deal.tags = tags_for(pool, TagScope::Deal, &[id]).await?.remove(&id).unwrap_or_default();
    Ok(deal)
}

pub async fn update_deal(pool: &SqlitePool, id: i64, input: &UpdateDeal) -> Result<Deal, sqlx::Error> {
    sqlx::query("UPDATE deals SET contact_id = ?, title = ?, value_cents = ?, currency = ?, stage = ? WHERE id = ?")
        .bind(input.contact_id)
        .bind(input.title.trim())
        .bind(input.value_cents)
        .bind(input.currency.trim().to_uppercase())
        .bind(&input.stage)
        .bind(id)
        .execute(pool)
        .await?;
    get_deal(pool, id).await
}

/// Set only the stage, if the deal is at one of `only_from` (empty: at
/// any). One statement, so a change made meanwhile is not undone.
pub async fn set_deal_stage(pool: &SqlitePool, id: i64, input: &SetDealStage) -> Result<Deal, sqlx::Error> {
    let only_from = serde_json::to_string(&input.only_from).expect("a list of strings");
    sqlx::query(
        "UPDATE deals SET stage = ?1
         WHERE id = ?2 AND (json_array_length(?3) = 0 OR stage IN (SELECT value FROM json_each(?3)))",
    )
    .bind(&input.stage)
    .bind(id)
    .bind(only_from)
    .execute(pool)
    .await?;
    get_deal(pool, id).await
}

pub async fn delete_deal(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM deals WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

// ---- Tickets ----

/// Who is reading tickets (plan "Who sees which tickets", ADR 32).
/// Every ticket read goes through [`Viewer::ticket_visible`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Viewer {
    /// Admins, other apps (stack secret), dev mode without auth, and
    /// background jobs: every ticket.
    All,
    /// A signed-in user (tiny-auth id): tickets without a mailbox,
    /// of `everyone` mailboxes, and of `members` mailboxes they belong
    /// to. `None` (no resolved caller) sees only the unrestricted ones.
    User { id: Option<i64>, groups: Vec<i64> },
}

impl Viewer {
    pub fn from_caller(caller: Option<&tiny_auth_client::Caller>) -> Viewer {
        match caller {
            Some(c) if c.is_admin() => Viewer::All,
            Some(tiny_auth_client::Caller::Stack) => Viewer::All,
            Some(tiny_auth_client::Caller::User(u)) => Viewer::User { id: Some(u.id), groups: u.groups.clone() },
            _ => Viewer::User { id: None, groups: Vec::new() },
        }
    }

    /// The SQL condition "this viewer may see ticket `t`" (`t` = the
    /// tickets table alias; any table with a `mailbox_id` works, such as
    /// `inbox_mails`). The user id is an integer, inlined.
    pub fn ticket_visible(&self, t: &str) -> String {
        match self {
            Viewer::All => "1 = 1".to_string(),
            Viewer::User { id, groups } => {
                let mut member = match id {
                    Some(id) => format!(
                        " OR EXISTS (SELECT 1 FROM mailbox_members vmm WHERE vmm.mailbox_id = {t}.mailbox_id AND vmm.user_id = {id})"
                    ),
                    None => String::new(),
                };
                if !groups.is_empty() {
                    let list = groups.iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
                    member.push_str(&format!(
                        " OR EXISTS (SELECT 1 FROM mailbox_groups vmg WHERE vmg.mailbox_id = {t}.mailbox_id AND vmg.group_id IN ({list}))"
                    ));
                }
                format!(
                    "({t}.mailbox_id IS NULL
                      OR NOT EXISTS (SELECT 1 FROM mailboxes vmb WHERE vmb.id = {t}.mailbox_id AND vmb.visibility = 'members'){member})"
                )
            }
        }
    }
}

/// Ticket columns plus the names the lists show (alias `t`).
const TICKET_SELECT: &str = "SELECT t.*, c.name AS contact_name, mb.name AS mailbox_name, cat.name AS category_name
     FROM tickets t LEFT JOIN contacts c ON c.id = t.contact_id
             LEFT JOIN mailboxes mb ON mb.id = t.mailbox_id
             LEFT JOIN ticket_categories cat ON cat.id = t.category_id";

pub async fn list_tickets(pool: &SqlitePool, viewer: &Viewer, status: Option<&str>) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    list_tickets_filtered(pool, viewer, status, MailboxFilter::Any).await
}

/// Tickets by status and mailbox (`MailboxFilter::None` = entered by hand).
pub async fn list_tickets_filtered(
    pool: &SqlitePool,
    viewer: &Viewer,
    status: Option<&str>,
    mailbox: MailboxFilter,
) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    list_tickets_where(pool, viewer, &TicketFilter { status, mailbox, ..Default::default() }).await
}

/// What to list tickets by (every field optional).
#[derive(Debug, Clone, Copy, Default)]
pub struct TicketFilter<'a> {
    pub status: Option<&'a str>,
    pub mailbox: MailboxFilter,
    pub priority: Option<&'a str>,
    pub category_id: Option<i64>,
    /// Case-insensitive; empty is no filter.
    pub tag: Option<&'a str>,
    /// Urgent first, then newest within a priority (ADR 49 follow-up).
    pub by_priority: bool,
}

/// Tickets matching `filter`, newest first.
pub async fn list_tickets_where(
    pool: &SqlitePool,
    viewer: &Viewer,
    filter: &TicketFilter<'_>,
) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    let status = filter.status;
    let mailbox = filter.mailbox;
    let mut sql = format!("{TICKET_SELECT} WHERE {}", viewer.ticket_visible("t"));
    if status.is_some() {
        sql.push_str(" AND t.status = ?");
    }
    if filter.priority.is_some() {
        sql.push_str(" AND t.priority = ?");
    }
    if filter.category_id.is_some() {
        sql.push_str(" AND t.category_id = ?");
    }
    let tag = tag_filter(filter.tag);
    if tag.is_some() {
        sql.push_str(&format!(" AND {}", TagScope::Ticket.tagged("t", "?")));
    }
    match mailbox {
        MailboxFilter::Any => {}
        MailboxFilter::None => sql.push_str(" AND t.mailbox_id IS NULL"),
        MailboxFilter::Id(_) => sql.push_str(" AND t.mailbox_id = ?"),
    }
    if filter.by_priority {
        sql.push_str(
            " ORDER BY CASE t.priority WHEN 'urgent' THEN 0 WHEN 'high' THEN 1 WHEN 'normal' THEN 2 ELSE 3 END,
                       t.created_at DESC, t.id DESC",
        );
    } else {
        sql.push_str(" ORDER BY t.created_at DESC, t.id DESC");
    }
    let mut q = sqlx::query_as::<_, TicketWithContact>(sqlx::AssertSqlSafe(sql));
    if let Some(s) = status {
        q = q.bind(s);
    }
    if let Some(p) = filter.priority {
        q = q.bind(p);
    }
    if let Some(c) = filter.category_id {
        q = q.bind(c);
    }
    if tag.is_some() {
        // Twice: `tagged` asks whether there is a filter, then for it.
        q = q.bind(tag.clone()).bind(tag);
    }
    if let MailboxFilter::Id(id) = mailbox {
        q = q.bind(id);
    }
    with_ticket_tags(pool, q.fetch_all(pool).await?).await
}

async fn with_ticket_tags(pool: &SqlitePool, mut tickets: Vec<TicketWithContact>) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    let ids: Vec<i64> = tickets.iter().map(|t| t.id).collect();
    let mut tags = tags_for(pool, TagScope::Ticket, &ids).await?;
    for t in &mut tickets {
        t.tags = tags.remove(&t.id).unwrap_or_default();
    }
    Ok(tickets)
}

/// One ticket; a ticket the viewer may not see is "not found" (404,
/// not 403: no confirming that it exists).
pub async fn get_ticket(pool: &SqlitePool, viewer: &Viewer, id: i64) -> Result<TicketWithContact, sqlx::Error> {
    let mut ticket: TicketWithContact =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{TICKET_SELECT} WHERE t.id = ? AND {}", viewer.ticket_visible("t"))))
            .bind(id)
            .fetch_one(pool)
            .await?;
    ticket.tags = tags_for(pool, TagScope::Ticket, &[id]).await?.remove(&id).unwrap_or_default();
    Ok(ticket)
}

/// The tickets of a company's contacts, newest first (company page).
pub async fn list_tickets_for_company(pool: &SqlitePool, viewer: &Viewer, company_id: i64) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    let tickets = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TICKET_SELECT} WHERE t.contact_id IN (SELECT id FROM contacts WHERE company_id = ?) AND {} ORDER BY t.created_at DESC, t.id DESC",
        viewer.ticket_visible("t")
    )))
    .bind(company_id)
    .fetch_all(pool)
    .await?;
    with_ticket_tags(pool, tickets).await
}

/// All tickets for one contact (used by the contact detail page).
pub async fn list_tickets_for_contact(pool: &SqlitePool, viewer: &Viewer, contact_id: i64) -> Result<Vec<TicketWithContact>, sqlx::Error> {
    let tickets = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TICKET_SELECT} WHERE t.contact_id = ? AND {} ORDER BY t.created_at DESC",
        viewer.ticket_visible("t")
    )))
    .bind(contact_id)
    .fetch_all(pool)
    .await?;
    with_ticket_tags(pool, tickets).await
}

/// Create a ticket by hand. A priority or category set right away is
/// recorded in the history, like a later change.
pub async fn create_ticket(pool: &SqlitePool, input: &CreateTicket, author: &Author) -> Result<Ticket, sqlx::Error> {
    let priority = input.priority.as_deref().unwrap_or("normal");
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let id = sqlx::query("INSERT INTO tickets (contact_id, subject, priority, category_id) VALUES (?, ?, ?, ?)")
        .bind(input.contact_id)
        .bind(&input.subject)
        .bind(priority)
        .bind(input.category_id)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    if priority != "normal" {
        record_ticket_event(&mut tx, id, TicketField::Priority, "normal", priority, author, EventSource::Manual).await?;
    }
    if let Some(c) = input.category_id {
        record_ticket_event(&mut tx, id, TicketField::Category, "", &c.to_string(), author, EventSource::Manual).await?;
    }
    tx.commit().await?;
    sqlx::query_as("SELECT * FROM tickets WHERE id = ?").bind(id).fetch_one(pool).await
}

/// The fields whose changes go into `ticket_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketField {
    Status,
    Category,
    Priority,
}

impl TicketField {
    fn column(self) -> &'static str {
        match self {
            TicketField::Status => "status",
            TicketField::Category => "category_id",
            TicketField::Priority => "priority",
        }
    }

    fn name(self) -> &'static str {
        match self {
            TicketField::Status => "status",
            TicketField::Category => "category",
            TicketField::Priority => "priority",
        }
    }
}

/// Where a change came from (`ticket_events.source`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventSource {
    /// A person, through the web UI, REST or MCP.
    Manual,
    /// Mail ingest (a reply reopened the ticket).
    Mail,
    /// Accepted from the triage inbox (plan mail-triage.md).
    Triage,
}

impl EventSource {
    fn as_str(self) -> &'static str {
        match self {
            EventSource::Manual => "manual",
            EventSource::Mail => "mail",
            EventSource::Triage => "triage",
        }
    }
}

/// Append one entry to a ticket's history (inside the caller's
/// transaction).
pub async fn record_ticket_event(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    ticket_id: i64,
    field: TicketField,
    old: &str,
    new: &str,
    author: &Author,
    source: EventSource,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ticket_events (ticket_id, field, old_value, new_value, actor_user_id, actor_label, source)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(ticket_id)
    .bind(field.name())
    .bind(old)
    .bind(new)
    .bind(author.user_id)
    .bind(&author.label)
    .bind(source.as_str())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Set one tracked field and record the change; no entry when the value
/// stays the same. `value` is the status or priority, or the category id
/// (`""` = none). Returns whether it changed.
async fn set_ticket_field(pool: &SqlitePool, id: i64, field: TicketField, value: &str, author: &Author) -> Result<bool, sqlx::Error> {
    let col = field.column();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let old: String =
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COALESCE(CAST({col} AS TEXT), '') FROM tickets WHERE id = ?")))
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if old == value {
        return Ok(false);
    }
    let q = format!("UPDATE tickets SET {col} = ? WHERE id = ?");
    let q = sqlx::query(sqlx::AssertSqlSafe(q));
    let q = if field == TicketField::Category { q.bind(value.parse::<i64>().ok()) } else { q.bind(value) };
    q.bind(id).execute(&mut *tx).await?;
    record_ticket_event(&mut tx, id, field, &old, value, author, EventSource::Manual).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn set_ticket_status(pool: &SqlitePool, id: i64, status: &str, author: &Author) -> Result<bool, sqlx::Error> {
    set_ticket_field(pool, id, TicketField::Status, status, author).await
}

pub async fn set_ticket_priority(pool: &SqlitePool, id: i64, priority: &str, author: &Author) -> Result<bool, sqlx::Error> {
    set_ticket_field(pool, id, TicketField::Priority, priority, author).await
}

/// Callers check the category with [`usable_category`] first.
pub async fn set_ticket_category(pool: &SqlitePool, id: i64, category_id: Option<i64>, author: &Author) -> Result<bool, sqlx::Error> {
    let value = category_id.map(|c| c.to_string()).unwrap_or_default();
    set_ticket_field(pool, id, TicketField::Category, &value, author).await
}

/// A ticket's history, oldest first.
pub async fn list_ticket_events(pool: &SqlitePool, ticket_id: i64) -> Result<Vec<TicketEvent>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM ticket_events WHERE ticket_id = ? ORDER BY created_at, id").bind(ticket_id).fetch_all(pool).await
}

// ---- Ticket categories ----

/// Categories in picker order; archived ones only with `include_archived`.
/// `uses` counts the tickets in each.
pub async fn list_ticket_categories(pool: &SqlitePool, include_archived: bool) -> Result<Vec<TicketCategory>, sqlx::Error> {
    let filter = if include_archived { "" } else { "WHERE c.archived = 0" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT c.*, (SELECT COUNT(*) FROM tickets t WHERE t.category_id = c.id) AS uses
         FROM ticket_categories c {filter} ORDER BY c.archived, c.position, c.name"
    )))
    .fetch_all(pool)
    .await
}

pub async fn get_ticket_category(pool: &SqlitePool, id: i64) -> Result<TicketCategory, sqlx::Error> {
    sqlx::query_as("SELECT * FROM ticket_categories WHERE id = ?").bind(id).fetch_one(pool).await
}

/// Whether a ticket may be put into this category (it exists and is not
/// archived). `None` (no category) is always fine.
pub async fn usable_category(pool: &SqlitePool, id: Option<i64>) -> Result<bool, sqlx::Error> {
    match id {
        None => Ok(true),
        Some(id) => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ticket_categories WHERE id = ? AND archived = 0)")
                .bind(id)
                .fetch_one(pool)
                .await
        }
    }
}

/// `Ok(None)` when the name is taken.
pub async fn create_ticket_category(pool: &SqlitePool, name: &str) -> Result<Option<TicketCategory>, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO ticket_categories (name, position)
         VALUES (?, (SELECT COALESCE(MAX(position), 0) + 1 FROM ticket_categories))",
    )
    .bind(name.trim())
    .execute(pool)
    .await;
    match result {
        Ok(r) => Ok(Some(get_ticket_category(pool, r.last_insert_rowid()).await?)),
        Err(e) if is_unique_violation(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// `Ok(None)` when the new name is taken by another category.
pub async fn update_ticket_category(
    pool: &SqlitePool,
    id: i64,
    input: &UpdateTicketCategory,
) -> Result<Option<TicketCategory>, sqlx::Error> {
    let result = sqlx::query("UPDATE ticket_categories SET name = ?, archived = ? WHERE id = ?")
        .bind(input.name.trim())
        .bind(input.archived)
        .bind(id)
        .execute(pool)
        .await;
    match result {
        Ok(_) => Ok(Some(get_ticket_category(pool, id).await?)),
        Err(e) if is_unique_violation(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Move a category one place up (`-1`) or down (`+1`) among the active ones.
pub async fn move_ticket_category(pool: &SqlitePool, id: i64, step: i64) -> Result<(), sqlx::Error> {
    let mut order: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM ticket_categories WHERE archived = 0 ORDER BY position, name").fetch_all(pool).await?;
    let Some(i) = order.iter().position(|&c| c == id) else { return Ok(()) };
    let j = i as i64 + step;
    if j < 0 || j >= order.len() as i64 {
        return Ok(());
    }
    order.swap(i, j as usize);
    let mut tx = tiny_core::db::begin_write(pool).await?;
    for (pos, cid) in order.iter().enumerate() {
        sqlx::query("UPDATE ticket_categories SET position = ? WHERE id = ?").bind(pos as i64 + 1).bind(cid).execute(&mut *tx).await?;
    }
    tx.commit().await
}

fn is_unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.is_unique_violation())
}

// ---- Tags ----

/// Which records a tag belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagScope {
    Company,
    Contact,
    Ticket,
    Deal,
}

/// Ids above this are in `work_tags` (migration 0019), the rest in `tags`.
const WORK_TAG_IDS_ABOVE: i64 = 1_000_000_000;

/// The table that holds the tag `id`.
fn tag_table(id: i64) -> &'static str {
    if id > WORK_TAG_IDS_ABOVE {
        "work_tags"
    } else {
        "tags"
    }
}

impl TagScope {
    pub fn parse(s: &str) -> Option<TagScope> {
        match s {
            "company" => Some(TagScope::Company),
            "contact" => Some(TagScope::Contact),
            "ticket" => Some(TagScope::Ticket),
            "deal" => Some(TagScope::Deal),
            _ => None,
        }
    }

    /// Every scope, without those of areas that are switched off (ADR 97).
    pub fn used() -> impl Iterator<Item = TagScope> {
        let all = [TagScope::Company, TagScope::Contact, TagScope::Ticket, TagScope::Deal];
        all.into_iter().filter(|s| tiny_core::features::record_on("crm", s.as_str()))
    }

    /// One of the scopes in use, or what is allowed instead.
    pub fn parse_used(s: &str) -> Result<TagScope, tiny_crm_api::ValidationError> {
        TagScope::parse(s).filter(|scope| TagScope::used().any(|u| u == *scope)).ok_or_else(|| {
            let allowed: Vec<&str> = TagScope::used().map(TagScope::as_str).collect();
            tiny_crm_api::ValidationError::new("tag-scope-invalid").arg("allowed", allowed.join(", "))
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TagScope::Company => "company",
            TagScope::Contact => "contact",
            TagScope::Ticket => "ticket",
            TagScope::Deal => "deal",
        }
    }

    /// (link table, record column)
    fn link(self) -> (&'static str, &'static str) {
        match self {
            TagScope::Company => ("company_tags", "company_id"),
            TagScope::Contact => ("contact_tags", "contact_id"),
            TagScope::Ticket => ("ticket_tags", "ticket_id"),
            TagScope::Deal => ("deal_tags", "deal_id"),
        }
    }

    /// The table that holds the scope's tags. Two, because the CHECK on
    /// `tags.scope` can't be widened (ADR 71).
    fn table(self) -> &'static str {
        match self {
            TagScope::Company | TagScope::Contact => "tags",
            TagScope::Ticket | TagScope::Deal => "work_tags",
        }
    }

    /// The SQL condition "`record` (a table alias) carries the tag whose
    /// key is `param`, or `param` is NULL".
    fn tagged(self, record: &str, param: &str) -> String {
        let (link, col) = self.link();
        let tags = self.table();
        format!(
            "({param} IS NULL OR EXISTS (SELECT 1 FROM {link} vl JOIN {tags} vt ON vt.id = vl.tag_id
               WHERE vl.{col} = {record}.id AND vt.name_key = {param}))"
        )
    }
}

/// The key tags are matched by: lowercase, Unicode-aware.
pub fn tag_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// What to bind for [`TagScope::tagged`]: the key, `None` for no filter.
fn tag_filter(tag: Option<&str>) -> Option<String> {
    tag.map(tag_key).filter(|t| !t.is_empty())
}

/// Sorts German names as a reader expects (ä with a, ß as ss).
fn name_sort_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .flat_map(|c| match c {
            'ä' => vec!['a'],
            'ö' => vec!['o'],
            'ü' => vec!['u'],
            'ß' => vec!['s', 's'],
            other => vec![other],
        })
        .collect()
}

/// Tag names per record id, sorted by name.
pub async fn tags_for(pool: &SqlitePool, scope: TagScope, ids: &[i64]) -> Result<HashMap<i64, Vec<String>>, sqlx::Error> {
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    if ids.is_empty() {
        return Ok(out);
    }
    let (table, col) = scope.link();
    let tags = scope.table();
    // Small lists bind ids; large ones (whole tables) read every link.
    let rows: Vec<(i64, String)> = if ids.len() <= 200 {
        let placeholders = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT l.{col}, t.name FROM {table} l JOIN {tags} t ON t.id = l.tag_id
             WHERE l.{col} IN ({placeholders})"
        );
        let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
        for id in ids {
            q = q.bind(id);
        }
        q.fetch_all(pool).await?
    } else {
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT l.{col}, t.name FROM {table} l JOIN {tags} t ON t.id = l.tag_id")))
            .fetch_all(pool)
            .await?
    };
    for (id, name) in rows {
        out.entry(id).or_default().push(name);
    }
    for names in out.values_mut() {
        names.sort_by_cached_key(|n| name_sort_key(n));
    }
    Ok(out)
}

/// The id of the tag `name` in `scope`, created if it doesn't exist
/// (matched ignoring case; an existing tag keeps its spelling).
pub async fn ensure_tag(conn: &mut sqlx::SqliteConnection, scope: TagScope, name: &str) -> Result<i64, sqlx::Error> {
    let table = scope.table();
    sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO {table} (scope, name, name_key) VALUES (?, ?, ?) ON CONFLICT DO NOTHING")))
        .bind(scope.as_str())
        .bind(name)
        .bind(tag_key(name))
        .execute(&mut *conn)
        .await?;
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT id FROM {table} WHERE scope = ? AND name_key = ?")))
        .bind(scope.as_str())
        .bind(tag_key(name))
        .fetch_one(&mut *conn)
        .await
}

/// Replace a record's tags by `names` (already normalised). Names that
/// don't exist yet in the scope become new tags; existing ones are
/// matched ignoring case and keep their spelling.
pub async fn set_record_tags(pool: &SqlitePool, scope: TagScope, record_id: i64, names: &[String]) -> Result<(), sqlx::Error> {
    let (table, col) = scope.link();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let mut ids = Vec::new();
    for name in names {
        ids.push(ensure_tag(&mut tx, scope, name).await?);
    }
    let current: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT tag_id FROM {table} WHERE {col} = ?")))
        .bind(record_id)
        .fetch_all(&mut *tx)
        .await?;
    for old in current.iter().filter(|t| !ids.contains(t)) {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE {col} = ? AND tag_id = ?")))
            .bind(record_id)
            .bind(old)
            .execute(&mut *tx)
            .await?;
    }
    for new in ids.iter().filter(|t| !current.contains(t)) {
        sqlx::query(sqlx::AssertSqlSafe(format!("INSERT INTO {table} ({col}, tag_id) VALUES (?, ?)")))
            .bind(record_id)
            .bind(new)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// The tags of one scope with how many records carry each, by name.
/// Ticket tags count only the tickets the viewer may see, and a tag that
/// is only on hidden ones is left out: its name may say what they are
/// about.
pub async fn list_tags(pool: &SqlitePool, viewer: &Viewer, scope: TagScope) -> Result<Vec<Tag>, sqlx::Error> {
    let (link, _) = scope.link();
    let table = scope.table();
    let (uses, listed) = match scope {
        TagScope::Ticket => {
            let (uses, listed) = ticket_tag_sql(viewer);
            (uses, format!("AND {listed}"))
        }
        _ => (format!("(SELECT COUNT(*) FROM {link} l WHERE l.tag_id = t.id)"), String::new()),
    };
    let mut tags: Vec<Tag> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT t.*, {uses} AS uses FROM {table} t WHERE t.scope = ? {listed}")))
            .bind(scope.as_str())
            .fetch_all(pool)
            .await?;
    tags.sort_by_cached_key(|t| name_sort_key(&t.name));
    Ok(tags)
}

/// For a ticket tag `t`: how many visible tickets carry it, and whether
/// the viewer may know it (on a visible ticket, or on none at all).
fn ticket_tag_sql(viewer: &Viewer) -> (String, String) {
    let visible = viewer.ticket_visible("k");
    let on_visible = format!("FROM ticket_tags l JOIN tickets k ON k.id = l.ticket_id WHERE l.tag_id = t.id AND {visible}");
    (
        format!("(SELECT COUNT(*) {on_visible})"),
        format!("(EXISTS (SELECT 1 {on_visible}) OR NOT EXISTS (SELECT 1 FROM ticket_tags l WHERE l.tag_id = t.id))"),
    )
}

/// One tag; a ticket tag the viewer can't see in [`list_tags`] is "not
/// found".
pub async fn get_tag(pool: &SqlitePool, viewer: &Viewer, id: i64) -> Result<Tag, sqlx::Error> {
    let table = tag_table(id);
    let (_, listed) = ticket_tag_sql(viewer);
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT t.* FROM {table} t WHERE t.id = ? AND (t.scope <> 'ticket' OR {listed})")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// `Ok(None)` when another tag of the scope already has the name (merge
/// instead).
pub async fn rename_tag(pool: &SqlitePool, id: i64, name: &str) -> Result<Option<Tag>, sqlx::Error> {
    let update = format!("UPDATE {} SET name = ?, name_key = ? WHERE id = ?", tag_table(id));
    match sqlx::query(sqlx::AssertSqlSafe(update)).bind(name).bind(tag_key(name)).bind(id).execute(pool).await {
        Ok(_) => Ok(Some(get_tag(pool, &Viewer::All, id).await?)),
        Err(e) if is_unique_violation(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Give every record of tag `from` the tag `into` (same scope, checked by
/// the caller), then delete `from`.
pub async fn merge_tag(pool: &SqlitePool, from: &Tag, into: &Tag) -> Result<(), sqlx::Error> {
    let scope = TagScope::parse(&from.scope).expect("scope from the database");
    let (table, col) = scope.link();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT OR IGNORE INTO {table} ({col}, tag_id) SELECT {col}, ? FROM {table} WHERE tag_id = ?"
    )))
    .bind(into.id)
    .bind(from.id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE tag_id = ?"))).bind(from.id).execute(&mut *tx).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {} WHERE id = ?", scope.table()))).bind(from.id).execute(&mut *tx).await?;
    tx.commit().await
}

/// Delete a tag; it disappears from every record.
pub async fn delete_tag(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let tag = get_tag(pool, &Viewer::All, id).await?;
    let scope = TagScope::parse(&tag.scope).expect("scope from the database");
    let (table, _) = scope.link();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    // Explicit, so the search triggers on the link table run.
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE tag_id = ?"))).bind(id).execute(&mut *tx).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {} WHERE id = ?", scope.table()))).bind(id).execute(&mut *tx).await?;
    tx.commit().await
}

pub async fn update_ticket(pool: &SqlitePool, id: i64, input: &UpdateTicket) -> Result<Ticket, sqlx::Error> {
    sqlx::query("UPDATE tickets SET contact_id = ?, subject = ? WHERE id = ?")
        .bind(input.contact_id)
        .bind(input.subject.trim())
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query_as("SELECT * FROM tickets WHERE id = ?").bind(id).fetch_one(pool).await
}

/// Delete a ticket with its thread and the original mails of it
/// (`mail_dir`: where mails from before ADR 65 may still be files).
pub async fn delete_ticket(pool: &SqlitePool, mail_dir: &std::path::Path, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let raw_paths = crate::mail::raw::forget(&mut tx, crate::mail::raw::Deleted::Ticket(id)).await?;
    // messages.ticket_id is ON DELETE CASCADE, so the thread goes too.
    sqlx::query("DELETE FROM tickets WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    crate::mail::raw::remove_files(mail_dir, &raw_paths).await;
    Ok(())
}

// ---- Messages ----

pub async fn list_messages(pool: &SqlitePool, ticket_id: i64) -> Result<Vec<Message>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM messages WHERE ticket_id = ? ORDER BY created_at, id").bind(ticket_id).fetch_all(pool).await
}

pub async fn create_message(pool: &SqlitePool, input: &CreateMessage) -> Result<Message, sqlx::Error> {
    let id = sqlx::query("INSERT INTO messages (ticket_id, direction, body) VALUES (?, ?, ?)")
        .bind(input.ticket_id)
        .bind(&input.direction)
        .bind(&input.body)
        .execute(pool)
        .await?
        .last_insert_rowid();
    sqlx::query_as("SELECT * FROM messages WHERE id = ?").bind(id).fetch_one(pool).await
}

/// The ticket a message belongs to, if the viewer may see that ticket
/// (`RowNotFound` otherwise): the guard for message-level routes (raw
/// mail, retry, delete).
pub async fn message_ticket(pool: &SqlitePool, viewer: &Viewer, message_id: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT m.ticket_id FROM messages m JOIN tickets t ON t.id = m.ticket_id WHERE m.id = ? AND {}",
        viewer.ticket_visible("t")
    )))
    .bind(message_id)
    .fetch_one(pool)
    .await
}

/// Delete a message and the original mail it came from.
pub async fn delete_message(pool: &SqlitePool, mail_dir: &std::path::Path, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let raw_paths = crate::mail::raw::forget(&mut tx, crate::mail::raw::Deleted::Message(id)).await?;
    sqlx::query("DELETE FROM messages WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    crate::mail::raw::remove_files(mail_dir, &raw_paths).await;
    Ok(())
}

// ---- Stats ----

/// The dashboard's figures; those of an area that is switched off
/// (ADR 97) are zero.
pub async fn stats(pool: &SqlitePool, viewer: &Viewer) -> Result<Stats, sqlx::Error> {
    let companies = sqlx::query_scalar("SELECT COUNT(*) FROM companies").fetch_one(pool).await?;
    let contacts = sqlx::query_scalar("SELECT COUNT(*) FROM contacts").fetch_one(pool).await?;
    let deals = sqlx::query_scalar("SELECT COUNT(*) FROM deals").fetch_one(pool).await?;
    // Grouped by currency: summing across currencies would mix units.
    let open_deal_value: Vec<CurrencyAmount> = sqlx::query_as(
        "SELECT currency, COALESCE(SUM(value_cents), 0) AS cents
         FROM deals WHERE stage NOT IN ('won', 'lost')
         GROUP BY currency ORDER BY currency",
    )
    .fetch_all(pool)
    .await?;
    let tickets_open = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM tickets t WHERE t.status = 'open' AND {}",
        viewer.ticket_visible("t")
    )))
    .fetch_one(pool)
    .await?;
    let tickets_pending = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM tickets t WHERE t.status = 'pending' AND {}",
        viewer.ticket_visible("t")
    )))
    .fetch_one(pool)
    .await?;
    let tickets_closed = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM tickets t WHERE t.status = 'closed' AND {}",
        viewer.ticket_visible("t")
    )))
    .fetch_one(pool)
    .await?;
    let mut stats = Stats { companies, contacts, deals, open_deal_value, tickets_open, tickets_pending, tickets_closed };
    if !tiny_core::features::on("crm.deals") {
        (stats.deals, stats.open_deal_value) = (0, Vec::new());
    }
    if !tiny_core::features::on("crm.tickets") {
        (stats.tickets_open, stats.tickets_pending, stats.tickets_closed) = (0, 0, 0);
    }
    Ok(stats)
}

// ---- Mailboxes ----

/// Mailbox columns for the public [`Mailbox`] type: secrets only as
/// `has_*` flags (the `_enc` columns are ignored by the row mapping).
pub const MAILBOX_SELECT: &str = "SELECT m.*,
        m.imap_password_enc <> '' AS has_imap_password,
        m.smtp_password_enc <> '' AS has_smtp_password,
        m.oauth_client_secret_enc <> '' AS has_oauth_client_secret,
        m.oauth_refresh_token_enc <> '' AS oauth_connected
    FROM mailboxes m";

pub async fn list_mailboxes(pool: &SqlitePool) -> Result<Vec<Mailbox>, sqlx::Error> {
    let mut list: Vec<Mailbox> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{MAILBOX_SELECT} ORDER BY m.name, m.id"))).fetch_all(pool).await?;
    let members: Vec<(i64, i64)> =
        sqlx::query_as("SELECT mailbox_id, user_id FROM mailbox_members ORDER BY user_id").fetch_all(pool).await?;
    let groups: Vec<(i64, i64)> =
        sqlx::query_as("SELECT mailbox_id, group_id FROM mailbox_groups ORDER BY group_id").fetch_all(pool).await?;
    for m in &mut list {
        m.member_ids = members.iter().filter(|(mb, _)| *mb == m.id).map(|(_, u)| *u).collect();
        m.group_ids = groups.iter().filter(|(mb, _)| *mb == m.id).map(|(_, g)| *g).collect();
    }
    Ok(list)
}

/// The mailboxes whose tickets the viewer may see (filter tabs).
pub async fn list_visible_mailboxes(pool: &SqlitePool, viewer: &Viewer) -> Result<Vec<Mailbox>, sqlx::Error> {
    let all = list_mailboxes(pool).await?;
    Ok(match viewer {
        Viewer::All => all,
        Viewer::User { id, groups } => all
            .into_iter()
            .filter(|m| {
                m.visibility != "members"
                    || id.is_some_and(|id| m.member_ids.contains(&id))
                    || m.group_ids.iter().any(|g| groups.contains(g))
            })
            .collect(),
    })
}

pub async fn get_mailbox(pool: &SqlitePool, id: i64) -> Result<Mailbox, sqlx::Error> {
    let mut m: Mailbox = sqlx::query_as(sqlx::AssertSqlSafe(format!("{MAILBOX_SELECT} WHERE m.id = ?"))).bind(id).fetch_one(pool).await?;
    m.member_ids =
        sqlx::query_scalar("SELECT user_id FROM mailbox_members WHERE mailbox_id = ? ORDER BY user_id").bind(id).fetch_all(pool).await?;
    m.group_ids =
        sqlx::query_scalar("SELECT group_id FROM mailbox_groups WHERE mailbox_id = ? ORDER BY group_id").bind(id).fetch_all(pool).await?;
    Ok(m)
}

/// Replace a mailbox's older member list by `group` (the conversion,
/// ADR 37): one transaction, so the mailbox is never open in between.
pub async fn convert_members_to_group(pool: &SqlitePool, mailbox_id: i64, group: i64) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("INSERT OR IGNORE INTO mailbox_groups (mailbox_id, group_id) VALUES (?, ?)")
        .bind(mailbox_id)
        .bind(group)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM mailbox_members WHERE mailbox_id = ?").bind(mailbox_id).execute(&mut *tx).await?;
    tx.commit().await
}

/// The dev mailbox used by "Simulate inbound mail" (created on first use).
pub async fn ensure_dev_mailbox(pool: &SqlitePool) -> Result<Mailbox, sqlx::Error> {
    if let Some(m) =
        sqlx::query_as::<_, Mailbox>(sqlx::AssertSqlSafe(format!("{MAILBOX_SELECT} ORDER BY m.id LIMIT 1"))).fetch_optional(pool).await?
    {
        return Ok(m);
    }
    let id = sqlx::query("INSERT INTO mailboxes (name, address, enabled) VALUES ('Support (dev)', 'support@example.com', 0)")
        .execute(pool)
        .await?
        .last_insert_rowid();
    get_mailbox(pool, id).await
}

/// Path of a message's stored raw mail (empty when there is none).
pub async fn message_raw_path(pool: &SqlitePool, id: i64) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT raw_path FROM messages WHERE id = ?").bind(id).fetch_one(pool).await
}

// ---- Billing details (ADR 40) ----

/// Whose billing details: a company's or a contact's.
#[derive(Debug, Clone, Copy)]
pub enum BillingOwner {
    Company(i64),
    Contact(i64),
}

impl BillingOwner {
    fn column(self) -> (&'static str, i64) {
        match self {
            BillingOwner::Company(id) => ("company_id", id),
            BillingOwner::Contact(id) => ("contact_id", id),
        }
    }
}

/// The billing details; empty when none were saved.
pub async fn get_billing(pool: &SqlitePool, owner: BillingOwner) -> Result<BillingDetails, sqlx::Error> {
    let (col, id) = owner.column();
    let sql = format!("SELECT * FROM billing_details WHERE {col} = ?1");
    Ok(sqlx::query_as::<_, BillingDetails>(sqlx::AssertSqlSafe(sql)).bind(id).fetch_optional(pool).await?.unwrap_or_default())
}

/// Store the billing details (replacing any); empty ones remove the row.
pub async fn save_billing(pool: &SqlitePool, owner: BillingOwner, b: &BillingDetails) -> Result<BillingDetails, sqlx::Error> {
    let (col, id) = owner.column();
    if b.is_empty() {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM billing_details WHERE {col} = ?1"))).bind(id).execute(pool).await?;
        return Ok(BillingDetails::default());
    }
    let sql = format!(
        "INSERT INTO billing_details ({col}, name, street, postcode, city, country, vat_id, invoice_email,
                                      payment_terms_days, buyer_reference)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT({col}) DO UPDATE SET name = excluded.name, street = excluded.street,
             postcode = excluded.postcode, city = excluded.city, country = excluded.country,
             vat_id = excluded.vat_id, invoice_email = excluded.invoice_email,
             payment_terms_days = excluded.payment_terms_days, buyer_reference = excluded.buyer_reference,
             updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(&b.name)
        .bind(&b.street)
        .bind(&b.postcode)
        .bind(&b.city)
        .bind(&b.country)
        .bind(&b.vat_id)
        .bind(&b.invoice_email)
        .bind(b.payment_terms_days)
        .bind(&b.buyer_reference)
        .execute(pool)
        .await?;
    get_billing(pool, owner).await
}
