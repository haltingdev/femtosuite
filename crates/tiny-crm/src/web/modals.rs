//! Web UI: Edit modals + full-page fallbacks.

use super::*;

// ---- Edit modals + full-page fallbacks ----

pub(super) fn contact_options(contacts: &[ContactRow], current: Option<i64>, tr: &Tr) -> Vec<SelectOption> {
    let mut options = vec![SelectOption { value: String::new(), label: tr.t("option-no-contact"), selected: current.is_none() }];
    options.extend(contacts.iter().map(|c| SelectOption {
        value: c.id.to_string(),
        label: c.name.clone(),
        selected: current == Some(c.id),
    }));
    options
}

pub(super) fn company_options(companies: &[Company], current: Option<i64>, tr: &Tr) -> Vec<SelectOption> {
    let mut options = vec![SelectOption { value: String::new(), label: tr.t("option-no-company"), selected: current.is_none() }];
    options.extend(companies.iter().map(|c| SelectOption {
        value: c.id.to_string(),
        label: c.name.clone(),
        selected: current == Some(c.id),
    }));
    options
}

pub(super) async fn edit_ticket(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    let ticket = db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    let next = query.edit.clone().unwrap_or_else(|| format!("/tickets/{id}"));
    let in_modal = is_htmx(&headers);
    let form = build_ticket_edit_form(&state, &crate::viewer(&caller), &ticket, &next, in_modal, String::new(), &tr(&headers)).await?;
    Ok(if in_modal {
        HtmlTemplate(TicketEditModalTemplate { tr: tr(&headers), form }).into_response()
    } else {
        HtmlTemplate(TicketEditPageTemplate { form, tr: tr(&headers) }).into_response()
    })
}

pub(super) async fn build_ticket_edit_form(
    state: &AppState,
    viewer: &db::Viewer,
    ticket: &TicketWithContact,
    next: &str,
    in_modal: bool,
    error: String,
    tr: &Tr,
) -> AppResult<TicketEditForm> {
    let contacts = db::list_contacts(&state.pool).await?.into_iter().map(|c| ContactRow::from_contact(c, next)).collect::<Vec<_>>();
    Ok(TicketEditForm {
        action: format!("/tickets/{}/edit", ticket.id),
        heading: tr.t_var("ticket-edit-heading", "id", ticket.id),
        submit_label: tr.t("button-save"),
        subject: ticket.subject.clone(),
        contact_options: contact_options(&contacts, ticket.contact_id, tr),
        category_options: category_options(state, ticket.category_id, tr).await?,
        priority_options: opts_prefixed("priority", &TICKET_PRIORITIES, &ticket.priority, tr),
        tags: ticket.tags.join(", "),
        tag_hint: tag_hint(state, viewer, db::TagScope::Ticket, tr).await?,
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        in_modal,
        has_error: !error.is_empty(),
        error,
    })
}

pub(super) async fn save_ticket_edit(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<TicketEditInput>,
) -> AppResult<Response> {
    let ticket = db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let mut update = UpdateTicket::from(&ticket);
    update.subject = input.subject.trim().to_string();
    update.contact_id = parse_optional_id(&input.contact_id);
    let priority = input.priority.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| ticket.priority.clone());
    let category_id = parse_optional_id(&input.category_id);
    let mut checked = update
        .validate()
        .and_then(|_| SetTicketPriority { priority: priority.clone() }.validate())
        .and_then(|_| parse_tag_list(&input.tags));
    // An archived category the ticket already has may stay; a new pick
    // must be active.
    if checked.is_ok() && category_id != ticket.category_id && !db::usable_category(&state.pool, category_id).await? {
        checked = Err(ValidationError::new("category-invalid"));
    }
    let tags = match checked {
        Ok(tags) => tags,
        Err(e) => {
            let trl = tr(&headers);
            let draft = TicketWithContact { contact_id: update.contact_id, category_id, ..ticket };
            let mut form =
                build_ticket_edit_form(&state, &crate::viewer(&caller), &draft, &next, in_modal, trl.t_code(e.code, &e.args), &trl).await?;
            form.subject = update.subject.clone();
            form.priority_options = opts_prefixed("priority", &TICKET_PRIORITIES, &priority, &trl);
            form.tags = input.tags;
            return Ok(if in_modal {
                HtmlTemplate(TicketEditModalTemplate { tr: tr(&headers), form }).into_response()
            } else {
                HtmlTemplate(TicketEditPageTemplate { form, tr: tr(&headers) }).into_response()
            });
        }
    };
    db::update_ticket(&state.pool, id, &update).await?;
    let author = crate::author(&caller);
    db::set_ticket_priority(&state.pool, id, &priority, &author).await?;
    db::set_ticket_category(&state.pool, id, category_id, &author).await?;
    db::set_record_tags(&state.pool, db::TagScope::Ticket, id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}

pub(super) async fn delete_ticket_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    db::get_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    db::delete_ticket(&state.pool, &state.mail.mail_dir, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}

pub(super) async fn edit_contact(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    let contact = db::get_contact(&state.pool, id).await?;
    let next = query.edit.clone().unwrap_or_else(|| format!("/contacts/{id}"));
    let in_modal = is_htmx(&headers);
    let form = build_contact_edit_form(&state, &contact, &next, in_modal, String::new(), &tr(&headers)).await?;
    Ok(if in_modal {
        HtmlTemplate(ContactEditModalTemplate { tr: tr(&headers), form }).into_response()
    } else {
        HtmlTemplate(ContactEditPageTemplate { form, tr: tr(&headers) }).into_response()
    })
}

pub(super) async fn build_contact_edit_form(
    state: &AppState,
    contact: &ContactWithCompany,
    next: &str,
    in_modal: bool,
    error: String,
    tr: &Tr,
) -> AppResult<ContactEditForm> {
    let companies = db::list_companies(&state.pool).await?;
    let billing = db::get_billing(&state.pool, db::BillingOwner::Contact(contact.id)).await?;
    Ok(ContactEditForm {
        show_billing: true,
        billing: BillingForm::from(&billing),
        action: format!("/contacts/{}/edit", contact.id),
        heading: tr.t_var("contact-edit-heading", "id", contact.id),
        submit_label: tr.t("button-save"),
        name: contact.name.clone(),
        company_options: company_options(&companies, contact.company_id, tr),
        email: contact.email.clone(),
        phone: contact.phone.clone(),
        notes: contact.notes.clone(),
        tags: contact.tags.join(", "),
        tag_hint: tag_hint(state, &db::Viewer::All, db::TagScope::Contact, tr).await?,
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        in_modal,
        has_error: !error.is_empty(),
        error,
    })
}

pub(super) async fn save_contact_edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<ContactEditInput>,
) -> AppResult<Response> {
    let contact = db::get_contact(&state.pool, id).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let mut update = UpdateContact::from(&contact);
    update.name = input.name.trim().to_string();
    update.company_id = parse_optional_id(&input.company_id);
    update.email = input.email.trim().to_string();
    update.phone = input.phone.trim().to_string();
    update.notes = input.notes.trim().to_string();
    let (billing_form, billing) = input.billing.parse();
    let checked = update.validate().and_then(|_| parse_tag_list(&input.tags)).and_then(|t| billing.map(|b| (t, b)));
    let billing = match checked {
        Ok(b) => Ok(b),
        Err(e) => Err((e, billing_form)),
    };
    if let Err((e, billing_form)) = billing {
        let draft = ContactWithCompany { company_id: update.company_id, ..contact };
        let mut form =
            build_contact_edit_form(&state, &draft, &next, in_modal, tr(&headers).t_code(e.code, &e.args), &tr(&headers)).await?;
        form.billing = billing_form;
        form.name = update.name.clone();
        form.email = update.email.clone();
        form.phone = update.phone.clone();
        form.notes = update.notes.clone();
        form.tags = input.tags.clone();
        return Ok(if in_modal {
            HtmlTemplate(ContactEditModalTemplate { tr: tr(&headers), form }).into_response()
        } else {
            HtmlTemplate(ContactEditPageTemplate { form, tr: tr(&headers) }).into_response()
        });
    }
    db::update_contact(&state.pool, id, &update).await?;
    if let Ok((tags, b)) = billing {
        db::set_record_tags(&state.pool, db::TagScope::Contact, id, &tags).await?;
        db::save_billing(&state.pool, db::BillingOwner::Contact(id), &b).await?;
    }
    Ok(redirect_response(&headers, &next))
}

pub(super) async fn delete_contact_web(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    db::get_contact(&state.pool, id).await?;
    db::delete_contact(&state.pool, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}

pub(super) async fn edit_deal(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    let deal = db::get_deal(&state.pool, id).await?;
    let next = query.edit.clone().unwrap_or_else(|| "/deals".to_string());
    let in_modal = is_htmx(&headers);
    let form = build_deal_edit_form(&state, &deal, &next, in_modal, String::new(), &tr(&headers)).await?;
    Ok(if in_modal {
        HtmlTemplate(DealEditModalTemplate { tr: tr(&headers), form }).into_response()
    } else {
        HtmlTemplate(DealEditPageTemplate { form, tr: tr(&headers) }).into_response()
    })
}

pub(super) async fn build_deal_edit_form(
    state: &AppState,
    deal: &Deal,
    next: &str,
    in_modal: bool,
    error: String,
    tr: &Tr,
) -> AppResult<DealEditForm> {
    let contacts = db::list_contacts(&state.pool).await?.into_iter().map(|c| ContactRow::from_contact(c, next)).collect::<Vec<_>>();
    Ok(DealEditForm {
        action: format!("/deals/{}/edit", deal.id),
        attachments_target: format!("crm:deal:{}", deal.id),
        quotes_url: format!("/web/deals/{}/quotes", deal.id),
        heading: tr.t_var("deal-edit-heading", "id", deal.id),
        submit_label: tr.t("button-save"),
        title: deal.title.clone(),
        contact_options: contact_options(&contacts, deal.contact_id, tr),
        // A plain decimal, so saving unchanged round-trips through
        // parse_decimal (which also reads 1.234,56 and 1,234.56, ADR 47).
        value: tiny_core::money::format_decimal(deal.value_cents),
        currency_options: currency_options(&deal.currency),
        stage_options: opts_enum(&DEAL_STAGES, &deal.stage, tr),
        tags: deal.tags.join(", "),
        tag_hint: tag_hint(state, &db::Viewer::All, db::TagScope::Deal, tr).await?,
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        in_modal,
        has_error: !error.is_empty(),
        error,
    })
}

pub(super) async fn save_deal_edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<DealEditInput>,
) -> AppResult<Response> {
    let deal = db::get_deal(&state.pool, id).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    // The parse error (CodeError) and the validate error
    // (ValidationError) are different types since i18n step 5; both
    // render through t_code, so map each to its message up front and
    // keep the old and_then order: parse error first, then validate.
    let parsed = if input.value.trim().is_empty() {
        Ok(0)
    } else {
        tiny_core::money::parse_decimal(&input.value).map_err(|e| tr(&headers).t_code(e.code, &e.args))
    };
    let mut update = UpdateDeal::from(&deal);
    update.title = input.title.trim().to_string();
    update.contact_id = parse_optional_id(&input.contact_id);
    update.value_cents = *parsed.as_ref().unwrap_or(&deal.value_cents);
    update.currency = parse_currency(&input.currency);
    update.stage = input.stage;
    // A bad amount re-renders the form with the error (HTTP 200, so
    // HTMX swaps it in) instead of a 400 the modal would swallow.
    let checked =
        parsed.and_then(|_| update.validate().and_then(|_| parse_tag_list(&input.tags)).map_err(|e| tr(&headers).t_code(e.code, &e.args)));
    let tags = match checked {
        Ok(tags) => tags,
        Err(e) => {
            let draft = Deal { contact_id: update.contact_id, ..deal };
            let mut form = build_deal_edit_form(&state, &draft, &next, in_modal, e, &tr(&headers)).await?;
            form.title = update.title.clone();
            form.value = input.value.clone();
            form.currency_options = currency_options(&update.currency);
            form.stage_options = opts_enum(&DEAL_STAGES, &update.stage, &tr(&headers));
            form.tags = input.tags;
            return Ok(if in_modal {
                HtmlTemplate(DealEditModalTemplate { tr: tr(&headers), form }).into_response()
            } else {
                HtmlTemplate(DealEditPageTemplate { form, tr: tr(&headers) }).into_response()
            });
        }
    };
    db::update_deal(&state.pool, id, &update).await?;
    db::set_record_tags(&state.pool, db::TagScope::Deal, id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}

/// The "Quotes" panel of a deal, loaded into its form: its quotes in
/// tiny-orders and a button for a new one. Nothing when tiny-orders
/// can't be asked.
pub(super) async fn deal_quotes(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    db::get_deal(&state.pool, id).await?;
    let empty = || axum::response::Html(String::new()).into_response();
    let Some(orders) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "orders") else {
        return Ok(empty());
    };
    if !tiny_core::features::on("orders.quotes") || !state.orders.is_available().await {
        return Ok(empty());
    }
    let quotes = match state.orders.quotes_for_deal(id).await {
        Ok(q) => q,
        Err(e) => {
            tracing::warn!("tiny-orders didn't list the quotes of deal {id}: {e}");
            return Ok(empty());
        }
    };
    let (fmt, tr) = (Fmt::from_headers(&headers), tr(&headers));
    let quotes = quotes
        .into_iter()
        .filter(|v| v.quote.status != "replaced")
        .map(|v| {
            let status = if v.expired { "expired" } else { v.quote.status.as_str() };
            DealQuoteRow {
                url: format!("{}/quotes/{}", orders.public_url, v.quote.id),
                number: v.display_number,
                // The same lamps as in tiny-orders.
                tag: match status {
                    "open" => "open",
                    "expired" => "warning",
                    "accepted" => "success",
                    "declined" => "closed",
                    _ => "draft",
                },
                status_label: tr.t_enum("quote-status", status),
                amount: fmt.money(v.quote.amount_cents, &v.quote.currency),
            }
        })
        .collect();
    let can_write = caller.as_ref().is_some_and(|c| c.0.can("orders.quotes.manage"));
    let new_url = if can_write { format!("{}/quotes/new?deal_id={id}", orders.public_url) } else { String::new() };
    Ok(HtmlTemplate(DealQuotesTemplate { tr, quotes, new_url }).into_response())
}

pub(super) async fn delete_deal_web(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    db::get_deal(&state.pool, id).await?;
    db::delete_deal(&state.pool, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}

pub(super) async fn delete_company_web(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    db::get_company(&state.pool, id).await?;
    db::delete_company(&state.pool, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}

pub(super) async fn delete_message_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    // 404 when the message is missing or its ticket is hidden.
    db::message_ticket(&state.pool, &crate::viewer(&caller), id).await?;
    db::delete_message(&state.pool, &state.mail.mail_dir, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}
