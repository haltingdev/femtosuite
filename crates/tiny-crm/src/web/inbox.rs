//! Web UI: the triage inbox (plan mail-triage.md). New mail from
//! mailboxes with triage on waits here; someone decides "ticket" or
//! "not a ticket" and what happens to the sender.

use super::*;
use crate::inbox::{self, DecideError};

/// The mailboxes whose inbox the caller sees.
async fn inbox_mailboxes(state: &AppState, caller: &crate::CallerExt) -> AppResult<Vec<Mailbox>> {
    Ok(inbox::triage_mailboxes(&state.pool, &crate::viewer(caller)).await?)
}

/// The conversation, if the caller may see its mailbox (else 404).
async fn visible_thread(state: &AppState, caller: &crate::CallerExt, id: i64) -> AppResult<InboxThread> {
    Ok(inbox::visible_thread(&state.pool, &crate::viewer(caller), id).await?)
}

pub(super) struct InboxRowView {
    pub(super) id: i64,
    pub(super) sender: String,
    pub(super) sender_email: String,
    pub(super) known_contact: String,
    pub(super) subject: String,
    pub(super) follow_ups: i64,
    pub(super) mailbox: String,
    pub(super) received_at: String,
    /// Decided rows: what was decided, by whom.
    pub(super) decision: String,
    pub(super) decided_by: String,
    pub(super) ticket_id: i64,
    pub(super) can_undo: bool,
}

fn sender_of(m: &InboxMail) -> String {
    if m.requester_name.trim().is_empty() {
        m.requester_email.clone()
    } else {
        m.requester_name.clone()
    }
}

fn subject_of(m: &InboxMail, tr: &Tr) -> String {
    if m.subject.trim().is_empty() {
        tr.t("ticket-no-subject")
    } else {
        m.subject.clone()
    }
}

fn decision_label(m: &InboxMail, tr: &Tr) -> String {
    match m.status.as_str() {
        "accepted" if m.joined_existing => tr.t_var("inbox-decision-joined", "id", m.ticket_id.unwrap_or(0)),
        "accepted" => tr.t_var("inbox-decision-ticket", "id", m.ticket_id.unwrap_or(0)),
        "dismissed" => tr.t_var("inbox-decision-dismissed", "reason", tr.t_enum("inbox-reason", &m.dismiss_reason)),
        _ => String::new(),
    }
}

/// Who decided; for a mail dismissed on arrival, why.
fn decided_by(m: &InboxMail, tr: &Tr) -> String {
    if m.by_rule {
        tr.t("inbox-decided-by-rule")
    } else {
        m.decided_by_label.clone()
    }
}

/// One line of the "Blocked senders" view.
pub(super) struct BlockedRowView {
    pub(super) id: i64,
    pub(super) email: String,
    pub(super) mailbox: String,
    pub(super) reason: String,
    pub(super) by: String,
    pub(super) since: String,
}

impl InboxRowView {
    fn from_mail(m: InboxMail, fmt: &Fmt, tr: &Tr) -> Self {
        Self {
            id: m.id,
            sender: sender_of(&m),
            sender_email: m.requester_email.clone(),
            known_contact: m.known_contact_name.clone().unwrap_or_default(),
            subject: subject_of(&m, tr),
            follow_ups: m.follow_ups,
            mailbox: m.mailbox_name.clone().unwrap_or_default(),
            received_at: fmt.datetime(&m.received_at),
            decision: decision_label(&m, tr),
            decided_by: decided_by(&m, tr),
            ticket_id: m.ticket_id.unwrap_or(0),
            can_undo: m.status == "dismissed" && m.stripped_at.is_none(),
        }
    }
}

#[derive(Template)]
#[template(path = "inbox.html")]
pub(super) struct InboxTemplate {
    pub(super) tr: Tr,
    pub(super) rows: Vec<InboxRowView>,
    /// The "Blocked senders" view's rows.
    pub(super) blocked: Vec<BlockedRowView>,
    /// `waiting`, `decided` or `blocked`.
    pub(super) view: String,
    /// What a bulk decision just did.
    pub(super) notice: String,
    pub(super) error: String,
    pub(super) mailbox_tabs: Vec<FilterTab>,
    pub(super) mailbox_filter: String,
    pub(super) reasons: Vec<SelectOption>,
    pub(super) has_mailboxes: bool,
    /// Where row forms come back to.
    pub(super) here: String,
}

#[derive(Deserialize)]
pub(super) struct InboxQuery {
    #[serde(default)]
    mailbox: Option<String>,
    #[serde(default)]
    view: Option<String>,
    /// After a bulk decision: `accepted`, `dismissed` or `none` (nothing
    /// was picked), how many mails, and how many were skipped.
    #[serde(default)]
    done: Option<String>,
    #[serde(default)]
    n: Option<usize>,
    #[serde(default)]
    skipped: Option<usize>,
}

/// The line above the list after a bulk decision: (notice, error).
fn bulk_notice(q: &InboxQuery, tr: &Tr) -> (String, String) {
    let key = match q.done.as_deref() {
        Some("accepted") => "inbox-bulk-accepted",
        Some("dismissed") => "inbox-bulk-dismissed",
        Some("none") => return (String::new(), tr.t("inbox-bulk-none")),
        _ => return (String::new(), String::new()),
    };
    let mut notice = tr.t_var(key, "count", q.n.unwrap_or(0) as i64);
    if let Some(skipped) = q.skipped.filter(|s| *s > 0) {
        notice.push(' ');
        notice.push_str(&tr.t_var("inbox-bulk-skipped", "count", skipped as i64));
    }
    (notice, String::new())
}

fn reason_options(tr: &Tr, current: &str) -> Vec<SelectOption> {
    INBOX_DISMISS_REASONS
        .iter()
        .map(|r| SelectOption { value: r.to_string(), label: tr.t_enum("inbox-reason", r), selected: *r == current })
        .collect()
}

pub(super) async fn inbox_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<InboxQuery>,
) -> AppResult<HtmlTemplate<InboxTemplate>> {
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let mailboxes = inbox_mailboxes(&state, &caller).await?;
    let filter = parse_optional_id(&q.mailbox).filter(|id| mailboxes.iter().any(|m| m.id == *id));
    let ids: Vec<i64> = match filter {
        Some(id) => vec![id],
        None => mailboxes.iter().map(|m| m.id).collect(),
    };
    let view = match q.view.as_deref() {
        Some("decided") => "decided",
        Some("blocked") => "blocked",
        _ => "waiting",
    };
    let mut blocked = Vec::new();
    if view == "blocked" {
        blocked = inbox::list_blocked(&state.pool, &crate::viewer(&caller)).await?;
        blocked.retain(|b| ids.contains(&b.mailbox_id));
    }
    let rows = if view == "waiting" {
        inbox::list(&state.pool, &ids, "waiting", MAX_INBOX_BULK as i64).await?
    } else if view == "blocked" {
        Vec::new()
    } else {
        let mut decided = inbox::list(&state.pool, &ids, "accepted", 50).await?;
        decided.extend(inbox::list(&state.pool, &ids, "dismissed", 50).await?);
        decided.sort_by(|a, b| b.decided_at.cmp(&a.decided_at));
        decided.truncate(50);
        decided
    };
    let mailbox_tabs = if mailboxes.len() > 1 {
        mailboxes.iter().map(|m| FilterTab { value: m.id.to_string(), label: m.name.clone() }).collect()
    } else {
        Vec::new()
    };
    let mailbox_filter = filter.map(|id| id.to_string()).unwrap_or_default();
    let mut here = format!("/inbox?view={view}");
    if !mailbox_filter.is_empty() {
        here.push_str(&format!("&mailbox={mailbox_filter}"));
    }
    let (notice, error) = bulk_notice(&q, &tr);
    let blocked = blocked
        .into_iter()
        .map(|b| BlockedRowView {
            id: b.id,
            email: b.email,
            mailbox: b.mailbox_name,
            reason: tr.t_enum("inbox-reason", &b.reason),
            by: b.created_by_label,
            since: fmt.datetime(&b.created_at),
        })
        .collect();
    Ok(HtmlTemplate(InboxTemplate {
        blocked,
        notice,
        error,
        rows: rows.into_iter().map(|m| InboxRowView::from_mail(m, &fmt, &tr)).collect(),
        reasons: reason_options(&tr, "marketing"),
        view: view.to_string(),
        mailbox_tabs,
        mailbox_filter,
        has_mailboxes: !mailboxes.is_empty(),
        here,
        tr,
    }))
}

/// The nav entry: "Inbox" with the waiting count, only for people who
/// see a mailbox with triage on. Loaded lazily by every page.
pub(super) async fn inbox_nav(State(state): State<AppState>, caller: crate::CallerExt, headers: HeaderMap) -> AppResult<Html<String>> {
    let mailboxes = inbox_mailboxes(&state, &caller).await?;
    if mailboxes.is_empty() {
        return Ok(Html(String::new()));
    }
    let ids: Vec<i64> = mailboxes.iter().map(|m| m.id).collect();
    let count = inbox::count_waiting(&state.pool, &ids).await?;
    Ok(Html(InboxNavTemplate { tr: tr(&headers), count }.render().map_err(|e| AppError::Internal(e.into()))?))
}

#[derive(Template)]
#[template(path = "_inbox_nav.html")]
pub(super) struct InboxNavTemplate {
    pub(super) tr: Tr,
    pub(super) count: i64,
}

pub(super) struct InboxMailView {
    pub(super) from: String,
    pub(super) to: String,
    pub(super) cc: String,
    pub(super) subject: String,
    pub(super) received_at: String,
    pub(super) body: String,
    pub(super) attachments: i64,
}

impl InboxMailView {
    fn from_mail(m: &InboxMail, fmt: &Fmt, tr: &Tr) -> Self {
        let from = match (m.from_name.trim(), m.from_email.trim()) {
            ("", e) => e.to_string(),
            (n, e) => format!("{n} <{e}>"),
        };
        Self {
            from,
            to: m.to_emails.clone(),
            cc: m.cc_emails.clone(),
            subject: subject_of(m, tr),
            received_at: fmt.datetime(&m.received_at),
            body: if m.stripped_at.is_some() { tr.t("inbox-stripped") } else { m.body.clone() },
            attachments: m.attachments,
        }
    }
}

#[derive(Template)]
#[template(path = "inbox_detail.html")]
pub(super) struct InboxDetailTemplate {
    pub(super) tr: Tr,
    pub(super) id: i64,
    pub(super) status: String,
    pub(super) subject: String,
    pub(super) mailbox: String,
    pub(super) mails: Vec<InboxMailView>,
    pub(super) error: String,
    /// The sender is a contact already (name), else empty.
    pub(super) known_contact: String,
    pub(super) contact_default: String,
    pub(super) contact_options: Vec<SelectOption>,
    pub(super) category_options: Vec<SelectOption>,
    pub(super) priority_options: Vec<SelectOption>,
    pub(super) reasons: Vec<SelectOption>,
    pub(super) target: String,
    pub(super) ticket_id: String,
    /// Decided: the summary line, the ticket link, undo.
    pub(super) decision: String,
    pub(super) decided_by: String,
    pub(super) decided_at: String,
    pub(super) contact_note: String,
    pub(super) ticket_link: i64,
    pub(super) can_undo: bool,
    /// The address "block sender" is about; empty when there is none.
    pub(super) sender_email: String,
    /// The rule that blocks this sender in this mailbox (0: not blocked).
    pub(super) blocked_id: i64,
}

/// What the accept form sends back after an error.
#[derive(Default)]
struct Sticky {
    target: String,
    ticket_id: String,
    contact: String,
    contact_id: Option<i64>,
    category_id: Option<i64>,
    priority: String,
}

async fn render_detail(state: &AppState, headers: &HeaderMap, thread: InboxThread, error: String, sticky: Sticky) -> AppResult<Response> {
    // The caller has checked that the mailbox is visible.
    let blocked_id = inbox::list_blocked(&state.pool, &db::Viewer::All)
        .await?
        .into_iter()
        .find(|b| b.mailbox_id == thread.mail.mailbox_id && b.email == thread.mail.requester_email)
        .map_or(0, |b| b.id);
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let m = &thread.mail;
    let mailbox = db::get_mailbox(&state.pool, m.mailbox_id).await?;
    let known_contact = m.known_contact_name.clone().unwrap_or_default();
    let contact_default = if !sticky.contact.is_empty() {
        sticky.contact.clone()
    } else if m.known_contact_id.is_some() {
        "auto".to_string()
    } else if mailbox.auto_create_contacts {
        "create".to_string()
    } else {
        "none".to_string()
    };
    let mut contact_options =
        vec![SelectOption { value: String::new(), label: tr.t("inbox-pick-contact"), selected: sticky.contact_id.is_none() }];
    contact_options.extend(db::list_contacts(&state.pool).await?.into_iter().map(|c| SelectOption {
        selected: sticky.contact_id == Some(c.id),
        label: if c.email.is_empty() { c.name.clone() } else { format!("{} <{}>", c.name, c.email) },
        value: c.id.to_string(),
    }));
    let contact_note = match (m.contact_action.as_str(), m.contact_id) {
        ("created", Some(id)) => tr.t_var("inbox-contact-created", "id", id),
        ("linked", Some(id)) => tr.t_var("inbox-contact-linked", "id", id),
        _ => String::new(),
    };
    let mails = std::iter::once(m).chain(thread.follow_ups.iter()).map(|x| InboxMailView::from_mail(x, &fmt, &tr)).collect();
    let page = InboxDetailTemplate {
        id: m.id,
        status: m.status.clone(),
        subject: subject_of(m, &tr),
        mailbox: mailbox.name.clone(),
        mails,
        error,
        known_contact,
        contact_default,
        contact_options,
        category_options: category_options(state, sticky.category_id, &tr).await?,
        priority_options: opts_prefixed(
            "priority",
            &TICKET_PRIORITIES,
            if sticky.priority.is_empty() { "normal" } else { &sticky.priority },
            &tr,
        ),
        reasons: reason_options(&tr, "marketing"),
        target: if sticky.target.is_empty() { "new".into() } else { sticky.target },
        ticket_id: sticky.ticket_id,
        decision: decision_label(m, &tr),
        decided_by: decided_by(m, &tr),
        decided_at: m.decided_at.as_deref().map(|d| fmt.datetime(d)).unwrap_or_default(),
        contact_note,
        ticket_link: m.ticket_id.unwrap_or(0),
        can_undo: m.status == "dismissed" && m.stripped_at.is_none(),
        sender_email: if m.stripped_at.is_none() && m.requester_email.contains('@') { m.requester_email.clone() } else { String::new() },
        blocked_id,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub(super) async fn inbox_detail(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let thread = visible_thread(&state, &caller, id).await?;
    render_detail(&state, &headers, thread, String::new(), Sticky::default()).await
}

#[derive(Deserialize)]
pub(super) struct AcceptForm {
    /// `new` or `existing`.
    #[serde(default)]
    target: String,
    #[serde(default)]
    ticket_id: Option<String>,
    #[serde(default)]
    category_id: Option<String>,
    #[serde(default)]
    priority: String,
    /// `auto`, `create`, `link` or `none`.
    #[serde(default)]
    contact: String,
    #[serde(default)]
    contact_id: Option<String>,
}

fn decide_error(e: DecideError, tr: &Tr) -> Result<String, AppError> {
    match e {
        DecideError::NotWaiting => Ok(tr.t("inbox-already-decided")),
        DecideError::Invalid(v) => Ok(tr.t_code(v.code, &v.args)),
        DecideError::Db(e) => Err(e.into()),
    }
}

pub(super) async fn accept_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<AcceptForm>,
) -> AppResult<Response> {
    let thread = visible_thread(&state, &caller, id).await?;
    let existing = form.target == "existing";
    let decision = AcceptInboxMail {
        ticket_id: if existing { parse_optional_id(&form.ticket_id.as_ref().map(|t| t.trim_start_matches('#').to_string())) } else { None },
        category_id: if existing { None } else { parse_optional_id(&form.category_id) },
        priority: if existing || form.priority.is_empty() { None } else { Some(form.priority.clone()) },
        contact: if form.contact == "auto" { String::new() } else { form.contact.clone() },
        contact_id: parse_optional_id(&form.contact_id),
    };
    let tr = tr(&headers);
    let error = if existing && decision.ticket_id.is_none() {
        tr.t("inbox-ticket-invalid")
    } else {
        match inbox::accept(&state.pool, &crate::viewer(&caller), id, &decision, &crate::author(&caller)).await {
            Ok(ticket_id) => return Ok(redirect_response(&headers, &format!("/tickets/{ticket_id}"))),
            Err(e) => decide_error(e, &tr)?,
        }
    };
    let thread = inbox::get_thread(&state.pool, thread.mail.id).await?;
    let sticky = Sticky {
        target: form.target,
        ticket_id: form.ticket_id.unwrap_or_default(),
        contact: form.contact,
        contact_id: decision.contact_id,
        category_id: decision.category_id,
        priority: form.priority,
    };
    render_detail(&state, &headers, thread, error, sticky).await
}

#[derive(Deserialize)]
pub(super) struct DismissForm {
    #[serde(default)]
    reason: String,
    /// `create` to keep the sender as a contact anyway.
    #[serde(default)]
    contact: String,
    /// `1` to dismiss the sender's future mail too.
    #[serde(default)]
    block_sender: String,
    #[serde(default)]
    next: Option<String>,
}

pub(super) async fn dismiss_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DismissForm>,
) -> AppResult<Response> {
    let thread = visible_thread(&state, &caller, id).await?;
    let decision =
        DismissInboxMail { reason: form.reason, contact: form.contact, contact_id: None, block_sender: !form.block_sender.is_empty() };
    match inbox::dismiss(&state.pool, &crate::viewer(&caller), id, &decision, &crate::author(&caller)).await {
        Ok(()) => Ok(redirect_response(&headers, &safe_next(&form.next.or_else(|| Some("/inbox".into()))))),
        Err(e) => {
            let error = decide_error(e, &tr(&headers))?;
            let thread = inbox::get_thread(&state.pool, thread.mail.id).await?;
            render_detail(&state, &headers, thread, error, Sticky::default()).await
        }
    }
}

pub(super) async fn undo_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    visible_thread(&state, &caller, id).await?;
    match inbox::undo_dismiss(&state.pool, &crate::viewer(&caller), id, &crate::author(&caller)).await {
        Ok(()) | Err(DecideError::NotWaiting) => {}
        Err(e) => {
            decide_error(e, &tr(&headers))?;
        }
    }
    Ok(redirect_response(&headers, &safe_next(&form.next.or_else(|| Some(format!("/inbox/{id}"))))))
}

/// The bar above the waiting list: one decision for every ticked mail.
pub(super) async fn bulk_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let field = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).unwrap_or_default();
    let ids: Vec<i64> = pairs.iter().filter(|(k, _)| k == "ids").filter_map(|(_, v)| v.parse().ok()).collect();
    let (viewer, author) = (crate::viewer(&caller), crate::author(&caller));
    let (done, result) = if ids.is_empty() {
        ("none", Ok(InboxBulkResult::default()))
    } else if field("action") == "accept" {
        ("accepted", inbox::accept_many(&state.pool, &viewer, &AcceptInboxMails { ids, ..Default::default() }, &author).await)
    } else {
        let input = DismissInboxMails { ids, reason: field("reason"), block_sender: !field("block_sender").is_empty() };
        ("dismissed", inbox::dismiss_many(&state.pool, &viewer, &input, &author).await)
    };
    let result = match result {
        Ok(r) => r,
        // Only a hand-made request gets here: the form offers valid values.
        Err(DecideError::Invalid(v)) => return Err(AppError::bad_request_code(v.code, tr(&headers).t_code(v.code, &v.args))),
        Err(DecideError::NotWaiting) => InboxBulkResult::default(),
        Err(DecideError::Db(e)) => return Err(e.into()),
    };
    let mut to = format!("/inbox?done={done}&n={}&skipped={}", result.decided.len(), result.skipped.len());
    if let Some(mailbox) = parse_optional_id(&Some(field("mailbox"))) {
        to.push_str(&format!("&mailbox={mailbox}"));
    }
    Ok(redirect_response(&headers, &to))
}

pub(super) async fn unblock_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    inbox::unblock(&state.pool, &crate::viewer(&caller), id, &crate::author(&caller)).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next.or_else(|| Some("/inbox?view=blocked".into())))))
}
