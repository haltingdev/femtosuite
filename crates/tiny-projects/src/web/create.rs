//! Web UI: "Add …" forms. The Add button above each table opens the
//! same form as Edit, in a modal (HTMX) or as a full page (no JS);
//! `GET /{entity}/new` renders it, `POST /{entity}/new` creates the
//! record.

use super::*;

/// `?next=` is where to go after saving or cancelling; `project_id`
/// preselects the project ("Add task" on a project page).
#[derive(Deserialize)]
pub(super) struct NewQuery {
    pub(super) next: Option<String>,
    pub(super) project_id: Option<i64>,
    /// Prefills the name or title (the command bar's `/new task …`,
    /// ADR 48).
    pub(super) title: Option<String>,
}

fn title_of(query: &NewQuery) -> String {
    query.title.as_deref().unwrap_or("").trim().chars().take(200).collect()
}

fn next_or(next: &Option<String>, default: &str) -> String {
    safe_next(&next.clone().or_else(|| Some(default.to_string())))
}

// ---- Projects ----

fn new_project_form(
    tr: &Tr,
    draft: &CreateProject,
    status: &str,
    companies: &[(i64, String)],
    next: &str,
    in_modal: bool,
    error: String,
) -> ProjectEditForm {
    let draft = Project {
        id: 0,
        name: draft.name.clone(),
        description: draft.description.clone(),
        status: status.to_string(),
        created_at: String::new(),
        group_ids: Vec::new(),
        crm_company_id: draft.crm_company_id,
        budget_minutes: draft.budget_minutes,
    };
    let mut form = build_project_edit_form(tr, &draft, companies, next, in_modal, error);
    form.action = "/projects/new".to_string();
    form.heading = tr.t("project-new-heading");
    form.submit_label = tr.t("project-add");
    form
}

pub(super) async fn new_project(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(query): Query<NewQuery>,
) -> AppResult<Response> {
    require_member(&c)?;
    let tr = tr(&headers);
    let in_modal = is_htmx(&headers);
    let companies = crm_companies(&state).await;
    let draft = CreateProject { name: title_of(&query), ..CreateProject::default() };
    let form = new_project_form(&tr, &draft, PROJECT_STATUSES[0], &companies, &next_or(&query.next, "/projects"), in_modal, String::new());
    Ok(if in_modal {
        HtmlTemplate(ProjectEditModalTemplate { tr, form }).into_response()
    } else {
        HtmlTemplate(ProjectEditPageTemplate { tr, form }).into_response()
    })
}

pub(super) async fn create_project_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(input): Form<ProjectEditInput>,
) -> AppResult<Response> {
    require_member(&c)?;
    let tr = tr(&headers);
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let budget = parse_budget(&input.budget);
    let create = CreateProject {
        name: input.name.trim().to_string(),
        description: input.description.trim().to_string(),
        crm_company_id: parse_customer(&input.customer).flatten(),
        budget_minutes: budget.clone().ok().flatten(),
    };
    // Creating always starts as active; another status follows as a change.
    let with_status = UpdateProject {
        name: create.name.clone(),
        description: create.description.clone(),
        status: input.status.clone(),
        crm_company_id: create.crm_company_id,
        budget_minutes: create.budget_minutes,
    };
    if let Err(e) = budget.and_then(|_| create.validate()).and_then(|()| with_status.validate()) {
        let companies = crm_companies(&state).await;
        let mut form = new_project_form(&tr, &create, &input.status, &companies, &next, in_modal, tr.t_code(e.code, &e.args));
        form.budget = input.budget.clone();
        return Ok(if in_modal {
            HtmlTemplate(ProjectEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(ProjectEditPageTemplate { tr, form }).into_response()
        });
    }
    let project = db::create_project(&state.pool, &create).await?;
    if project.status != with_status.status {
        db::update_project(&state.pool, project.id, &with_status).await?;
    }
    Ok(redirect_response(&headers, &next))
}

// ---- Tasks ----

async fn new_task_form(
    state: &AppState,
    r: &Reader,
    tr: &Tr,
    draft: &Task,
    next: &str,
    in_modal: bool,
    error: String,
) -> AppResult<TaskEditForm> {
    let mut form = build_task_edit_form(state, r, tr, draft, next, in_modal, error).await?;
    form.action = "/tasks/new".to_string();
    form.attachments_target = String::new();
    form.heading = tr.t("task-new-heading");
    form.submit_label = tr.t("task-add");
    Ok(form)
}

fn blank_task(project_id: Option<i64>) -> Task {
    Task {
        id: 0,
        project_id,
        title: String::new(),
        status: TASK_STATUSES[0].to_string(),
        priority: "normal".to_string(),
        due_date: None,
        notes: String::new(),
        crm_contact_id: None,
        crm_deal_id: None,
        created_at: String::new(),
    }
}

pub(super) async fn new_task(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(query): Query<NewQuery>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let in_modal = is_htmx(&headers);
    let next = next_or(&query.next, "/tasks");
    let r = reader(&state, &c).await?;
    let mut draft = blank_task(query.project_id);
    draft.title = title_of(&query);
    let form = new_task_form(&state, &r, &tr, &draft, &next, in_modal, String::new()).await?;
    Ok(if in_modal {
        HtmlTemplate(TaskEditModalTemplate { tr, form }).into_response()
    } else {
        HtmlTemplate(TaskEditPageTemplate { tr, form }).into_response()
    })
}

pub(super) async fn create_task_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(input): Form<TaskEditInput>,
) -> AppResult<Response> {
    let tr = tr(&headers);
    let r = reader(&state, &c).await?;
    let next = safe_next(&input.next);
    let in_modal = is_htmx(&headers);
    let (crm_contact_id, crm_deal_id) =
        r.crm_links(None, parse_optional_id(&input.crm_contact_id), parse_optional_id(&input.crm_deal_id))?;
    let create = CreateTask {
        title: input.title.trim().to_string(),
        project_id: parse_optional_id(&input.project_id),
        status: input.status,
        priority: input.priority,
        due_date: input.due_date.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
        notes: input.notes.trim().to_string(),
        crm_contact_id,
        crm_deal_id,
    };
    let mut error = match create.validate() {
        Ok(()) => None,
        Err(e) => Some(tr.t_code(e.code, &e.args)),
    };
    if error.is_none() && !r.sees_task_in(create.project_id) {
        error = Some(tr.t(if create.project_id.is_none() { "task-project-required" } else { "task-project-not-found" }));
    }
    if let Some(e) = error {
        // Re-render with everything the user entered.
        let draft = Task {
            id: 0,
            project_id: create.project_id,
            title: create.title,
            status: create.status,
            priority: create.priority,
            due_date: create.due_date,
            notes: create.notes,
            crm_contact_id: create.crm_contact_id,
            crm_deal_id: create.crm_deal_id,
            created_at: String::new(),
        };
        let form = new_task_form(&state, &r, &tr, &draft, &next, in_modal, e).await?;
        return Ok(if in_modal {
            HtmlTemplate(TaskEditModalTemplate { tr, form }).into_response()
        } else {
            HtmlTemplate(TaskEditPageTemplate { tr, form }).into_response()
        });
    }
    db::create_task(&state.pool, &create).await?;
    Ok(redirect_response(&headers, &next))
}
