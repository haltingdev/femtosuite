//! Web UI: Edit modals + full-page fallbacks.

use super::*;

// ---- Edit modals + full-page fallbacks ----

/// Response that makes HTMX navigate to `url` (used after modal saves and
/// deletes so every page shows fresh data). Plain requests get a 303.
pub(super) fn redirect_response(headers: &HeaderMap, url: &str) -> Response {
    if is_htmx(headers) {
        let mut resp = String::new().into_response();
        // A URL that can't be a header value goes to the start page.
        let value = axum::http::HeaderValue::from_str(url).unwrap_or(axum::http::HeaderValue::from_static("/"));
        resp.headers_mut().insert(axum::http::HeaderName::from_static("hx-redirect"), value);
        resp
    } else {
        Redirect::to(url).into_response()
    }
}

pub(super) async fn modal_close() -> &'static str {
    ""
}

pub(super) async fn build_task_edit_form(
    state: &AppState,
    r: &Reader,
    tr: &Tr,
    task: &Task,
    next: &str,
    in_modal: bool,
    error: String,
) -> AppResult<TaskEditForm> {
    let projects = r.list_projects().await?;
    // Guests keep tasks in projects shared with them.
    let mut project_options = Vec::new();
    if r.sees_task_in(None) {
        project_options.push(SelectOption {
            value: String::new(),
            label: tr.t("task-form-no-project"),
            selected: task.project_id.is_none(),
        });
    }
    project_options.extend(projects.iter().map(|p| SelectOption {
        value: p.id.to_string(),
        label: p.name.clone(),
        selected: task.project_id == Some(p.id),
    }));
    let (contacts, deals, crm_up) = crm_pickers(state, r).await;
    let mut contact_options =
        vec![SelectOption { value: String::new(), label: tr.t("task-form-no-crm-contact"), selected: task.crm_contact_id.is_none() }];
    contact_options.extend(contacts.into_iter().map(|c| SelectOption {
        selected: task.crm_contact_id == Some(c.id),
        value: c.id.to_string(),
        label: c.label,
    }));
    let mut deal_options =
        vec![SelectOption { value: String::new(), label: tr.t("task-form-no-crm-deal"), selected: task.crm_deal_id.is_none() }];
    deal_options.extend(deals.into_iter().map(|d| SelectOption {
        selected: task.crm_deal_id == Some(d.id),
        value: d.id.to_string(),
        label: d.label,
    }));
    Ok(TaskEditForm {
        action: format!("/tasks/{}/edit", task.id),
        attachments_target: if task.id > 0 { format!("projects:task:{}", task.id) } else { String::new() },
        heading: tr.t_var("task-edit-heading", "id", task.id),
        submit_label: tr.t("button-save"),
        title: task.title.clone(),
        project_options,
        status_options: opts_enum(tr, "status", &TASK_STATUSES, &task.status),
        priority_options: opts_enum(tr, "priority", &TASK_PRIORITIES, &task.priority),
        due_date: task.due_date.clone().unwrap_or_default(),
        notes: task.notes.clone(),
        contact_options,
        deal_options,
        crm_up,
        crm_contact_id: task.crm_contact_id.map(|id| id.to_string()).unwrap_or_default(),
        crm_deal_id: task.crm_deal_id.map(|id| id.to_string()).unwrap_or_default(),
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        in_modal,
        has_error: !error.is_empty(),
        error,
    })
}

pub(super) async fn edit_task(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let r = reader(&state, &c).await?;
    let task = r.get_task(id).await?;
    let next = query.edit.clone().unwrap_or_else(|| "/tasks".to_string());
    let in_modal = is_htmx(&headers);
    let form = build_task_edit_form(&state, &r, &tr, &task, &next, in_modal, String::new()).await?;
    if in_modal {
        Ok(HtmlTemplate(TaskEditModalTemplate { tr, form }).into_response())
    } else {
        Ok(HtmlTemplate(TaskEditPageTemplate { tr, form }).into_response())
    }
}

pub(super) async fn save_task_edit(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<TaskEditInput>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let r = reader(&state, &c).await?;
    let task = r.get_task(id).await?;
    let next = safe_next(&input.next);
    let due_date = input.due_date.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut update = UpdateTask::from(&task);
    update.title = input.title.trim().to_string();
    update.project_id = parse_optional_id(&input.project_id);
    update.status = input.status;
    update.priority = input.priority;
    update.due_date = due_date;
    update.notes = input.notes.trim().to_string();
    (update.crm_contact_id, update.crm_deal_id) =
        r.crm_links(Some(&task), parse_optional_id(&input.crm_contact_id), parse_optional_id(&input.crm_deal_id))?;

    let in_modal = is_htmx(&headers);
    let error = match update.validate() {
        Err(e) => Some(tr.t_code(e.code, &e.args)),
        Ok(()) if r.sees_task_in(update.project_id) => None,
        Ok(()) if update.project_id.is_none() => Some(tr.t("task-project-required")),
        Ok(()) => Some(tr.t("task-project-not-found")),
    };
    if let Some(error) = error {
        // Re-render with everything the user entered.
        let draft = Task {
            title: update.title,
            project_id: update.project_id,
            status: update.status,
            priority: update.priority,
            due_date: update.due_date,
            notes: update.notes,
            crm_contact_id: update.crm_contact_id,
            crm_deal_id: update.crm_deal_id,
            ..task
        };
        let form = build_task_edit_form(&state, &r, &tr, &draft, &next, in_modal, error).await?;
        return Ok(if in_modal {
            HtmlTemplate(TaskEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(TaskEditPageTemplate { tr, form }).into_response()
        });
    }
    db::update_task(&state.pool, id, &update).await?;
    Ok(redirect_response(&headers, &next))
}

pub(super) async fn delete_task_web(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    require_member(&c)?;
    reader(&state, &c).await?.get_task(id).await?;
    db::delete_task(&state.pool, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}

/// CRM companies for the customer picker, `(id, name)`; empty when
/// the CRM is down (the picker is then hidden and the customer kept).
pub(super) async fn crm_companies(state: &AppState) -> Vec<(i64, String)> {
    if !state.crm.is_available().await {
        return Vec::new();
    }
    let mut v: Vec<(i64, String)> = state
        .crm
        .companies()
        .await
        .inspect_err(|e| tracing::warn!("tiny-crm unreachable, customer picker hidden: {e}"))
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.id, c.name))
        .collect();
    v.sort_by_key(|(_, n)| n.to_lowercase());
    v
}

/// Minutes as `H:MM` for the budget field and display.
pub(super) fn hours_text(minutes: i64) -> String {
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

pub(super) fn build_project_edit_form(
    tr: &Tr,
    project: &Project,
    companies: &[(i64, String)],
    next: &str,
    in_modal: bool,
    error: String,
) -> ProjectEditForm {
    let mut customer_options = Vec::new();
    if !companies.is_empty() {
        customer_options.push(SelectOption {
            value: String::new(),
            label: tr.t("project-customer-none"),
            selected: project.crm_company_id.is_none(),
        });
        customer_options.extend(companies.iter().map(|(id, name)| SelectOption {
            value: id.to_string(),
            label: name.clone(),
            selected: project.crm_company_id == Some(*id),
        }));
    }
    ProjectEditForm {
        customer_options,
        budget: project.budget_minutes.map(hours_text).unwrap_or_default(),
        action: format!("/projects/{}/edit", project.id),
        heading: tr.t_var("project-edit-heading", "id", project.id),
        submit_label: tr.t("button-save"),
        name: project.name.clone(),
        description: project.description.clone(),
        status_options: opts_enum(tr, "status", &PROJECT_STATUSES, &project.status),
        next: next.to_string(),
        cancel_url: safe_next(&Some(next.to_string())),
        in_modal,
        has_error: !error.is_empty(),
        error,
    }
}

pub(super) async fn edit_project(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Query(query): Query<EditQuery>,
) -> AppResult<Response> {
    require_member(&c)?;
    let tr = tr(&headers);
    let project = reader(&state, &c).await?.get_project(id).await?;
    let next = query.edit.clone().unwrap_or_else(|| format!("/projects/{id}"));
    let in_modal = is_htmx(&headers);
    let companies = crm_companies(&state).await;
    let form = build_project_edit_form(&tr, &project, &companies, &next, in_modal, String::new());
    if in_modal {
        Ok(HtmlTemplate(ProjectEditModalTemplate { tr, form }).into_response())
    } else {
        Ok(HtmlTemplate(ProjectEditPageTemplate { tr, form }).into_response())
    }
}

pub(super) async fn save_project_edit(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(input): Form<ProjectEditInput>,
) -> AppResult<Response> {
    require_member(&c)?;
    let tr = tr(&headers);
    let project = reader(&state, &c).await?.get_project(id).await?;
    let next = safe_next(&input.next);
    let mut update = UpdateProject::from(&project);
    update.name = input.name.trim().to_string();
    update.description = input.description.trim().to_string();
    update.status = input.status;
    if let Some(id) = parse_customer(&input.customer) {
        update.crm_company_id = id;
    }
    let budget = parse_budget(&input.budget);
    if let Ok(b) = budget {
        update.budget_minutes = b;
    }
    let in_modal = is_htmx(&headers);
    if let Err(e) = budget.and_then(|_| update.validate()) {
        let companies = crm_companies(&state).await;
        // Re-render with everything the user entered.
        let draft = Project {
            name: update.name,
            description: update.description,
            status: update.status,
            crm_company_id: update.crm_company_id,
            ..project
        };
        let mut form = build_project_edit_form(&tr, &draft, &companies, &next, in_modal, tr.t_code(e.code, &e.args));
        form.budget = input.budget.clone();
        return Ok(if in_modal {
            HtmlTemplate(ProjectEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(ProjectEditPageTemplate { tr, form }).into_response()
        });
    }
    db::update_project(&state.pool, id, &update).await?;
    Ok(redirect_response(&headers, &next))
}

pub(super) async fn delete_project_web(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Form(form): Form<DeleteForm>,
) -> AppResult<Response> {
    require_member(&c)?;
    let r = reader(&state, &c).await?;
    r.check_project(id)?;
    crate::service::delete_project(&state, &r, id).await?;
    Ok(redirect_response(&headers, &safe_next(&form.next)))
}
