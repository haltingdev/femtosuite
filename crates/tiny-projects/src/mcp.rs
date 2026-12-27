//! MCP server (Model Context Protocol) exposing tiny-projects as tools
//! for AI assistants. Mounted at `/mcp` with the streamable HTTP transport.
//!
//! Task tools return CRM-enriched tasks, so an assistant sees e.g. the
//! contact name behind a `crm_contact_id` link.

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use tiny_auth_client::Caller;
use tiny_core::error::AppError;

use crate::access::Reader;
use crate::i18n::tr_en;
use crate::{db, AppState};
use tiny_projects_api::*;

#[derive(Clone)]
pub struct ProjectsMcp {
    state: AppState,
}

#[tool_router]
impl ProjectsMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    /// Reads as the HTTP request's caller (ADR 24, 37); none sees
    /// nothing.
    async fn reader(&self, parts: &Parts) -> Result<Reader, ErrorData> {
        Reader::new(&self.state.pool, caller(parts)).await.map_err(map_err)
    }

    async fn enriched(&self, r: &Reader, task: Task) -> TaskWithCrm {
        self.state.crm.enrich(r, vec![task]).await.into_iter().next().expect("one task")
    }

    #[tool(description = "List all projects in tiny-projects")]
    async fn list_projects(&self, Extension(parts): Extension<Parts>) -> Result<Json<Vec<Project>>, ErrorData> {
        Ok(Json(self.reader(&parts).await?.list_projects().await.map_err(map_err)?))
    }

    #[tool(description = "Create a new project in tiny-projects")]
    async fn create_project(
        &self,
        Parameters(input): Parameters<CreateProject>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Project>, ErrorData> {
        if caller(&parts).is_some_and(Caller::is_guest) {
            return Err(invalid("guests can't create projects".into()));
        }
        input.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        Ok(Json(db::create_project(&self.state.pool, &input).await.map_err(map_err)?))
    }

    #[tool(description = "Read a project together with its tasks (CRM-enriched)")]
    async fn read_project(
        &self,
        Parameters(params): Parameters<ProjectIdParam>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<ProjectWithTasks>, ErrorData> {
        let r = self.reader(&parts).await?;
        let project = r.get_project(params.project_id).await.map_err(app_err)?;
        let task_params = ListTasksParams { project_id: Some(params.project_id), ..Default::default() };
        let tasks = r.list_tasks(&task_params).await.map_err(map_err)?;
        Ok(Json(ProjectWithTasks { project, tasks: self.state.crm.enrich(&r, tasks).await }))
    }

    #[tool(
        description = "List tasks, optionally filtered by status (todo, doing, done), project_id, or CRM link (crm_contact_id, crm_deal_id). Tasks include resolved CRM contact/deal names"
    )]
    async fn list_tasks(
        &self,
        Parameters(params): Parameters<ListTasksParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Vec<TaskWithCrm>>, ErrorData> {
        params.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        let r = self.reader(&parts).await?;
        let tasks = r.list_tasks(&params).await.map_err(map_err)?;
        Ok(Json(self.state.crm.enrich(&r, tasks).await))
    }

    #[tool(
        description = "Create a new task. Status: todo, doing, done. Priority: low, normal, high. due_date format YYYY-MM-DD. Can link to a tiny-crm contact (crm_contact_id) or deal (crm_deal_id)"
    )]
    async fn create_task(
        &self,
        Parameters(mut input): Parameters<CreateTask>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<TaskWithCrm>, ErrorData> {
        input.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        let r = self.reader(&parts).await?;
        r.check_target(input.project_id).map_err(app_err)?;
        (input.crm_contact_id, input.crm_deal_id) = r.crm_links(None, input.crm_contact_id, input.crm_deal_id).map_err(app_err)?;
        let task = db::create_task(&self.state.pool, &input).await.map_err(map_err)?;
        Ok(Json(self.enriched(&r, task).await))
    }

    #[tool(description = "Set a task's status to todo, doing or done")]
    async fn set_task_status(
        &self,
        Parameters(params): Parameters<SetTaskStatusParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<TaskWithCrm>, ErrorData> {
        params.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        let r = self.reader(&parts).await?;
        r.get_task(params.task_id).await.map_err(app_err)?;
        db::set_task_status(&self.state.pool, params.task_id, &params.status).await.map_err(map_err)?;
        let task = r.get_task(params.task_id).await.map_err(app_err)?;
        Ok(Json(self.enriched(&r, task).await))
    }

    #[tool(description = "Get an overview of tiny-projects: project and task counts, including overdue tasks")]
    async fn stats(&self, Extension(parts): Extension<Parts>) -> Result<Json<Stats>, ErrorData> {
        Ok(Json(self.reader(&parts).await?.stats(&tiny_core::fmt::Fmt::server_default().today()).await.map_err(map_err)?))
    }
}

#[tool_handler(
    name = "tiny-projects",
    instructions = "Tiny Projects: projects and tasks, connected to tiny-crm. Tasks can link to CRM contacts/deals via crm_contact_id/crm_deal_id; linked names are resolved automatically. Use list_* tools to read, create_* tools to add records, and set_task_status to move tasks through todo/doing/done."
)]
impl ServerHandler for ProjectsMcp {}

fn caller(parts: &Parts) -> Option<&Caller> {
    parts.extensions.get::<Caller>()
}

fn app_err(e: AppError) -> ErrorData {
    match e {
        AppError::NotFound(_) => ErrorData::invalid_params("not found", None),
        AppError::BadRequest(m) => ErrorData::invalid_params(m, None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

fn invalid(msg: String) -> ErrorData {
    ErrorData::invalid_params(msg, None)
}

fn map_err(e: sqlx::Error) -> ErrorData {
    match e {
        sqlx::Error::RowNotFound => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}
