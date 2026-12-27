//! REST API (JSON) mounted under /api/v1.
//! Task responses are enriched with CRM display names via `CrmLink`.
//! Every read goes through [`Reader`]: callers see the projects and
//! tasks they may see (ADR 37).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Json, Router};
use tiny_auth_client::Caller;

use crate::access::Reader;
use crate::{db, service, AppState};
use tiny_core::error::{AppError, AppResult};
use tiny_core::health::HealthResponse;
use tiny_projects_api::*;

/// The caller as stored by the auth middleware.
pub type CallerExt = Option<axum::Extension<Caller>>;

pub fn caller(c: &CallerExt) -> Option<&Caller> {
    c.as_ref().map(|c| &c.0)
}

/// Project and task reads for this caller.
pub async fn reader(state: &AppState, c: &CallerExt) -> AppResult<Reader> {
    Ok(Reader::new(&state.pool, caller(c)).await?)
}

/// Guests work on tasks in projects shared with them; projects
/// themselves (create, change, delete, access) and deleting tasks are
/// for members.
pub fn require_member(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(c) if c.is_guest() => Err(AppError::Forbidden("not for guests".into())),
        Some(Caller::Public) => Err(AppError::Unauthorized("authentication required".into())),
        _ => Ok(()),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/stats", get(get_stats))
        .route("/projects", get(list_projects).post(create_project))
        .route("/projects/{id}", get(get_project).put(update_project).delete(delete_project))
        .route("/projects/{id}/access", put(set_access))
        .route("/projects/{id}/tasks", get(list_project_tasks))
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/{id}", get(get_task).put(update_task).delete(delete_task))
        .route("/tasks/{id}/status", axum::routing::post(set_task_status))
        .route("/search", get(search))
        .route("/dates", get(dates))
        .route("/commands", get(commands))
}

/// tiny-projects' part of the suite-wide search (plan search.md), as
/// the reader sees it.
pub async fn search_records(
    pool: &sqlx::SqlitePool,
    r: &Reader,
    params: &tiny_core::search::SearchParams,
) -> Result<tiny_core::search::SearchResponse, sqlx::Error> {
    let tasks = if r.sees_all() { None } else { Some(r.visible_task_ids().await?) };
    let hits = tiny_core::search::search(pool, params, "1", |kind, id| {
        Some(match kind {
            "project" if r.sees_project(id) => format!("/projects/{id}"),
            "task" if tasks.as_ref().is_none_or(|t| t.contains(&id)) => format!("/tasks/{id}/edit"),
            _ => return None,
        })
    })
    .await?;
    Ok(tiny_core::search::SearchResponse { app: "projects".into(), hits })
}

/// Projects' slash commands for the search bar (ADR 48). Guests may
/// add tasks to projects they see, but not projects.
async fn commands(c: CallerExt, Query(params): Query<tiny_core::commands::CommandsParams>) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = vec![C::new("task.new", "/tasks/new").with_title().with_arg("project_id", "projects", "project", true)];
    if require_member(&c).is_ok() {
        specs.push(C::new("project.new", "/projects/new").with_title());
    }
    specs.push(C::go("go.projects", "/projects", "nav-projects"));
    specs.push(C::go("go.tasks", "/tasks", "nav-tasks"));
    Json(tiny_ui::command_list(
        "projects",
        &[("en", crate::i18n::PROJECTS_FTL_EN), ("de", crate::i18n::PROJECTS_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

/// The suite's dates (ADR 94): open tasks on the day they are due.
async fn dates(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<tiny_core::dates::DatesParams>,
) -> AppResult<Json<tiny_core::dates::DatesResponse>> {
    use tiny_core::dates::{DatesResponse, SuiteDate, TASK};
    let (from, to) = params.window()?;
    let tasks = reader(&state, &c).await?.list_due(&from.to_string(), &to.to_string()).await?;
    let date = |t: Task| SuiteDate {
        kind: TASK.into(),
        date: t.due_date.unwrap_or_default(),
        title: t.title,
        half_day: false,
        path: Some(format!("/tasks/{}/edit", t.id)),
    };
    Ok(Json(DatesResponse { app: "projects".into(), dates: tasks.into_iter().map(date).collect() }))
}

async fn search(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<tiny_core::search::SearchParams>,
) -> AppResult<Json<tiny_core::search::SearchResponse>> {
    let r = reader(&state, &c).await?;
    Ok(Json(search_records(&state.pool, &r, &params).await?))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-projects", draining)
}

async fn get_stats(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Stats>> {
    Ok(Json(reader(&state, &c).await?.stats(&tiny_core::fmt::Fmt::server_default().today()).await?))
}

// ---- Projects ----

async fn list_projects(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<Project>>> {
    Ok(Json(reader(&state, &c).await?.list_projects().await?))
}

async fn get_project(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Project>> {
    Ok(Json(reader(&state, &c).await?.get_project(id).await?))
}

async fn create_project(State(state): State<AppState>, c: CallerExt, Json(input): Json<CreateProject>) -> AppResult<Json<Project>> {
    require_member(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    Ok(Json(db::create_project(&state.pool, &input).await?))
}

async fn list_project_tasks(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<TaskWithCrm>>> {
    let r = reader(&state, &c).await?;
    r.check_project(id)?;
    let params = ListTasksParams { project_id: Some(id), ..Default::default() };
    let tasks = r.list_tasks(&params).await?;
    Ok(Json(state.crm.enrich(&r, tasks).await))
}

async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<ProjectAccess>,
) -> AppResult<Json<Project>> {
    let Some(who) = caller(&c) else {
        return Err(AppError::Unauthorized("authentication required".into()));
    };
    match service::set_access(&state, who, id, &input.group_ids).await {
        Ok(project) => Ok(Json(project)),
        Err(service::AccessError::App(e)) => Err(e),
        Err(service::AccessError::Code(code, args)) => Err(AppError::bad_request_code(code, crate::i18n::tr_en().t_code(code, &args))),
    }
}

// ---- Tasks ----

async fn list_tasks(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<ListTasksParams>,
) -> AppResult<Json<Vec<TaskWithCrm>>> {
    params.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    let tasks = r.list_tasks(&params).await?;
    Ok(Json(state.crm.enrich(&r, tasks).await))
}

async fn enriched(state: &AppState, r: &Reader, task: Task) -> TaskWithCrm {
    state.crm.enrich(r, vec![task]).await.into_iter().next().expect("one task")
}

async fn get_task(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<TaskWithCrm>> {
    let r = reader(&state, &c).await?;
    let task = r.get_task(id).await?;
    Ok(Json(enriched(&state, &r, task).await))
}

async fn create_task(State(state): State<AppState>, c: CallerExt, Json(mut input): Json<CreateTask>) -> AppResult<Json<TaskWithCrm>> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    r.check_target(input.project_id)?;
    (input.crm_contact_id, input.crm_deal_id) = r.crm_links(None, input.crm_contact_id, input.crm_deal_id)?;
    let task = db::create_task(&state.pool, &input).await?;
    Ok(Json(enriched(&state, &r, task).await))
}

async fn set_task_status(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateTaskStatus>,
) -> AppResult<Json<TaskWithCrm>> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    r.get_task(id).await?; // 404 if hidden or missing
    db::set_task_status(&state.pool, id, &input.status).await?;
    let task = r.get_task(id).await?;
    Ok(Json(enriched(&state, &r, task).await))
}

// ---- Update / Delete ----

async fn update_task(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(mut input): Json<UpdateTask>,
) -> AppResult<Json<TaskWithCrm>> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    let current = r.get_task(id).await?; // 404 if hidden or missing
    r.check_target(input.project_id)?;
    (input.crm_contact_id, input.crm_deal_id) = r.crm_links(Some(&current), input.crm_contact_id, input.crm_deal_id)?;
    let task = db::update_task(&state.pool, id, &input).await?;
    Ok(Json(enriched(&state, &r, task).await))
}

async fn delete_task(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_member(&c)?;
    reader(&state, &c).await?.get_task(id).await?;
    db::delete_task(&state.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_project(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<UpdateProject>,
) -> AppResult<Json<Project>> {
    require_member(&c)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    let r = reader(&state, &c).await?;
    r.check_project(id)?;
    db::update_project(&state.pool, id, &input).await?;
    Ok(Json(r.get_project(id).await?))
}

async fn delete_project(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_member(&c)?;
    let r = reader(&state, &c).await?;
    r.check_project(id)?;
    service::delete_project(&state, &r, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
