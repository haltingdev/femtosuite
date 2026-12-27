//! Web UI: Pages.

use super::*;

// ---- Pages ----

pub(super) async fn dashboard(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<DashboardTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let r = reader(&state, &c).await?;
    let stats = r.stats(&fmt.today()).await?;
    let overdue = state.crm.enrich(&r, r.list_overdue(&fmt.today(), 5).await?).await;
    let overdue = build_task_rows(&state, &r, overdue, "/", &fmt).await?;
    let has_overdue = !overdue.is_empty();
    let crm_up = crm_shown(&state, &r).await;
    Ok(HtmlTemplate(DashboardTemplate { tr: tr(&headers), stats, overdue, has_overdue, crm_up }))
}

pub(super) async fn projects_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<ProjectsTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let r = reader(&state, &c).await?;
    let projects =
        r.list_projects_with_task_counts().await?.into_iter().map(|p| ProjectRow::from_project(p, &r, "/projects", &fmt)).collect();
    Ok(HtmlTemplate(ProjectsTemplate { tr: tr(&headers), projects, is_member: !r.is_guest() }))
}

pub(super) async fn project_detail(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<HtmlTemplate<ProjectDetailTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    let r = reader(&state, &c).await?;
    let project = r.get_project(id).await?;
    let has_description = !project.description.is_empty();
    let params = ListTasksParams { project_id: Some(id), ..Default::default() };
    let tasks = state.crm.enrich(&r, r.list_tasks(&params).await?).await;
    let next = format!("/projects/{id}");
    let tasks = build_task_rows(&state, &r, tasks, &next, &fmt).await?;
    let crm_up = crm_shown(&state, &r).await;
    let access = access_view(&state, &r, &project).await;
    let customer = match project.crm_company_id {
        Some(id) if crm_up => state
            .crm
            .companies()
            .await
            .ok()
            .and_then(|cs| cs.into_iter().find(|c| c.id == id))
            .map(|c| c.name)
            .unwrap_or_else(|| format!("#{id}")),
        // Guests don't learn the customer: the CRM is closed to them.
        Some(_) if r.is_guest() => String::new(),
        Some(id) => format!("#{id}"),
        None => String::new(),
    };
    let budget = project.budget_minutes.map(|m| format!("{} h", super::modals::hours_text(m))).unwrap_or_default();
    Ok(HtmlTemplate(ProjectDetailTemplate { tr: tr(&headers), project, has_description, tasks, crm_up, access, customer, budget }))
}

/// Who sees `project`: names from tiny-auth's group directory (cached).
async fn access_view(state: &AppState, r: &Reader, project: &Project) -> AccessView {
    let directory = state.auth.list_groups().await.ok().flatten();
    let name = |id: i64| {
        directory.as_ref().and_then(|d| d.iter().find(|g| g.id == id)).map(|g| g.name.clone()).unwrap_or_else(|| format!("#{id}"))
    };
    AccessView {
        is_member: !r.is_guest(),
        restricted_to: project.group_ids.iter().map(|g| name(*g)).collect::<Vec<_>>().join(", "),
        groups: directory
            .as_ref()
            .map(|d| d.iter().map(|g| GroupOption { id: g.id, name: g.name.clone(), checked: project.group_ids.contains(&g.id) }).collect())
            .unwrap_or_default(),
        directory_missing: directory.is_none(),
    }
}

/// Save who sees a project: checkboxes `group_<id>`; none ticked opens
/// it to every member.
pub(super) async fn set_access_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<std::collections::HashMap<String, String>>,
) -> AppResult<Response> {
    let Some(who) = caller(&c) else {
        return Err(AppError::Unauthorized("authentication required".into()));
    };
    let groups: Vec<i64> = form.keys().filter_map(|k| k.strip_prefix("group_")?.parse().ok()).collect();
    match crate::service::set_access(&state, who, id, &groups).await {
        Ok(_) => Ok(Redirect::to(&format!("/projects/{id}")).into_response()),
        Err(crate::service::AccessError::App(e)) => Err(e),
        Err(crate::service::AccessError::Code(code, args)) => {
            Ok((StatusCode::UNPROCESSABLE_ENTITY, tr(&headers).t_code(code, &args)).into_response())
        }
    }
}

pub(super) async fn tasks_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(params): Query<ListTasksParams>,
) -> AppResult<HtmlTemplate<TasksTemplate>> {
    let fmt = Fmt::from_headers(&headers);
    params.validate().map_err(|e| AppError::bad_request(tr(&headers).t_code(e.code, &e.args)))?;
    let r = reader(&state, &c).await?;
    let tasks = state.crm.enrich(&r, r.list_tasks(&params).await?).await;
    // Back to the same filter after a save or a delete (a checked value).
    let next = params.status.as_deref().map(|s| format!("/tasks?status={s}")).unwrap_or_else(|| "/tasks".into());
    let tasks = build_task_rows(&state, &r, tasks, &next, &fmt).await?;
    let crm_up = crm_shown(&state, &r).await;
    Ok(HtmlTemplate(TasksTemplate { tr: tr(&headers), tasks, crm_up, next, status_filter: params.status.clone().unwrap_or_default() }))
}
