//! Web UI: Pages, Companies page.

use super::*;

// ---- Pages ----

pub(super) async fn dashboard(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<DashboardTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let stats = db::stats(&state.pool, &crate::viewer(&caller)).await?;
    let recent_tickets: Vec<TicketRow> = db::list_tickets(&state.pool, &crate::viewer(&caller), None)
        .await?
        .into_iter()
        .take(5)
        .map(|t| TicketRow::from_ticket(t, "/", &fmt, &tr))
        .collect();
    let has_recent = !recent_tickets.is_empty();
    // One line per currency — totals are never summed across currencies.
    let open_value_lines: Vec<String> = stats.open_deal_value.iter().map(|a| fmt.money(a.cents, &a.currency)).collect();
    let has_open_value = !open_value_lines.is_empty();
    Ok(HtmlTemplate(DashboardTemplate { tr, open_value_lines, has_open_value, stats, recent_tickets, has_recent }))
}

#[derive(Deserialize)]
pub(super) struct TagQuery {
    #[serde(default)]
    tag: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ContactsQuery {
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    consent: Option<String>,
}

pub(super) async fn contacts_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ContactsQuery>,
) -> AppResult<HtmlTemplate<ContactsTemplate>> {
    let tr = tr(&headers);
    let tag = q.tag.unwrap_or_default().trim().to_string();
    // An unknown value filters nothing, as in the ticket list.
    let consent = q.consent.filter(|c| CONSENT_STATUSES.contains(&c.as_str())).unwrap_or_default();
    let next = with_filters("/contacts", &[("tag", &tag), ("consent", &consent)]);
    let contacts = db::list_contacts_filtered(&state.pool, Some(&tag), Some(&consent))
        .await?
        .into_iter()
        .map(|c| ContactRow::from_contact(c, &next))
        .collect();
    Ok(HtmlTemplate(ContactsTemplate {
        contacts,
        consent_filter: consent_options(&tr, &consent, true),
        filtered: !tag.is_empty() || !consent.is_empty(),
        next,
        tag,
        tr,
    }))
}

/// Contact detail: CRM info + the contact's tickets + reverse links —
/// tasks from tiny-projects linked to this contact. Degrades gracefully
/// when tiny-projects is unreachable.
#[derive(Deserialize)]
pub(super) struct ContactQuery {
    done: Option<String>,
}

pub(super) async fn contact_detail(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    Query(q): Query<ContactQuery>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<ContactDetailTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let contact = db::get_contact(&state.pool, id).await?;
    let detail_next = format!("/contacts/{id}");
    let tickets: Vec<TicketRow> = db::list_tickets_for_contact(&state.pool, &crate::viewer(&caller), id)
        .await?
        .into_iter()
        .map(|t| TicketRow::from_ticket(t, &detail_next, &fmt, &tr))
        .collect();
    let has_tickets = !tickets.is_empty();

    let projects_up = state.projects.is_available().await;
    let linked_tasks: Vec<LinkedTaskRow> = if projects_up {
        match state.projects.for_request(&headers).tasks_for_contact(id).await {
            Ok(tasks) => tasks.into_iter().map(LinkedTaskRow::from).collect(),
            Err(e) => {
                tracing::warn!("tiny-projects unreachable, linked tasks hidden: {e}");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let has_linked = !linked_tasks.is_empty();
    let no_linked_note = projects_up && !has_linked;

    // Buying history from tiny-orders (ADR 6/11: hidden when down or
    // not deployed; each fetch degrades independently).
    let orders_up = state.orders.is_available().await;
    let order_history: Vec<OrderHistoryRow> = if orders_up {
        match state.orders.orders_for_contact(id).await {
            Ok(orders) => orders.iter().map(|o| OrderHistoryRow::from_order(o, &fmt, &tr)).collect(),
            Err(e) => {
                tracing::warn!("tiny-orders unreachable, order history hidden: {e}");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let invoice_history: Vec<InvoiceHistoryRow> = if orders_up {
        match state.orders.invoices_for_contact(id).await {
            Ok(invoices) => invoices.iter().map(|i| InvoiceHistoryRow::from_invoice(i, &fmt)).collect(),
            Err(e) => {
                tracing::warn!("tiny-orders unreachable, invoice history hidden: {e}");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let has_order_history = !order_history.is_empty();
    let has_invoice_history = !invoice_history.is_empty();
    let no_history_note = orders_up && !has_order_history && !has_invoice_history;

    let notice = match q.done.as_deref() {
        Some("meeting-link-sent") => tr.t("meeting-sent"),
        Some("consent-saved") => tr.t("consent-saved"),
        _ => String::new(),
    };
    let consent_history =
        crate::consent::history(&state.pool, id).await?.into_iter().map(|e| ConsentRow::from_event(e, &fmt, &tr)).collect();
    Ok(HtmlTemplate(ContactDetailTemplate {
        call: call_buttons(&state, &caller),
        notice,
        consent: contact.marketing_consent.clone(),
        consent_class: consent_class(&contact.marketing_consent),
        consent_history,
        tr,
        contact: ContactDetail::from_contact(contact, &fmt),
        tickets,
        has_tickets,
        linked_tasks,
        has_linked,
        no_linked_note,
        projects_up,
        order_history,
        has_order_history,
        invoice_history,
        has_invoice_history,
        no_history_note,
        orders_up,
    }))
}

pub(super) async fn deals_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<TagQuery>,
) -> AppResult<HtmlTemplate<DealsTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tag = q.tag.unwrap_or_default().trim().to_string();
    let next = with_filters("/deals", &[("tag", &tag)]);
    let deals =
        db::list_deals_with_contact(&state.pool, Some(&tag)).await?.into_iter().map(|d| DealRow::from_deal(d, &next, &fmt)).collect();
    Ok(HtmlTemplate(DealsTemplate { tr: tr(&headers), deals, tag, next }))
}

#[derive(Deserialize)]
pub(super) struct TicketsQuery {
    #[serde(default)]
    mailbox: Option<String>,
    #[serde(default)]
    priority: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    sort: Option<String>,
}

pub(super) async fn tickets_page(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(q): Query<TicketsQuery>,
) -> AppResult<HtmlTemplate<TicketsTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let params = ListTicketsParams { mailbox: q.mailbox.clone(), ..Default::default() };
    // An unknown filter value just shows everything.
    let filter = params.mailbox_filter().unwrap_or(MailboxFilter::Any);
    let mailbox_filter = match filter {
        MailboxFilter::Any => String::new(),
        MailboxFilter::None => TICKETS_WITHOUT_MAILBOX.to_string(),
        MailboxFilter::Id(id) => id.to_string(),
    };
    // Unknown values are ignored, like the mailbox filter.
    let priority = q.priority.as_deref().filter(|p| TICKET_PRIORITIES.contains(p));
    let category_id = parse_optional_id(&q.category);
    let by_priority = q.sort.as_deref() == Some("priority");
    let tag = q.tag.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let ticket_filter = db::TicketFilter { mailbox: filter, priority, category_id, tag, by_priority, ..Default::default() };
    let sort_options = opts_prefixed("tickets-sort", &TICKET_SORTS, if by_priority { "priority" } else { "newest" }, &tr);
    let mut priority_filter =
        vec![SelectOption { value: String::new(), label: tr.t("tickets-priority-any"), selected: priority.is_none() }];
    priority_filter.extend(opts_prefixed("priority", &TICKET_PRIORITIES, priority.unwrap_or(""), &tr));
    let mut category_filter =
        vec![SelectOption { value: String::new(), label: tr.t("tickets-category-any"), selected: category_id.is_none() }];
    category_filter.extend(db::list_ticket_categories(&state.pool, true).await?.into_iter().map(|c| SelectOption {
        selected: category_id == Some(c.id),
        value: c.id.to_string(),
        label: c.name,
    }));
    let tag_filter = tag_filter_options(&state, &crate::viewer(&caller), tag, &tr).await?;
    let filtered = priority.is_some() || category_id.is_some() || tag.is_some() || by_priority;
    // The list as it is filtered now, and the same filters for the mailbox tabs.
    let category = category_id.map(|c| c.to_string()).unwrap_or_default();
    let list_url = |mailbox: &str| {
        with_filters(
            "/tickets",
            &[
                ("mailbox", mailbox),
                ("category", &category),
                ("priority", priority.unwrap_or("")),
                ("tag", tag.unwrap_or("")),
                ("sort", if by_priority { "priority" } else { "" }),
            ],
        )
    };
    let next = list_url(&mailbox_filter);
    let tickets = db::list_tickets_where(&state.pool, &crate::viewer(&caller), &ticket_filter)
        .await?
        .into_iter()
        .map(|t| TicketRow::from_ticket(t, &next, &fmt, &tr))
        .collect();
    let mailboxes = db::list_visible_mailboxes(&state.pool, &crate::viewer(&caller)).await?;
    let mut mailbox_tabs = Vec::new();
    if !mailboxes.is_empty() {
        let tab = |value: String, label: String| MailboxTab { href: list_url(&value), current: mailbox_filter == value, label };
        mailbox_tabs.push(tab(String::new(), tr.t("tickets-mailbox-all")));
        mailbox_tabs.extend(mailboxes.into_iter().map(|m| tab(m.id.to_string(), m.name)));
        mailbox_tabs.push(tab(TICKETS_WITHOUT_MAILBOX.to_string(), tr.t("tickets-mailbox-none")));
    }
    Ok(HtmlTemplate(TicketsTemplate {
        tr,
        tickets,
        mailbox_tabs,
        mailbox_filter,
        category_filter,
        priority_filter,
        tag_filter,
        sort_options,
        filtered,
        next,
    }))
}

/// The ticket list's tag picker: "any" plus the tags in use, and the
/// current one even when no ticket has it (so the picker says why the
/// list is empty). Empty while there is nothing to pick.
async fn tag_filter_options(state: &AppState, viewer: &db::Viewer, current: Option<&str>, tr: &Tr) -> AppResult<Vec<SelectOption>> {
    let current_key = current.map(db::tag_key);
    let mut options: Vec<SelectOption> = db::list_tags(&state.pool, viewer, db::TagScope::Ticket)
        .await?
        .into_iter()
        .map(|t| SelectOption { selected: current_key == Some(db::tag_key(&t.name)), value: t.name.clone(), label: t.name })
        .collect();
    if let Some(name) = current.filter(|_| !options.iter().any(|o| o.selected)) {
        options.push(SelectOption { value: name.to_string(), label: name.to_string(), selected: true });
    }
    if !options.is_empty() {
        options.insert(0, SelectOption { value: String::new(), label: tr.t("tickets-tag-any"), selected: current.is_none() });
    }
    Ok(options)
}

pub(super) async fn ticket_detail(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<TicketDetailTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let ticket = db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    let detail_next = format!("/tickets/{id}");
    let messages = db::list_messages(&state.pool, id)
        .await?
        .into_iter()
        .map(|m| {
            let mut v = MessageView::from_message(m, &fmt, &tr);
            v.next = detail_next.clone();
            v
        })
        .collect();
    let statuses: Vec<StatusChoice> = TICKET_STATUSES.iter().map(|s| StatusChoice { value: s.to_string() }).collect();
    let recipient = crate::mail::outbox::reply_recipient(&state.pool, &ticket).await?;
    let reply_hint = match (&recipient, &ticket.mailbox_name) {
        (Some(to), Some(mailbox)) => {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("email", to.clone());
            args.set("mailbox", mailbox.clone());
            tr.t_args("ticket-reply-sends", Some(&args))
        }
        (None, Some(_)) => tr.t("ticket-reply-no-recipient"),
        _ => tr.t("ticket-reply-note"),
    };
    let events = ticket_event_views(&state, id, &fmt, &tr).await?;
    let ticket = TicketRow::from_ticket(ticket, &detail_next, &fmt, &tr);
    Ok(HtmlTemplate(TicketDetailTemplate {
        tr,
        ticket,
        messages,
        statuses,
        events,
        oob: false,
        reply_hint,
        reply_sends_mail: recipient.is_some(),
    }))
}

/// A ticket's history with field names and values in the reader's
/// language (category ids become names).
pub(super) async fn ticket_event_views(state: &AppState, ticket_id: i64, fmt: &Fmt, tr: &Tr) -> AppResult<Vec<TicketEventView>> {
    let categories: std::collections::HashMap<String, String> =
        db::list_ticket_categories(&state.pool, true).await?.into_iter().map(|c| (c.id.to_string(), c.name)).collect();
    let value = |field: &str, v: &str| -> String {
        if v.is_empty() {
            return "—".to_string();
        }
        match field {
            "status" => tr.t_enum("status", v),
            "priority" => tr.t_enum("priority", v),
            // A deleted category shows as its id.
            _ => categories.get(v).cloned().unwrap_or_else(|| format!("#{v}")),
        }
    };
    Ok(db::list_ticket_events(&state.pool, ticket_id)
        .await?
        .into_iter()
        .map(|e| TicketEventView {
            when: fmt.datetime(&e.created_at),
            actor: if e.actor_label.is_empty() { tr.t("ticket-event-someone") } else { e.actor_label.clone() },
            field: tr.t(&format!("field-{}", e.field)),
            old: value(&e.field, &e.old_value),
            new: value(&e.field, &e.new_value),
            by_mail: e.source == "mail",
            by_triage: e.source == "triage",
        })
        .collect())
}

// ---- Companies page ----

/// One company: its contacts (the primary one marked), the tickets and
/// deals of those contacts, and its hours from tiny-time.
pub(super) async fn company_detail(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<CompanyDetailTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tr = tr(&headers);
    let company = db::get_company(&state.pool, id).await?;
    let next = format!("/companies/{id}");
    let mut contacts: Vec<CompanyContactRow> = db::list_company_contacts(&state.pool, id)
        .await?
        .into_iter()
        .map(|c| CompanyContactRow {
            primary: company.primary_contact_id == Some(c.id),
            id: c.id,
            name: c.name,
            email: c.email,
            phone: c.phone,
            tags: c.tags,
        })
        .collect();
    // Stable: the primary contact moves to the top, the rest keep name order.
    contacts.sort_by_key(|c| !c.primary);
    let tickets = db::list_tickets_for_company(&state.pool, &crate::viewer(&caller), id)
        .await?
        .into_iter()
        .map(|t| TicketRow::from_ticket(t, &next, &fmt, &tr))
        .collect();
    let deals = db::list_deals_for_company(&state.pool, id).await?.into_iter().map(|d| DealRow::from_deal(d, &next, &fmt)).collect();
    Ok(HtmlTemplate(CompanyDetailTemplate {
        tr,
        id,
        name: company.name,
        tags: company.tags,
        created_at: fmt.datetime(&company.created_at),
        contacts,
        tickets,
        deals,
    }))
}

pub(super) async fn companies_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<TagQuery>,
) -> AppResult<HtmlTemplate<CompaniesTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let tag = q.tag.unwrap_or_default().trim().to_string();
    let next = with_filters("/companies", &[("tag", &tag)]);
    let companies =
        db::list_companies_tagged(&state.pool, Some(&tag)).await?.into_iter().map(|c| CompanyRow::from_company(c, &next, &fmt)).collect();
    Ok(HtmlTemplate(CompaniesTemplate { tr: tr(&headers), companies, tag, next }))
}
