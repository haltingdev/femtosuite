//! Web UI: "Add …" forms. The Add button above each table opens the
//! same form as Edit, in a modal (HTMX) or as a full page (no JS);
//! `GET /{entity}/new` renders it, `POST /{entity}/new` creates the
//! record. Companies get their edit form here too.

use super::*;

/// `?next=` is where to go after saving or cancelling; the optional ids
/// preselect a related record (e.g. "Add ticket" on a contact page).
#[derive(Deserialize)]
pub(super) struct NewQuery {
    pub(super) next: Option<String>,
    pub(super) contact_id: Option<i64>,
    pub(super) company_id: Option<i64>,
    /// Prefills the name, title or subject (the command bar's
    /// `/new contact Jane Roe`, ADR 48).
    pub(super) title: Option<String>,
}

fn title_of(query: &NewQuery) -> String {
    query.title.as_deref().unwrap_or("").trim().chars().take(200).collect()
}

fn next_or(query: &NewQuery, default: &str) -> String {
    safe_next(&query.next.clone().or_else(|| Some(default.to_string())))
}

macro_rules! render_form {
    ($in_modal:expr, $modal:ident, $page:ident, $form:expr, $headers:expr) => {
        if $in_modal {
            HtmlTemplate($modal { tr: tr($headers), form: $form }).into_response()
        } else {
            HtmlTemplate($page { form: $form, tr: tr($headers) }).into_response()
        }
    };
}

// ---- Contacts ----

async fn new_contact_form(state: &AppState, next: &str, in_modal: bool, company_id: Option<i64>, tr: &Tr) -> AppResult<ContactEditForm> {
    let companies = db::list_companies(&state.pool).await?;
    Ok(ContactEditForm {
        action: "/contacts/new".to_string(),
        heading: tr.t("contact-new-heading"),
        submit_label: tr.t("contact-add"),
        name: String::new(),
        company_options: company_options(&companies, company_id, tr),
        email: String::new(),
        phone: String::new(),
        notes: String::new(),
        tags: String::new(),
        tag_hint: tag_hint(state, &db::Viewer::All, db::TagScope::Contact, tr).await?,
        next: next.to_string(),
        cancel_url: next.to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
        show_billing: false,
        billing: BillingForm::default(),
    })
}

pub(super) async fn new_contact(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<NewQuery>) -> AppResult<Response> {
    let in_modal = is_htmx(&headers);
    let mut form = new_contact_form(&state, &next_or(&query, "/contacts"), in_modal, query.company_id, &tr(&headers)).await?;
    form.name = title_of(&query);
    Ok(render_form!(in_modal, ContactEditModalTemplate, ContactEditPageTemplate, form, &headers))
}

pub(super) async fn create_contact_web(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(input): Form<ContactEditInput>,
) -> AppResult<Response> {
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let create = CreateContact {
        name: input.name.trim().to_string(),
        company_id: parse_optional_id(&input.company_id),
        email: input.email.trim().to_string(),
        phone: input.phone.trim().to_string(),
        notes: input.notes.trim().to_string(),
    };
    let tags = create.validate().and_then(|_| parse_tag_list(&input.tags));
    let tags = match tags {
        Ok(t) => t,
        Err(e) => {
            let mut form = new_contact_form(&state, &next, in_modal, create.company_id, &tr(&headers)).await?;
            form.name = create.name;
            form.email = create.email;
            form.phone = create.phone;
            form.notes = create.notes;
            form.tags = input.tags.clone();
            form.has_error = true;
            form.error = tr(&headers).t_code(e.code, &e.args);
            return Ok(render_form!(in_modal, ContactEditModalTemplate, ContactEditPageTemplate, form, &headers));
        }
    };
    let contact = db::create_contact(&state.pool, &create).await?;
    db::set_record_tags(&state.pool, db::TagScope::Contact, contact.id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}

// ---- Companies ----

async fn company_form(state: &AppState, next: &str, in_modal: bool, tr: &Tr) -> AppResult<CompanyEditForm> {
    Ok(CompanyEditForm {
        action: "/companies/new".to_string(),
        attachments_target: String::new(),
        heading: tr.t("company-new-heading"),
        submit_label: tr.t("company-add"),
        name: String::new(),
        tags: String::new(),
        tag_hint: tag_hint(state, &db::Viewer::All, db::TagScope::Company, tr).await?,
        primary_options: Vec::new(),
        next: next.to_string(),
        cancel_url: next.to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
        show_billing: false,
        billing: BillingForm::default(),
    })
}

pub(super) async fn new_company(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<NewQuery>) -> AppResult<Response> {
    let in_modal = is_htmx(&headers);
    let mut form = company_form(&state, &next_or(&query, "/companies"), in_modal, &tr(&headers)).await?;
    form.name = title_of(&query);
    Ok(render_form!(in_modal, CompanyEditModalTemplate, CompanyEditPageTemplate, form, &headers))
}

pub(super) async fn create_company_web(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(input): Form<CompanyEditInput>,
) -> AppResult<Response> {
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let create = CreateCompany { name: input.name.trim().to_string() };
    let tags = match create.validate().and_then(|_| parse_tag_list(&input.tags)) {
        Ok(t) => t,
        Err(e) => {
            let mut form = company_form(&state, &next, in_modal, &tr(&headers)).await?;
            form.name = create.name;
            form.tags = input.tags.clone();
            form.has_error = true;
            form.error = tr(&headers).t_code(e.code, &e.args);
            return Ok(render_form!(in_modal, CompanyEditModalTemplate, CompanyEditPageTemplate, form, &headers));
        }
    };
    let company = db::create_company(&state.pool, &create).await?;
    db::set_record_tags(&state.pool, db::TagScope::Company, company.id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}

async fn company_edit_form(
    state: &AppState,
    company: &Company,
    billing: &BillingDetails,
    next: &str,
    in_modal: bool,
    tr: &Tr,
) -> AppResult<CompanyEditForm> {
    let mut primary_options = vec![SelectOption {
        value: String::new(),
        label: tr.t("option-no-primary-contact"),
        selected: company.primary_contact_id.is_none(),
    }];
    primary_options.extend(db::list_company_contacts(&state.pool, company.id).await?.into_iter().map(|c| SelectOption {
        selected: company.primary_contact_id == Some(c.id),
        value: c.id.to_string(),
        label: c.name,
    }));
    Ok(CompanyEditForm {
        action: format!("/companies/{}/edit", company.id),
        attachments_target: format!("crm:company:{}", company.id),
        heading: tr.t_var("company-edit-heading", "id", company.id),
        submit_label: tr.t("button-save"),
        name: company.name.clone(),
        tags: company.tags.join(", "),
        primary_options,
        show_billing: true,
        billing: BillingForm::from(billing),
        ..company_form(state, next, in_modal, tr).await?
    })
}

pub(super) async fn edit_company(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    let company = db::get_company(&state.pool, id).await?;
    let next = safe_next(&query.edit.clone().or_else(|| Some("/companies".to_string())));
    let in_modal = is_htmx(&headers);
    let billing = db::get_billing(&state.pool, db::BillingOwner::Company(id)).await?;
    let form = company_edit_form(&state, &company, &billing, &next, in_modal, &tr(&headers)).await?;
    Ok(render_form!(in_modal, CompanyEditModalTemplate, CompanyEditPageTemplate, form, &headers))
}

pub(super) async fn save_company_edit(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<CompanyEditInput>,
) -> AppResult<Response> {
    let company = db::get_company(&state.pool, id).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let update = UpdateCompany { name: input.name.trim().to_string(), primary_contact_id: parse_optional_id(&input.primary_contact_id) };
    let (billing_form, billing) = input.billing.parse();
    let mut checked = update.validate().and_then(|_| parse_tag_list(&input.tags)).and_then(|t| billing.map(|b| (t, b)));
    if let (Ok(_), Some(c)) = (&checked, update.primary_contact_id) {
        if !db::contact_in_company(&state.pool, c, id).await? {
            checked = Err(ValidationError::new("primary-contact-invalid"));
        }
    }
    let (tags, billing) = match checked {
        Ok(v) => v,
        Err(e) => {
            let draft = Company { primary_contact_id: update.primary_contact_id, ..company };
            let mut form = company_edit_form(&state, &draft, &BillingDetails::default(), &next, in_modal, &tr(&headers)).await?;
            form.name = update.name;
            form.tags = input.tags.clone();
            form.billing = billing_form;
            form.has_error = true;
            form.error = tr(&headers).t_code(e.code, &e.args);
            return Ok(render_form!(in_modal, CompanyEditModalTemplate, CompanyEditPageTemplate, form, &headers));
        }
    };
    db::update_company(&state.pool, id, &update).await?;
    db::set_record_tags(&state.pool, db::TagScope::Company, id, &tags).await?;
    db::save_billing(&state.pool, db::BillingOwner::Company(id), &billing).await?;
    Ok(redirect_response(&headers, &next))
}

// ---- Deals ----

async fn new_deal_form(state: &AppState, next: &str, in_modal: bool, contact_id: Option<i64>, tr: &Tr) -> AppResult<DealEditForm> {
    let contacts = db::list_contacts(&state.pool).await?.into_iter().map(|c| ContactRow::from_contact(c, next)).collect::<Vec<_>>();
    Ok(DealEditForm {
        action: "/deals/new".to_string(),
        attachments_target: String::new(),
        quotes_url: String::new(),
        heading: tr.t("deal-new-heading"),
        submit_label: tr.t("deal-add"),
        title: String::new(),
        contact_options: contact_options(&contacts, contact_id, tr),
        value: String::new(),
        currency_options: currency_options(&default_deal_currency()),
        stage_options: opts_enum(&DEAL_STAGES, DEAL_STAGES[0], tr),
        tags: String::new(),
        tag_hint: tag_hint(state, &db::Viewer::All, db::TagScope::Deal, tr).await?,
        next: next.to_string(),
        cancel_url: next.to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
    })
}

pub(super) async fn new_deal(State(state): State<AppState>, headers: HeaderMap, Query(query): Query<NewQuery>) -> AppResult<Response> {
    let in_modal = is_htmx(&headers);
    let mut form = new_deal_form(&state, &next_or(&query, "/deals"), in_modal, query.contact_id, &tr(&headers)).await?;
    form.title = title_of(&query);
    Ok(render_form!(in_modal, DealEditModalTemplate, DealEditPageTemplate, form, &headers))
}

pub(super) async fn create_deal_web(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(input): Form<DealEditInput>,
) -> AppResult<Response> {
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
    let create = CreateDeal {
        title: input.title.trim().to_string(),
        contact_id: parse_optional_id(&input.contact_id),
        value_cents: *parsed.as_ref().unwrap_or(&0),
        currency: parse_currency(&input.currency),
        stage: input.stage.clone(),
    };
    let checked =
        parsed.and_then(|_| create.validate().and_then(|_| parse_tag_list(&input.tags)).map_err(|e| tr(&headers).t_code(e.code, &e.args)));
    let tags = match checked {
        Ok(tags) => tags,
        Err(e) => {
            let mut form = new_deal_form(&state, &next, in_modal, create.contact_id, &tr(&headers)).await?;
            form.title = create.title;
            form.value = input.value;
            form.currency_options = currency_options(&create.currency);
            form.stage_options = opts_enum(&DEAL_STAGES, &input.stage, &tr(&headers));
            form.tags = input.tags;
            form.has_error = true;
            form.error = e;
            return Ok(render_form!(in_modal, DealEditModalTemplate, DealEditPageTemplate, form, &headers));
        }
    };
    let deal = db::create_deal(&state.pool, &create).await?;
    db::set_record_tags(&state.pool, db::TagScope::Deal, deal.id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}

// ---- Tickets ----

async fn new_ticket_form(
    state: &AppState,
    viewer: &db::Viewer,
    next: &str,
    in_modal: bool,
    contact_id: Option<i64>,
    tr: &Tr,
) -> AppResult<TicketEditForm> {
    let contacts = db::list_contacts(&state.pool).await?.into_iter().map(|c| ContactRow::from_contact(c, next)).collect::<Vec<_>>();
    Ok(TicketEditForm {
        action: "/tickets/new".to_string(),
        heading: tr.t("ticket-new-heading"),
        submit_label: tr.t("ticket-open"),
        subject: String::new(),
        contact_options: contact_options(&contacts, contact_id, tr),
        category_options: category_options(state, None, tr).await?,
        priority_options: opts_prefixed("priority", &TICKET_PRIORITIES, "normal", tr),
        tags: String::new(),
        tag_hint: tag_hint(state, viewer, db::TagScope::Ticket, tr).await?,
        next: next.to_string(),
        cancel_url: next.to_string(),
        in_modal,
        has_error: false,
        error: String::new(),
    })
}

pub(super) async fn new_ticket(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Query(query): Query<NewQuery>,
) -> AppResult<Response> {
    let in_modal = is_htmx(&headers);
    let mut form =
        new_ticket_form(&state, &crate::viewer(&caller), &next_or(&query, "/tickets"), in_modal, query.contact_id, &tr(&headers)).await?;
    form.subject = title_of(&query);
    Ok(render_form!(in_modal, TicketEditModalTemplate, TicketEditPageTemplate, form, &headers))
}

pub(super) async fn create_ticket_web(
    State(state): State<AppState>,
    caller: crate::CallerExt,
    headers: HeaderMap,
    Form(input): Form<TicketEditInput>,
) -> AppResult<Response> {
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let create = CreateTicket {
        subject: input.subject.trim().to_string(),
        contact_id: parse_optional_id(&input.contact_id),
        priority: input.priority.clone().filter(|p| !p.is_empty()),
        category_id: parse_optional_id(&input.category_id),
    };
    let mut checked = create.validate().and_then(|_| parse_tag_list(&input.tags));
    if checked.is_ok() && !db::usable_category(&state.pool, create.category_id).await? {
        checked = Err(ValidationError::new("category-invalid"));
    }
    let tags = match checked {
        Ok(tags) => tags,
        Err(e) => {
            let trl = tr(&headers);
            let mut form = new_ticket_form(&state, &crate::viewer(&caller), &next, in_modal, create.contact_id, &trl).await?;
            form.subject = create.subject;
            form.category_options = category_options(&state, create.category_id, &trl).await?;
            form.priority_options = opts_prefixed("priority", &TICKET_PRIORITIES, create.priority.as_deref().unwrap_or("normal"), &trl);
            form.tags = input.tags;
            form.has_error = true;
            form.error = trl.t_code(e.code, &e.args);
            return Ok(render_form!(in_modal, TicketEditModalTemplate, TicketEditPageTemplate, form, &headers));
        }
    };
    let ticket = db::create_ticket(&state.pool, &create, &crate::author(&caller)).await?;
    db::set_record_tags(&state.pool, db::TagScope::Ticket, ticket.id, &tags).await?;
    Ok(redirect_response(&headers, &next))
}
