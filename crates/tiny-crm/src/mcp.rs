//! MCP server (Model Context Protocol) exposing the CRM as tools for AI
//! assistants. Mounted at `/mcp` with the streamable HTTP transport,
//! so any MCP client (Claude, Cursor, custom agents, ...) can use it.

use axum::http::request::Parts;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use sqlx::SqlitePool;
use tiny_auth_client::Caller;

use crate::db;
use crate::projects::ProjectsLink;
use tiny_crm_api::*;

/// Which tickets the MCP caller may see: the stack auth middleware put
/// the `Caller` on the HTTP request (ADR 24); none = fail closed.
fn viewer(parts: &Parts) -> db::Viewer {
    db::Viewer::from_caller(parts.extensions.get::<Caller>())
}

/// Who is acting: the signed-in user, else "mcp".
fn author(parts: &Parts) -> crate::mail::outbox::Author {
    match parts.extensions.get::<Caller>() {
        Some(c @ Caller::User(_)) => crate::mail::outbox::Author::from_caller(Some(c)),
        _ => crate::mail::outbox::Author::named("mcp"),
    }
}

#[derive(Clone)]

pub struct CrmMcp {
    pool: SqlitePool,
    projects: ProjectsLink,
    mail: crate::mail::MailSettings,
}

#[tool_router]
impl CrmMcp {
    pub fn new(pool: SqlitePool, projects: ProjectsLink, mail: crate::mail::MailSettings) -> Self {
        Self { pool, projects, mail }
    }

    #[tool(description = "List all contacts in the tiny CRM, including their company names")]
    async fn list_contacts(&self) -> Result<Json<Vec<ContactWithCompany>>, ErrorData> {
        Ok(Json(db::list_contacts(&self.pool).await.map_err(map_err)?))
    }

    #[tool(description = "Create a new contact in the tiny CRM")]
    async fn create_contact(&self, Parameters(input): Parameters<CreateContact>) -> Result<Json<Contact>, ErrorData> {
        input.validate().map_err(invalid)?;
        Ok(Json(db::create_contact(&self.pool, &input).await.map_err(map_err)?))
    }

    #[tool(description = "List all companies in the tiny CRM")]
    async fn list_companies(&self) -> Result<Json<Vec<Company>>, ErrorData> {
        Ok(Json(db::list_companies(&self.pool).await.map_err(map_err)?))
    }

    #[tool(description = "Create a new company in the tiny CRM")]
    async fn create_company(&self, Parameters(input): Parameters<CreateCompany>) -> Result<Json<Company>, ErrorData> {
        input.validate().map_err(invalid)?;
        Ok(Json(db::create_company(&self.pool, &input).await.map_err(map_err)?))
    }

    #[tool(description = "List deals (sales opportunities) with their pipeline stage and tags, optionally filtered by tag")]
    async fn list_deals(&self, Parameters(params): Parameters<ListDealsParams>) -> Result<Json<Vec<Deal>>, ErrorData> {
        let ids = parse_ids(&params.ids).map_err(invalid)?;
        Ok(Json(db::list_deals_where(&self.pool, ids.as_deref(), params.tag.as_deref()).await.map_err(map_err)?))
    }

    #[tool(
        description = "Create a new deal. Stage must be one of: lead, qualified, proposal, won, lost. Currency is an ISO 4217 code (e.g. EUR, USD); defaults to the server's TINY_DEFAULT_CURRENCY (EUR) when omitted"
    )]
    async fn create_deal(&self, Parameters(input): Parameters<CreateDeal>) -> Result<Json<Deal>, ErrorData> {
        input.validate().map_err(invalid)?;
        Ok(Json(db::create_deal(&self.pool, &input).await.map_err(map_err)?))
    }

    #[tool(
        description = "List support tickets, optionally filtered by status (open, pending, closed), mailbox, priority (low, normal, high, urgent), category_id or tag; sort \"newest\" (default) or \"priority\" (urgent first)"
    )]
    async fn list_tickets(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<ListTicketsParams>,
    ) -> Result<Json<Vec<TicketWithContact>>, ErrorData> {
        params.validate().map_err(invalid)?;
        let filter = db::TicketFilter {
            status: params.status.as_deref(),
            mailbox: params.mailbox_filter().map_err(invalid)?,
            priority: params.priority.as_deref(),
            category_id: params.category_id,
            tag: params.tag.as_deref(),
            by_priority: params.sort.as_deref() == Some("priority"),
        };
        Ok(Json(db::list_tickets_where(&self.pool, &viewer(&parts), &filter).await.map_err(map_err)?))
    }

    #[tool(
        description = "Read a support ticket together with its full message thread and its change history (who set status, category and priority)"
    )]
    async fn read_ticket(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<TicketIdParam>,
    ) -> Result<Json<TicketThread>, ErrorData> {
        let ticket = db::get_ticket(&self.pool, &viewer(&parts), params.ticket_id).await.map_err(map_err)?;
        let messages = db::list_messages(&self.pool, params.ticket_id).await.map_err(map_err)?;
        let events = db::list_ticket_events(&self.pool, params.ticket_id).await.map_err(map_err)?;
        Ok(Json(TicketThread { ticket, messages, events }))
    }

    #[tool(
        description = "Create a new support ticket, optionally linked to a contact, with an optional priority (low, normal, high, urgent) and category_id (see list_ticket_categories)"
    )]
    async fn create_ticket(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(input): Parameters<CreateTicket>,
    ) -> Result<Json<Ticket>, ErrorData> {
        input.validate().map_err(invalid)?;
        self.check_category(input.category_id).await?;
        Ok(Json(db::create_ticket(&self.pool, &input, &author(&parts)).await.map_err(map_err)?))
    }

    #[tool(description = "List the ticket categories a ticket can be put into (id, name), in their order")]
    async fn list_ticket_categories(&self) -> Result<Json<Vec<TicketCategory>>, ErrorData> {
        Ok(Json(db::list_ticket_categories(&self.pool, false).await.map_err(map_err)?))
    }

    #[tool(
        description = "List mail in the triage inbox of shared mailboxes: new mail that waits for someone to decide whether it is a ticket. Default status waiting (oldest first); accepted or dismissed show recent decisions"
    )]
    async fn list_inbox(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<ListInboxParams>,
    ) -> Result<Json<Vec<InboxMail>>, ErrorData> {
        params.validate().map_err(invalid)?;
        Ok(Json(crate::inbox::list_for(&self.pool, &viewer(&parts), &params).await.map_err(map_err)?))
    }

    #[tool(description = "Read a triage inbox mail with its follow-ups (replies or further mail from the same sender that joined it)")]
    async fn read_inbox_mail(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<InboxIdParam>,
    ) -> Result<Json<InboxThread>, ErrorData> {
        Ok(Json(crate::inbox::visible_thread(&self.pool, &viewer(&parts), params.inbox_id).await.map_err(map_err)?))
    }

    #[tool(
        description = "Decide that a triage inbox mail is a ticket: open a new ticket (optional category_id and priority) or add it to an existing ticket_id. contact: create, link (with contact_id) or none; empty links a known sender, else follows the mailbox setting"
    )]
    async fn accept_inbox_mail(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<AcceptInboxMailParams>,
    ) -> Result<Json<InboxThread>, ErrorData> {
        let viewer = viewer(&parts);
        crate::inbox::accept(&self.pool, &viewer, params.inbox_id, &params.decision, &author(&parts)).await.map_err(decide_err)?;
        Ok(Json(crate::inbox::visible_thread(&self.pool, &viewer, params.inbox_id).await.map_err(map_err)?))
    }

    #[tool(
        description = "Decide that a triage inbox mail is not a ticket. reason: marketing, newsletter, spam or other. contact: create to keep the sender as a contact anyway, else none. block_sender: true also dismisses this sender's future mail to this mailbox (see list_blocked_senders)"
    )]
    async fn dismiss_inbox_mail(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<DismissInboxMailParams>,
    ) -> Result<Json<InboxThread>, ErrorData> {
        let viewer = viewer(&parts);
        crate::inbox::dismiss(&self.pool, &viewer, params.inbox_id, &params.decision, &author(&parts)).await.map_err(decide_err)?;
        Ok(Json(crate::inbox::visible_thread(&self.pool, &viewer, params.inbox_id).await.map_err(map_err)?))
    }

    #[tool(
        description = "Open a new ticket for each of several waiting triage inbox mails (ids), with an optional category_id and priority. Mail that is already decided is skipped"
    )]
    async fn accept_inbox_mails(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(input): Parameters<AcceptInboxMails>,
    ) -> Result<Json<InboxBulkResult>, ErrorData> {
        Ok(Json(crate::inbox::accept_many(&self.pool, &viewer(&parts), &input, &author(&parts)).await.map_err(decide_err)?))
    }

    #[tool(
        description = "Decide that several waiting triage inbox mails (ids) are not tickets, for one reason: marketing, newsletter, spam or other. block_sender: true also dismisses their senders' future mail. Mail that is already decided is skipped"
    )]
    async fn dismiss_inbox_mails(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(input): Parameters<DismissInboxMails>,
    ) -> Result<Json<InboxBulkResult>, ErrorData> {
        Ok(Json(crate::inbox::dismiss_many(&self.pool, &viewer(&parts), &input, &author(&parts)).await.map_err(decide_err)?))
    }

    #[tool(description = "List blocked senders: their mail to the named mailbox is dismissed on arrival")]
    async fn list_blocked_senders(&self, Extension(parts): Extension<Parts>) -> Result<Json<Vec<BlockedSender>>, ErrorData> {
        Ok(Json(crate::inbox::list_blocked(&self.pool, &viewer(&parts)).await.map_err(map_err)?))
    }

    #[tool(
        description = "Let a blocked sender's mail through again (blocked_sender_id from list_blocked_senders). Returns the senders still blocked"
    )]
    async fn unblock_sender(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<BlockedSenderIdParam>,
    ) -> Result<Json<Vec<BlockedSender>>, ErrorData> {
        let viewer = viewer(&parts);
        crate::inbox::unblock(&self.pool, &viewer, params.blocked_sender_id, &author(&parts)).await.map_err(map_err)?;
        Ok(Json(crate::inbox::list_blocked(&self.pool, &viewer).await.map_err(map_err)?))
    }

    #[tool(description = "Set a ticket's priority to low, normal, high or urgent")]
    async fn set_ticket_priority(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<SetTicketPriorityParams>,
    ) -> Result<Json<TicketWithContact>, ErrorData> {
        params.validate().map_err(invalid)?;
        let viewer = viewer(&parts);
        db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?;
        db::set_ticket_priority(&self.pool, params.ticket_id, &params.priority, &author(&parts)).await.map_err(map_err)?;
        Ok(Json(db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?))
    }

    #[tool(description = "Put a ticket into a category (an id from list_ticket_categories), or clear it with null")]
    async fn set_ticket_category(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<SetTicketCategoryParams>,
    ) -> Result<Json<TicketWithContact>, ErrorData> {
        let viewer = viewer(&parts);
        db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?;
        self.check_category(params.category_id).await?;
        db::set_ticket_category(&self.pool, params.ticket_id, params.category_id, &author(&parts)).await.map_err(map_err)?;
        Ok(Json(db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?))
    }

    #[tool(
        description = "List the tags in use for one kind of record (scope \"company\", \"contact\", \"ticket\" or \"deal\"), with how many records carry each"
    )]
    async fn list_tags(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<ListTagsParams>,
    ) -> Result<Json<Vec<Tag>>, ErrorData> {
        let scope = db::TagScope::parse_used(&params.scope).map_err(invalid)?;
        Ok(Json(db::list_tags(&self.pool, &viewer(&parts), scope).await.map_err(map_err)?))
    }

    #[tool(
        description = "Replace a company's tags (e.g. its type: school, public authority, business). Unknown tag names are created; matching ignores case"
    )]
    async fn set_company_tags(&self, Parameters(params): Parameters<SetCompanyTagsParams>) -> Result<Json<Company>, ErrorData> {
        let names = normalize_tags(&params.tags).map_err(invalid)?;
        db::get_company(&self.pool, params.company_id).await.map_err(map_err)?;
        db::set_record_tags(&self.pool, db::TagScope::Company, params.company_id, &names).await.map_err(map_err)?;
        Ok(Json(db::get_company(&self.pool, params.company_id).await.map_err(map_err)?))
    }

    #[tool(description = "Replace a contact's tags. Unknown tag names are created; matching ignores case")]
    async fn set_contact_tags(&self, Parameters(params): Parameters<SetContactTagsParams>) -> Result<Json<ContactWithCompany>, ErrorData> {
        let names = normalize_tags(&params.tags).map_err(invalid)?;
        db::get_contact(&self.pool, params.contact_id).await.map_err(map_err)?;
        db::set_record_tags(&self.pool, db::TagScope::Contact, params.contact_id, &names).await.map_err(map_err)?;
        Ok(Json(db::get_contact(&self.pool, params.contact_id).await.map_err(map_err)?))
    }

    #[tool(description = "Replace a ticket's tags. Unknown tag names are created; matching ignores case")]
    async fn set_ticket_tags(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<SetTicketTagsParams>,
    ) -> Result<Json<TicketWithContact>, ErrorData> {
        let names = normalize_tags(&params.tags).map_err(invalid)?;
        let viewer = viewer(&parts);
        db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?;
        db::set_record_tags(&self.pool, db::TagScope::Ticket, params.ticket_id, &names).await.map_err(map_err)?;
        Ok(Json(db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?))
    }

    #[tool(description = "Replace a deal's tags. Unknown tag names are created; matching ignores case")]
    async fn set_deal_tags(&self, Parameters(params): Parameters<SetDealTagsParams>) -> Result<Json<Deal>, ErrorData> {
        let names = normalize_tags(&params.tags).map_err(invalid)?;
        db::get_deal(&self.pool, params.deal_id).await.map_err(map_err)?;
        db::set_record_tags(&self.pool, db::TagScope::Deal, params.deal_id, &names).await.map_err(map_err)?;
        Ok(Json(db::get_deal(&self.pool, params.deal_id).await.map_err(map_err)?))
    }

    #[tool(
        description = "Add a message to a ticket's thread. Direction is 'inbound' when the customer wrote in, 'outbound' for your reply. On a ticket that came in by email, an outbound message is sent to the requester as an email from the ticket's mailbox"
    )]
    async fn add_message(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(input): Parameters<CreateMessage>,
    ) -> Result<Json<Message>, ErrorData> {
        input.validate().map_err(invalid)?;
        // Make sure the ticket exists (and is visible) for a proper error.
        db::get_ticket(&self.pool, &viewer(&parts), input.ticket_id).await.map_err(map_err)?;
        let author = author(&parts);
        Ok(Json(crate::mail::outbox::post_message(&self.pool, &self.mail, &input, &author).await.map_err(map_err)?))
    }

    #[tool(description = "Set a ticket's status to open, pending or closed")]
    async fn set_ticket_status(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(params): Parameters<SetTicketStatusParams>,
    ) -> Result<Json<TicketWithContact>, ErrorData> {
        params.validate().map_err(invalid)?;
        let viewer = viewer(&parts);
        db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?;
        db::set_ticket_status(&self.pool, params.ticket_id, &params.status, &author(&parts)).await.map_err(map_err)?;
        Ok(Json(db::get_ticket(&self.pool, &viewer, params.ticket_id).await.map_err(map_err)?))
    }

    #[tool(description = "Get an overview of the tiny CRM: counts of companies, contacts, deals and tickets")]
    async fn stats(&self, Extension(parts): Extension<Parts>) -> Result<Json<Stats>, ErrorData> {
        Ok(Json(db::stats(&self.pool, &viewer(&parts)).await.map_err(map_err)?))
    }

    #[tool(
        description = "List tasks from tiny-projects linked to a CRM contact or deal (reverse link). Provide exactly one of contact_id or deal_id"
    )]
    async fn list_linked_tasks(
        &self,
        Parameters(params): Parameters<LinkedTasksParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Vec<LinkedTask>>, ErrorData> {
        let projects = self.projects.for_request(&parts.headers);
        params.validate().map_err(invalid)?;
        if params.deal_id.is_some() && !tiny_core::features::on("crm.deals") {
            return Err(ErrorData::invalid_params("deals are switched off", None));
        }
        // Degrade to an empty list (with a logged warning) when
        // tiny-projects is unreachable, like the web UI does.
        let tasks = match (params.contact_id, params.deal_id) {
            (Some(id), None) => projects.tasks_for_contact(id).await,
            (None, Some(id)) => projects.tasks_for_deal(id).await,
            _ => Ok(Vec::new()), // unreachable after validate()
        }
        .unwrap_or_else(|e| {
            tracing::warn!("tiny-projects unreachable, linked tasks unavailable: {e}");
            Vec::new()
        });
        Ok(Json(tasks))
    }
}

/// The tools of the areas that can be switched off (ADR 97).
const AREA_TOOLS: &[(&str, &[&str])] = &[
    ("crm.deals", &["list_deals", "create_deal", "set_deal_tags"]),
    (
        "crm.tickets",
        &[
            "list_tickets",
            "read_ticket",
            "create_ticket",
            "list_ticket_categories",
            "list_inbox",
            "read_inbox_mail",
            "accept_inbox_mail",
            "accept_inbox_mails",
            "dismiss_inbox_mail",
            "dismiss_inbox_mails",
            "list_blocked_senders",
            "unblock_sender",
            "set_ticket_priority",
            "set_ticket_category",
            "set_ticket_tags",
            "set_ticket_status",
            "add_message",
        ],
    ),
];

impl CrmMcp {
    /// The tools of what the org uses: the others aren't listed, and
    /// calling them says that there is no such tool.
    fn used_tools() -> ToolRouter<Self> {
        let mut tools = Self::tool_router();
        for (_, names) in AREA_TOOLS.iter().filter(|(area, _)| !tiny_core::features::on(area)) {
            names.iter().for_each(|name| tools.remove_route(name));
        }
        tools
    }
}

fn instructions() -> String {
    let (deals, tickets) = (tiny_core::features::on("crm.deals"), tiny_core::features::on("crm.tickets"));
    let mut text = String::from("Tiny CRM: contacts and companies");
    text.push_str(match (deals, tickets) {
        (true, true) => ", deals, and support tickets with message threads",
        (true, false) => ", and deals",
        (false, true) => ", and support tickets with message threads",
        (false, false) => "",
    });
    text.push_str(". Use list_* tools to read and create_* tools to add records.");
    if tickets {
        text.push_str(
            " Use add_message to reply to customers, and set_ticket_status, set_ticket_priority and set_ticket_category to triage tickets.",
        );
    }
    text.push_str(" Records carry tags: the set_*_tags tools replace them, and list_tags shows those in use.");
    text
}

#[tool_handler(router = Self::used_tools())]
impl ServerHandler for CrmMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("tiny-crm", env!("CARGO_PKG_VERSION")))
            .with_instructions(instructions())
    }
}

impl CrmMcp {
    async fn check_category(&self, id: Option<i64>) -> Result<(), ErrorData> {
        if db::usable_category(&self.pool, id).await.map_err(map_err)? {
            Ok(())
        } else {
            Err(invalid(ValidationError::new("category-invalid")))
        }
    }
}

fn invalid(e: tiny_crm_api::ValidationError) -> ErrorData {
    // MCP is machine-facing: always render the error in English.
    ErrorData::invalid_params(crate::i18n::tr_en().t_code(e.code, &e.args), None)
}

fn decide_err(e: crate::inbox::DecideError) -> ErrorData {
    use crate::inbox::DecideError;
    match e {
        DecideError::NotWaiting => ErrorData::invalid_params(crate::i18n::tr_en().t("inbox-already-decided"), None),
        DecideError::Invalid(v) => invalid(v),
        DecideError::Db(e) => map_err(e),
    }
}

fn map_err(e: sqlx::Error) -> ErrorData {
    match e {
        sqlx::Error::RowNotFound => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}
