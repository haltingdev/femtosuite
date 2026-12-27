//! REST API (JSON) mounted under /api/v1.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::consent::{self, ConsentError};
use crate::db;
use crate::i18n::validation_err;
use crate::{require_capability, viewer, AppState, CallerExt};
use tiny_core::error::{AppError, AppResult};
use tiny_core::health::HealthResponse;
use tiny_crm_api::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/stats", get(get_stats))
        .route("/companies", get(list_companies).post(create_company))
        .route("/companies/{id}", get(get_company).put(update_company).delete(delete_company))
        .route("/contacts", get(list_contacts).post(create_contact))
        .route("/contacts/{id}", get(get_contact).put(update_contact).delete(delete_contact))
        .route("/contacts/{id}/tasks", get(list_contact_tasks))
        .route("/companies/{id}/billing", get(get_company_billing).put(save_company_billing))
        .route("/companies/{id}/tags", axum::routing::put(set_company_tags))
        .route("/contacts/{id}/tags", axum::routing::put(set_contact_tags))
        .route("/tickets/{id}/tags", axum::routing::put(set_ticket_tags))
        .route("/deals/{id}/tags", axum::routing::put(set_deal_tags))
        .route("/contacts/{id}/consent", get(list_consent_events).put(set_consent))
        .route("/tags", get(list_tags))
        .route("/tags/{id}", axum::routing::put(rename_tag).delete(delete_tag))
        .route("/tags/{id}/merge", post(merge_tag))
        .route("/ticket-categories", get(list_ticket_categories).post(create_ticket_category))
        .route("/ticket-categories/{id}", axum::routing::put(update_ticket_category))
        .route("/contacts/{id}/billing", get(get_contact_billing).put(save_contact_billing))
        .route("/deals", get(list_deals).post(create_deal))
        .route("/deals/{id}", get(get_deal).put(update_deal).delete(delete_deal))
        .route("/deals/{id}/stage", axum::routing::put(set_deal_stage))
        .route("/deals/{id}/tasks", get(list_deal_tasks))
        .route("/tickets", get(list_tickets).post(create_ticket))
        .route("/tickets/{id}", get(get_ticket).put(update_ticket).delete(delete_ticket))
        .route("/tickets/{id}/status", post(set_ticket_status))
        .route("/tickets/{id}/priority", post(set_ticket_priority))
        .route("/tickets/{id}/category", post(set_ticket_category))
        .route("/tickets/{id}/events", get(list_ticket_events))
        .route("/inbox", get(list_inbox))
        .route("/inbox/bulk/accept", post(accept_inbox_mails))
        .route("/inbox/bulk/dismiss", post(dismiss_inbox_mails))
        .route("/inbox/blocked-senders", get(list_blocked_senders))
        .route("/inbox/blocked-senders/{id}", axum::routing::delete(unblock_sender))
        .route("/inbox/{id}", get(get_inbox_mail))
        .route("/inbox/{id}/accept", post(accept_inbox_mail))
        .route("/inbox/{id}/dismiss", post(dismiss_inbox_mail))
        .route("/inbox/{id}/undo", post(undo_inbox_dismiss))
        .route("/tickets/{id}/messages", get(list_messages).post(create_message))
        .route("/messages/{id}", axum::routing::delete(delete_message))
        .route("/mailboxes", get(list_mailboxes).post(create_mailbox))
        .route("/mailboxes/convert-members", post(convert_members))
        .route("/mailboxes/senders", get(list_senders))
        .route("/mailboxes/{id}/send", post(send_mail).layer(axum::extract::DefaultBodyLimit::max(MAX_SEND_ATTACHMENT_CHARS + 256 * 1024)))
        .route("/mailboxes/{id}", get(get_mailbox).put(update_mailbox).delete(delete_mailbox))
        .route("/mailboxes/{id}/fetch", post(fetch_mailbox))
        .route("/mailboxes/{id}/test", post(test_mailbox))
        .route("/integrations/{id}", get(integration_state))
        .route("/search", get(search))
        .route("/commands", get(commands))
}

/// How one of this app's integrations stands, for tiny-auth's overview.
/// Says nothing about accounts or contacts.
async fn integration_state(State(state): State<AppState>, Path(id): Path<String>) -> AppResult<Json<tiny_core::integrations::SetupState>> {
    let answer = state.integrations.state(&id, &state.pool).await?;
    answer.map(Json).ok_or_else(|| AppError::NotFound(format!("integration {id}")))
}

/// The CRM's part of the suite-wide search (plan search.md): contacts,
/// companies, deals, tickets, ticket messages and waiting inbox mail.
/// Tickets and inbox mail follow their mailbox's visibility (ADR 32), and
/// what is in an area that is switched off isn't found (ADR 97).
pub async fn search_records(
    pool: &sqlx::SqlitePool,
    viewer: &db::Viewer,
    params: &tiny_core::search::SearchParams,
) -> Result<tiny_core::search::SearchResponse, sqlx::Error> {
    let off = |area: &str, kinds: &'static str| if tiny_core::features::on(area) { "''" } else { kinds };
    let filter = format!(
        "s.kind NOT IN ({}, {}) AND CASE WHEN s.kind IN ('ticket', 'ticket_message')
                THEN EXISTS (SELECT 1 FROM tickets t WHERE t.id = s.record_id AND {})
              WHEN s.kind = 'inbox'
                THEN EXISTS (SELECT 1 FROM inbox_mails im WHERE im.id = s.record_id AND {})
              ELSE 1 END",
        off("crm.deals", "'deal'"),
        off("crm.tickets", "'ticket', 'ticket_message', 'inbox'"),
        viewer.ticket_visible("t"),
        viewer.ticket_visible("im")
    );
    let hits = tiny_core::search::search(pool, &params.q, params.limit(), &filter, |kind, id| {
        Some(match kind {
            "contact" => format!("/contacts/{id}"),
            "company" => format!("/companies/{id}"),
            "deal" => format!("/deals/{id}/edit"),
            "ticket" => format!("/tickets/{id}"),
            "inbox" => format!("/inbox/{id}"),
            _ => return None,
        })
    })
    .await?;
    Ok(tiny_core::search::SearchResponse { app: "crm".into(), hits })
}

async fn search(
    State(state): State<AppState>,
    caller: CallerExt,
    Query(params): Query<tiny_core::search::SearchParams>,
) -> AppResult<Json<tiny_core::search::SearchResponse>> {
    Ok(Json(search_records(&state.pool, &viewer(&caller), &params).await?))
}

/// The CRM's slash commands for the search bar (ADR 48).
async fn commands(caller: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let can = |cap: &str| caller.as_ref().is_some_and(|c| c.can(cap));
    let mut specs = vec![
        C::new("contact.new", "/contacts/new").with_title().with_arg("company_id", "crm", "company", false),
        C::new("company.new", "/companies/new").with_title(),
        C::new("deal.new", "/deals/new").with_title().with_arg("contact_id", "crm", "contact", false),
        C::new("ticket.new", "/tickets/new").with_title().with_arg("contact_id", "crm", "contact", false),
        C::go("go.contacts", "/contacts", "nav-contacts"),
        C::go("go.companies", "/companies", "nav-companies"),
        C::go("go.deals", "/deals", "nav-deals"),
        C::go("go.tickets", "/tickets", "nav-tickets"),
    ];
    // Commands name the paths they open, so the areas (ADR 97) are known.
    specs.retain(|c| tiny_core::features::area_of_path("crm", c.path()).is_none_or(|a| tiny_core::features::on(a.id)));
    if can("crm.mailboxes.manage") {
        specs.push(C::go("go.mailboxes", "/mailboxes", "nav-mailboxes"));
    }
    Json(tiny_ui::command_list("crm", &[("en", crate::i18n::CRM_FTL_EN), ("de", crate::i18n::CRM_FTL_DE)], params.lang.as_deref(), specs))
}

// ---- Mailboxes (admin only, ADR 24; secrets are write-only) ----

fn save_err(e: crate::mail::mailboxes::SaveError) -> AppError {
    match e.code() {
        Some(code) => AppError::bad_request_code(code, crate::i18n::tr_en().t(code)),
        None => AppError::Internal(anyhow::anyhow!("saving mailbox: {e:?}")),
    }
}

async fn list_mailboxes(State(state): State<AppState>, caller: CallerExt) -> AppResult<Json<Vec<Mailbox>>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    Ok(Json(db::list_mailboxes(&state.pool).await?))
}

async fn get_mailbox(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Mailbox>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    Ok(Json(db::get_mailbox(&state.pool, id).await?))
}

async fn create_mailbox(State(state): State<AppState>, caller: CallerExt, Json(input): Json<MailboxInput>) -> AppResult<Json<Mailbox>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    input.validate().map_err(validation_err)?;
    crate::mail::check_hosts(&input, state.mail.internal_hosts).await.map_err(validation_err)?;
    let m = crate::mail::mailboxes::create(&state.pool, state.mail.secret_key.as_ref(), &input).await.map_err(save_err)?;
    Ok(Json(m))
}

async fn update_mailbox(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<MailboxInput>,
) -> AppResult<Json<Mailbox>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    db::get_mailbox(&state.pool, id).await?;
    input.validate().map_err(validation_err)?;
    crate::mail::check_hosts(&input, state.mail.internal_hosts).await.map_err(validation_err)?;
    let m = crate::mail::mailboxes::update(&state.pool, state.mail.secret_key.as_ref(), id, &input).await.map_err(save_err)?;
    Ok(Json(m))
}

async fn delete_mailbox(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    db::get_mailbox(&state.pool, id).await?;
    match crate::mail::mailboxes::delete(&state.pool, &state.mail.mail_dir, id).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        Err(e) => match e.code() {
            Some(code) => Err(AppError::bad_request_code(code, crate::i18n::tr_en().t(code))),
            None => Err(AppError::Internal(anyhow::anyhow!("deleting mailbox: {e:?}"))),
        },
    }
}

async fn fetch_mailbox(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<MailboxFetchResult>> {
    use crate::mail::fetch::FetchError;
    require_capability(&caller, "crm.mailboxes.manage")?;
    db::get_mailbox(&state.pool, id).await?;
    match crate::mail::fetch::fetch_mailbox(&state.pool, &state.mail, id).await {
        Ok(r) => Ok(Json(MailboxFetchResult {
            created: r.created,
            appended: r.appended,
            duplicates: r.duplicates,
            dropped: r.dropped,
            queued: r.queued,
            skipped_too_large: r.skipped_too_large,
            failed: r.failed,
            more: r.more,
        })),
        Err(FetchError::TicketsOff) => {
            Err(AppError::bad_request_code("mailbox-tickets-off", crate::i18n::tr_en().t("mailbox-tickets-off")))
        }
        Err(FetchError::Busy) => Err(AppError::bad_request_code("mailbox-fetch-busy", crate::i18n::tr_en().t("mailbox-fetch-busy"))),
        Err(FetchError::NeedsReconnect) => {
            Err(AppError::bad_request_code("mailbox-needs-reconnect", FetchError::NeedsReconnect.to_string()))
        }
        Err(e) => Err(AppError::bad_request_code("mailbox-fetch-failed", e.to_string())),
    }
}

/// Mail for other apps (ADR 43): the stack's apps (stack secret), and
/// admins of the mailboxes.
fn require_sender(caller: &CallerExt) -> AppResult<()> {
    match caller.as_ref().map(|c| &c.0) {
        Some(tiny_auth_client::Caller::Stack) => Ok(()),
        _ => require_capability(caller, "crm.mailboxes.manage"),
    }
}

async fn list_senders(State(state): State<AppState>, caller: CallerExt) -> AppResult<Json<Vec<MailSender>>> {
    require_sender(&caller)?;
    let senders = db::list_mailboxes(&state.pool)
        .await?
        .into_iter()
        .map(|m| MailSender {
            ready: m.enabled && !m.needs_reconnect && !m.smtp_host.trim().is_empty(),
            id: m.id,
            name: m.name,
            address: m.address,
        })
        .collect();
    Ok(Json(senders))
}

async fn send_mail(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SendMail>,
) -> AppResult<Json<SentMail>> {
    use base64::Engine as _;
    require_sender(&caller)?;
    input.validate().map_err(validation_err)?;
    let mailbox = db::get_mailbox(&state.pool, id).await?;
    if !mailbox.enabled {
        return Err(AppError::Conflict("the mailbox is disabled".into()));
    }
    let mut attachments = Vec::with_capacity(input.attachments.len());
    for a in &input.attachments {
        let data = base64::engine::general_purpose::STANDARD
            .decode(a.data_base64.trim())
            .map_err(|_| AppError::bad_request(format!("attachment {:?} is not valid base64", a.filename)))?;
        attachments.push(tiny_mail_core::MailAttachment {
            filename: a.filename.trim().to_string(),
            content_type: a.content_type.clone(),
            data,
        });
    }
    let message_id = tiny_mail_core::thread::new_message_id(0, &mailbox.address);
    let mail = tiny_mail_core::OutgoingMail {
        to: input.to.iter().map(|t| t.trim().to_string()).collect(),
        cc: input.cc.iter().map(|t| t.trim().to_string()).collect(),
        subject: input.subject.trim().to_string(),
        body: input.body.clone(),
        message_id: Some(message_id.clone()),
        attachments,
        ..Default::default()
    };
    let from = mailbox.address.clone();
    match crate::mail::outbox::send_from(&state.pool, &state.mail, &mailbox, mail).await {
        Ok(()) => {
            tracing::info!(target: "audit", log = "audit", event = "mailbox.mail_sent", mailbox_id = id, by = %crate::caller_label(&caller),
                to = %input.to.join(","), subject = %input.subject.trim(), message_id = %message_id);
            Ok(Json(SentMail { message_id, from }))
        }
        // A refused login or a refused mail is the caller's to show, not a
        // server fault.
        Err(e) => Err(AppError::Conflict(e.to_string())),
    }
}

async fn test_mailbox(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<MailboxTestResult>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let m = db::get_mailbox(&state.pool, id).await?;
    let (imap, smtp) = crate::mail::fetch::test_connection(&state.pool, &state.mail, &m).await;
    Ok(Json(MailboxTestResult {
        imap_ok: imap.is_ok(),
        imap_messages: imap.as_ref().ok().copied(),
        imap_error: imap.err(),
        smtp_ok: smtp.is_ok(),
        smtp_error: smtp.err(),
    }))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-crm", draining)
}

async fn get_stats(State(state): State<AppState>, caller: CallerExt) -> AppResult<Json<Stats>> {
    Ok(Json(db::stats(&state.pool, &viewer(&caller)).await?))
}

async fn list_companies(State(state): State<AppState>, Query(params): Query<ListCompaniesParams>) -> AppResult<Json<Vec<Company>>> {
    Ok(Json(db::list_companies_tagged(&state.pool, params.tag.as_deref()).await?))
}

async fn create_company(State(state): State<AppState>, Json(input): Json<CreateCompany>) -> AppResult<Json<Company>> {
    input.validate().map_err(validation_err)?;
    Ok(Json(db::create_company(&state.pool, &input).await?))
}

async fn list_contacts(
    State(state): State<AppState>,
    Query(params): Query<ListContactsParams>,
) -> AppResult<Json<Vec<ContactWithCompany>>> {
    params.validate().map_err(validation_err)?;
    let ids = parse_ids(&params.ids).map_err(validation_err)?;
    let emails = tiny_crm_api::parse_emails(&params.emails).map_err(validation_err)?;
    let contacts = match (ids, params.email.as_deref(), emails) {
        (Some(ids), _, _) => db::list_contacts_by_ids(&state.pool, &ids).await?,
        (None, Some(email), _) => db::find_contacts_by_email(&state.pool, email).await?,
        (None, None, Some(emails)) => db::find_contacts_by_emails(&state.pool, &emails).await?,
        (None, None, None) => db::list_contacts_filtered(&state.pool, params.tag.as_deref(), params.consent.as_deref()).await?,
    };
    Ok(Json(contacts))
}

async fn get_contact(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<ContactWithCompany>> {
    Ok(Json(db::get_contact(&state.pool, id).await?))
}

/// Reverse link: tasks from tiny-projects linked to this contact.
/// Degrades to an empty list when tiny-projects is unreachable.
async fn list_contact_tasks(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<LinkedTask>>> {
    db::get_contact(&state.pool, id).await?; // 404 if the contact doesn't exist
    let tasks = state.projects.for_request(&headers).tasks_for_contact(id).await.unwrap_or_else(|e| {
        tracing::warn!("tiny-projects unreachable, linked tasks unavailable: {e}");
        Vec::new()
    });
    Ok(Json(tasks))
}

/// Reverse link: tasks from tiny-projects linked to this deal.
async fn list_deal_tasks(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Json<Vec<LinkedTask>>> {
    db::get_deal(&state.pool, id).await?; // 404 if the deal doesn't exist
    let tasks = state.projects.for_request(&headers).tasks_for_deal(id).await.unwrap_or_else(|e| {
        tracing::warn!("tiny-projects unreachable, linked tasks unavailable: {e}");
        Vec::new()
    });
    Ok(Json(tasks))
}

async fn create_contact(State(state): State<AppState>, Json(input): Json<CreateContact>) -> AppResult<Json<Contact>> {
    input.validate().map_err(validation_err)?;
    Ok(Json(db::create_contact(&state.pool, &input).await?))
}

async fn list_deals(State(state): State<AppState>, Query(params): Query<ListDealsParams>) -> AppResult<Json<Vec<Deal>>> {
    params.validate().map_err(validation_err)?;
    let ids = parse_ids(&params.ids).map_err(validation_err)?;
    Ok(Json(db::list_deals_where(&state.pool, ids.as_deref(), params.tag.as_deref()).await?))
}

async fn create_deal(State(state): State<AppState>, Json(input): Json<CreateDeal>) -> AppResult<Json<Deal>> {
    input.validate().map_err(validation_err)?;
    Ok(Json(db::create_deal(&state.pool, &input).await?))
}

async fn list_tickets(
    State(state): State<AppState>,
    caller: CallerExt,
    axum::extract::Query(params): axum::extract::Query<ListTicketsParams>,
) -> AppResult<Json<Vec<TicketWithContact>>> {
    params.validate().map_err(validation_err)?;
    let filter = db::TicketFilter {
        status: params.status.as_deref(),
        mailbox: params.mailbox_filter().map_err(validation_err)?,
        priority: params.priority.as_deref(),
        category_id: params.category_id,
        tag: params.tag.as_deref(),
        by_priority: params.sort.as_deref() == Some("priority"),
    };
    Ok(Json(db::list_tickets_where(&state.pool, &viewer(&caller), &filter).await?))
}

async fn get_ticket(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<TicketWithContact>> {
    Ok(Json(db::get_ticket(&state.pool, &viewer(&caller), id).await?))
}

async fn create_ticket(State(state): State<AppState>, caller: CallerExt, Json(input): Json<CreateTicket>) -> AppResult<Json<Ticket>> {
    input.validate().map_err(validation_err)?;
    check_category(&state, input.category_id).await?;
    Ok(Json(db::create_ticket(&state.pool, &input, &crate::author(&caller)).await?))
}

/// A category a ticket may be put into: it exists and is not archived.
async fn check_category(state: &AppState, id: Option<i64>) -> AppResult<()> {
    if db::usable_category(&state.pool, id).await? {
        Ok(())
    } else {
        Err(validation_err(ValidationError::new("category-invalid")))
    }
}

async fn set_ticket_status(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateTicketStatus>,
) -> AppResult<Json<TicketWithContact>> {
    input.validate().map_err(validation_err)?;
    // Make sure the ticket exists first, so we return 404 rather than silently
    // updating zero rows.
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    db::set_ticket_status(&state.pool, id, &input.status, &crate::author(&caller)).await?;
    Ok(Json(db::get_ticket(&state.pool, &viewer(&caller), id).await?))
}

async fn set_ticket_priority(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SetTicketPriority>,
) -> AppResult<Json<TicketWithContact>> {
    input.validate().map_err(validation_err)?;
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    db::set_ticket_priority(&state.pool, id, &input.priority, &crate::author(&caller)).await?;
    Ok(Json(db::get_ticket(&state.pool, &viewer(&caller), id).await?))
}

async fn set_ticket_category(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SetTicketCategory>,
) -> AppResult<Json<TicketWithContact>> {
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    check_category(&state, input.category_id).await?;
    db::set_ticket_category(&state.pool, id, input.category_id, &crate::author(&caller)).await?;
    Ok(Json(db::get_ticket(&state.pool, &viewer(&caller), id).await?))
}

// ---- Triage inbox (plan mail-triage.md) ----

fn decide_err(e: crate::inbox::DecideError) -> AppError {
    use crate::inbox::DecideError;
    match e {
        DecideError::NotWaiting => AppError::Conflict(crate::i18n::tr_en().t("inbox-already-decided")),
        DecideError::Invalid(v) => validation_err(v),
        DecideError::Db(e) => e.into(),
    }
}

async fn list_inbox(State(state): State<AppState>, caller: CallerExt, Query(q): Query<ListInboxParams>) -> AppResult<Json<Vec<InboxMail>>> {
    q.validate().map_err(validation_err)?;
    Ok(Json(crate::inbox::list_for(&state.pool, &viewer(&caller), &q).await?))
}

async fn get_inbox_mail(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<InboxThread>> {
    Ok(Json(crate::inbox::visible_thread(&state.pool, &viewer(&caller), id).await?))
}

async fn accept_inbox_mail(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<AcceptInboxMail>,
) -> AppResult<Json<InboxThread>> {
    let viewer = viewer(&caller);
    crate::inbox::accept(&state.pool, &viewer, id, &input, &crate::author(&caller)).await.map_err(decide_err)?;
    Ok(Json(crate::inbox::visible_thread(&state.pool, &viewer, id).await?))
}

async fn dismiss_inbox_mail(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<DismissInboxMail>,
) -> AppResult<Json<InboxThread>> {
    let viewer = viewer(&caller);
    crate::inbox::dismiss(&state.pool, &viewer, id, &input, &crate::author(&caller)).await.map_err(decide_err)?;
    Ok(Json(crate::inbox::visible_thread(&state.pool, &viewer, id).await?))
}

async fn accept_inbox_mails(
    State(state): State<AppState>,
    caller: CallerExt,
    Json(input): Json<AcceptInboxMails>,
) -> AppResult<Json<InboxBulkResult>> {
    let done = crate::inbox::accept_many(&state.pool, &viewer(&caller), &input, &crate::author(&caller)).await;
    Ok(Json(done.map_err(decide_err)?))
}

async fn dismiss_inbox_mails(
    State(state): State<AppState>,
    caller: CallerExt,
    Json(input): Json<DismissInboxMails>,
) -> AppResult<Json<InboxBulkResult>> {
    let done = crate::inbox::dismiss_many(&state.pool, &viewer(&caller), &input, &crate::author(&caller)).await;
    Ok(Json(done.map_err(decide_err)?))
}

async fn list_blocked_senders(State(state): State<AppState>, caller: CallerExt) -> AppResult<Json<Vec<BlockedSender>>> {
    Ok(Json(crate::inbox::list_blocked(&state.pool, &viewer(&caller)).await?))
}

async fn unblock_sender(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    crate::inbox::unblock(&state.pool, &viewer(&caller), id, &crate::author(&caller)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn undo_inbox_dismiss(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<InboxThread>> {
    let viewer = viewer(&caller);
    crate::inbox::undo_dismiss(&state.pool, &viewer, id, &crate::author(&caller)).await.map_err(decide_err)?;
    Ok(Json(crate::inbox::visible_thread(&state.pool, &viewer, id).await?))
}

async fn list_ticket_events(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<TicketEvent>>> {
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    Ok(Json(db::list_ticket_events(&state.pool, id).await?))
}

// ---- Ticket categories ----

#[derive(serde::Deserialize)]
struct CategoriesQuery {
    #[serde(default)]
    archived: bool,
}

async fn list_ticket_categories(State(state): State<AppState>, Query(q): Query<CategoriesQuery>) -> AppResult<Json<Vec<TicketCategory>>> {
    Ok(Json(db::list_ticket_categories(&state.pool, q.archived).await?))
}

async fn create_ticket_category(
    State(state): State<AppState>,
    caller: CallerExt,
    Json(input): Json<CreateTicketCategory>,
) -> AppResult<Json<TicketCategory>> {
    require_capability(&caller, "crm.settings.manage")?;
    input.validate().map_err(validation_err)?;
    let category = db::create_ticket_category(&state.pool, &input.name)
        .await?
        .ok_or_else(|| AppError::Conflict("a category with this name exists".into()))?;
    tracing::info!(target: "audit", log = "audit", event = "ticket_category.created", id = category.id, name = %category.name, by = %crate::caller_label(&caller));
    Ok(Json(category))
}

async fn update_ticket_category(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateTicketCategory>,
) -> AppResult<Json<TicketCategory>> {
    require_capability(&caller, "crm.settings.manage")?;
    input.validate().map_err(validation_err)?;
    db::get_ticket_category(&state.pool, id).await?;
    let category = db::update_ticket_category(&state.pool, id, &input)
        .await?
        .ok_or_else(|| AppError::Conflict("a category with this name exists".into()))?;
    tracing::info!(target: "audit", log = "audit", event = "ticket_category.updated", id, name = %category.name, archived = category.archived, by = %crate::caller_label(&caller));
    Ok(Json(category))
}

// ---- Tags ----

#[derive(serde::Deserialize)]
struct TagsQuery {
    scope: String,
}

fn scope_of(raw: &str) -> AppResult<db::TagScope> {
    db::TagScope::parse_used(raw).map_err(validation_err)
}

async fn list_tags(State(state): State<AppState>, caller: CallerExt, Query(q): Query<TagsQuery>) -> AppResult<Json<Vec<Tag>>> {
    Ok(Json(db::list_tags(&state.pool, &viewer(&caller), scope_of(&q.scope)?).await?))
}

async fn set_company_tags(State(state): State<AppState>, Path(id): Path<i64>, Json(input): Json<SetTags>) -> AppResult<Json<Company>> {
    let names = input.normalized().map_err(validation_err)?;
    db::get_company(&state.pool, id).await?;
    db::set_record_tags(&state.pool, db::TagScope::Company, id, &names).await?;
    Ok(Json(db::get_company(&state.pool, id).await?))
}

/// Marketing consent changes of a contact, newest first.
async fn list_consent_events(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Vec<ConsentEvent>>> {
    db::get_contact(&state.pool, id).await?;
    Ok(Json(consent::history(&state.pool, id).await?))
}

async fn set_consent(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SetConsent>,
) -> AppResult<Json<ContactWithCompany>> {
    match consent::set_as(&state.pool, id, &input, &caller).await {
        Ok(()) => Ok(Json(db::get_contact(&state.pool, id).await?)),
        Err(ConsentError::Invalid(e)) => Err(validation_err(e)),
        Err(ConsentError::Db(e)) => Err(e.into()),
    }
}

async fn set_contact_tags(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<SetTags>,
) -> AppResult<Json<ContactWithCompany>> {
    let names = input.normalized().map_err(validation_err)?;
    db::get_contact(&state.pool, id).await?;
    db::set_record_tags(&state.pool, db::TagScope::Contact, id, &names).await?;
    Ok(Json(db::get_contact(&state.pool, id).await?))
}

async fn set_ticket_tags(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<SetTags>,
) -> AppResult<Json<TicketWithContact>> {
    let names = input.normalized().map_err(validation_err)?;
    let viewer = viewer(&caller);
    db::get_ticket(&state.pool, &viewer, id).await?;
    db::set_record_tags(&state.pool, db::TagScope::Ticket, id, &names).await?;
    Ok(Json(db::get_ticket(&state.pool, &viewer, id).await?))
}

async fn set_deal_tags(State(state): State<AppState>, Path(id): Path<i64>, Json(input): Json<SetTags>) -> AppResult<Json<Deal>> {
    let names = input.normalized().map_err(validation_err)?;
    db::get_deal(&state.pool, id).await?;
    db::set_record_tags(&state.pool, db::TagScope::Deal, id, &names).await?;
    Ok(Json(db::get_deal(&state.pool, id).await?))
}

async fn rename_tag(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<RenameTag>,
) -> AppResult<Json<Tag>> {
    require_capability(&caller, "crm.settings.manage")?;
    let name = input.normalized().map_err(validation_err)?;
    let old = db::get_tag(&state.pool, &viewer(&caller), id).await?;
    let tag = db::rename_tag(&state.pool, id, &name)
        .await?
        .ok_or_else(|| AppError::Conflict("a tag with this name exists: merge instead".into()))?;
    tracing::info!(target: "audit", log = "audit", event = "tag.renamed", id, scope = %tag.scope, from = %old.name, to = %tag.name, by = %crate::caller_label(&caller));
    Ok(Json(tag))
}

async fn merge_tag(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<MergeTag>,
) -> AppResult<StatusCode> {
    require_capability(&caller, "crm.settings.manage")?;
    let from = db::get_tag(&state.pool, &viewer(&caller), id).await?;
    let into = db::get_tag(&state.pool, &viewer(&caller), input.into).await?;
    if from.id == into.id || from.scope != into.scope {
        return Err(validation_err(ValidationError::new("tag-merge-invalid")));
    }
    db::merge_tag(&state.pool, &from, &into).await?;
    tracing::info!(target: "audit", log = "audit", event = "tag.merged", from = %from.name, into = %into.name, scope = %from.scope, by = %crate::caller_label(&caller));
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_tag(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_capability(&caller, "crm.settings.manage")?;
    let tag = db::get_tag(&state.pool, &viewer(&caller), id).await?;
    db::delete_tag(&state.pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "tag.deleted", name = %tag.name, scope = %tag.scope, by = %crate::caller_label(&caller));
    Ok(StatusCode::NO_CONTENT)
}

async fn list_messages(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<Message>>> {
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    Ok(Json(db::list_messages(&state.pool, id).await?))
}

async fn create_message(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<CreateMessage>,
) -> AppResult<Json<Message>> {
    let mut input = input;
    input.ticket_id = id; // path wins over body
    input.validate().map_err(validation_err)?;
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    // Outbound on a mailbox ticket: queued and sent as mail (step 4).
    let author = crate::mail::outbox::Author::from_caller(caller.as_ref().map(|c| &c.0));
    Ok(Json(crate::mail::outbox::post_message(&state.pool, &state.mail, &input, &author).await?))
}

// ---- Update / Delete ----

async fn get_company(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Company>> {
    Ok(Json(db::get_company(&state.pool, id).await?))
}

async fn update_company(State(state): State<AppState>, Path(id): Path<i64>, Json(input): Json<UpdateCompany>) -> AppResult<Json<Company>> {
    input.validate().map_err(validation_err)?;
    db::get_company(&state.pool, id).await?;
    check_primary_contact(&state, id, input.primary_contact_id).await?;
    Ok(Json(db::update_company(&state.pool, id, &input).await?))
}

/// The primary contact must be one of the company's contacts.
pub(crate) async fn check_primary_contact(state: &AppState, company_id: i64, contact_id: Option<i64>) -> AppResult<()> {
    match contact_id {
        Some(c) if !db::contact_in_company(&state.pool, c, company_id).await? => {
            Err(validation_err(ValidationError::new("primary-contact-invalid")))
        }
        _ => Ok(()),
    }
}

// ---- Billing details (ADR 40) ----

async fn get_company_billing(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<BillingDetails>> {
    db::get_company(&state.pool, id).await?;
    Ok(Json(db::get_billing(&state.pool, db::BillingOwner::Company(id)).await?))
}

async fn save_company_billing(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<BillingDetails>,
) -> AppResult<Json<BillingDetails>> {
    db::get_company(&state.pool, id).await?;
    let input = input.normalized();
    input.validate().map_err(validation_err)?;
    Ok(Json(db::save_billing(&state.pool, db::BillingOwner::Company(id), &input).await?))
}

async fn get_contact_billing(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<BillingDetails>> {
    db::get_contact(&state.pool, id).await?;
    Ok(Json(db::get_billing(&state.pool, db::BillingOwner::Contact(id)).await?))
}

async fn save_contact_billing(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<BillingDetails>,
) -> AppResult<Json<BillingDetails>> {
    db::get_contact(&state.pool, id).await?;
    let input = input.normalized();
    input.validate().map_err(validation_err)?;
    Ok(Json(db::save_billing(&state.pool, db::BillingOwner::Contact(id), &input).await?))
}

async fn delete_company(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    db::get_company(&state.pool, id).await?;
    db::delete_company(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_contact(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<UpdateContact>,
) -> AppResult<Json<ContactWithCompany>> {
    input.validate().map_err(validation_err)?;
    db::get_contact(&state.pool, id).await?;
    db::update_contact(&state.pool, id, &input).await?;
    Ok(Json(db::get_contact(&state.pool, id).await?))
}

async fn delete_contact(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    db::get_contact(&state.pool, id).await?;
    db::delete_contact(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_deal(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<Json<Deal>> {
    Ok(Json(db::get_deal(&state.pool, id).await?))
}

async fn update_deal(State(state): State<AppState>, Path(id): Path<i64>, Json(input): Json<UpdateDeal>) -> AppResult<Json<Deal>> {
    input.validate().map_err(validation_err)?;
    db::get_deal(&state.pool, id).await?;
    Ok(Json(db::update_deal(&state.pool, id, &input).await?))
}

async fn set_deal_stage(State(state): State<AppState>, Path(id): Path<i64>, Json(input): Json<SetDealStage>) -> AppResult<Json<Deal>> {
    input.validate().map_err(validation_err)?;
    Ok(Json(db::set_deal_stage(&state.pool, id, &input).await?))
}

async fn delete_deal(State(state): State<AppState>, Path(id): Path<i64>) -> AppResult<StatusCode> {
    db::get_deal(&state.pool, id).await?;
    db::delete_deal(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_ticket(
    State(state): State<AppState>,
    caller: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateTicket>,
) -> AppResult<Json<TicketWithContact>> {
    input.validate().map_err(validation_err)?;
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    db::update_ticket(&state.pool, id, &input).await?;
    Ok(Json(db::get_ticket(&state.pool, &viewer(&caller), id).await?))
}

async fn delete_ticket(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    db::get_ticket(&state.pool, &viewer(&caller), id).await?;
    db::delete_ticket(&state.pool, &state.mail.mail_dir, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_message(State(state): State<AppState>, caller: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    // 404 if the message doesn't exist or its ticket is hidden.
    let exists = match db::message_ticket(&state.pool, &viewer(&caller), id).await {
        Ok(ticket_id) => Some(ticket_id),
        Err(sqlx::Error::RowNotFound) => None,
        Err(e) => return Err(e.into()),
    };
    if exists.is_none() {
        return Err(AppError::NotFound("message not found".to_string()));
    }
    db::delete_message(&state.pool, &state.mail.mail_dir, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Turn the older per-user mailbox member lists into tiny-auth groups,
/// as the calling admin (their session token is forwarded; ADR 37).
async fn convert_members(
    State(state): State<AppState>,
    caller: CallerExt,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Vec<crate::mail::mailboxes::Converted>>> {
    require_capability(&caller, "crm.mailboxes.manage")?;
    let token = tiny_core::web::bearer_token(&headers);
    use crate::mail::mailboxes::{convert_members_to_groups, ConvertError};
    match convert_members_to_groups(&state.pool, &state.auth, token.as_deref(), &crate::caller_label(&caller)).await {
        Ok(done) => Ok(Json(done)),
        Err(ConvertError::NotAdmin | ConvertError::NoAuth) => Err(AppError::Forbidden("only admins can create groups".into())),
        Err(ConvertError::Db(e)) => Err(e.into()),
        Err(ConvertError::Auth(e)) => Err(AppError::Internal(anyhow::anyhow!("tiny-auth: {e}"))),
    }
}
