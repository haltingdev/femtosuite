//! MCP server exposing tiny-time as tools for AI assistants, at `/mcp`
//! (ADR 38). Tools act as the MCP connection's caller.

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use tiny_auth_client::Caller;
use tiny_core::error::AppError;
use tiny_time_api::*;

use crate::access::Me;
use crate::names::{Names, Sight};
use crate::{clock, service, AppState};

#[derive(Clone)]
pub struct TimeMcp {
    state: AppState,
}

fn caller(parts: &Parts) -> Option<&Caller> {
    parts.extensions.get::<Caller>()
}

fn app_err(e: AppError) -> ErrorData {
    match e {
        AppError::NotFound(m) | AppError::BadRequest(m) | AppError::Conflict(m) | AppError::Forbidden(m) | AppError::Unauthorized(m) => {
            ErrorData::invalid_params(m, None)
        }
        AppError::BadRequestCode { message, .. } => ErrorData::invalid_params(message, None),
        // Another app is down: the message only names it, and it passes.
        AppError::Unavailable(m) => ErrorData::internal_error(m, None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

#[tool_router]
impl TimeMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    fn me(&self, parts: &Parts) -> Result<Me, ErrorData> {
        Me::of(caller(parts)).map_err(app_err)
    }

    async fn names(&self, parts: &Parts) -> Names {
        Names::load(&self.state, tiny_core::web::session_token(&parts.headers)).await
    }

    #[tool(
        description = "Book time for the caller, e.g. 2 h on a project. duration as typed: 1:30, 1,5, 90m, 2h 15m (a plain number is hours). date YYYY-MM-DD, default today. project_id and task_id come from tiny-projects; the project must be one the caller sees there"
    )]
    async fn log_time(
        &self,
        Parameters(p): Parameters<LogTimeParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<EntryView>, ErrorData> {
        let me = self.me(&parts)?;
        let date = p.date.clone().unwrap_or_else(|| clock::today(&clock::zone(caller(&parts))).to_string());
        let input = EntryInput {
            date,
            duration: Some(p.duration.clone()),
            description: p.description.clone(),
            project_id: p.project_id,
            task_id: p.task_id,
            billable: p.billable.unwrap_or(true),
            ..Default::default()
        };
        let sight = Sight::new(&self.state, tiny_core::web::session_token(&parts.headers));
        let entry = service::create(&self.state.pool, &me, &sight, &input).await.map_err(app_err)?;
        Ok(Json(self.names(&parts).await.view(entry)))
    }

    #[tool(
        description = "List time entries: the caller's own, or (for approvers and admins) anyone's with user_id. Filters: from and to (YYYY-MM-DD), project_id, task_id, status (open, submitted, approved, billed)"
    )]
    async fn list_time(
        &self,
        Parameters(p): Parameters<ListEntriesParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Vec<EntryView>>, ErrorData> {
        let me = self.me(&parts)?;
        let entries = service::list(&self.state.pool, &me, &p).await.map_err(app_err)?;
        let names = self.names(&parts).await;
        Ok(Json(entries.into_iter().map(|e| names.view(e)).collect()))
    }

    #[tool(
        description = "Hours between from and to (YYYY-MM-DD), grouped by project (default), task, user or day, with the billable share. Members see their own hours; approvers and admins everyone's or one user_id's"
    )]
    async fn time_report(
        &self,
        Parameters(p): Parameters<ReportParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Report>, ErrorData> {
        let me = self.me(&parts)?;
        let names = self.names(&parts).await;
        let report = service::report(&self.state.pool, &me, &p, &names, "(none)").await.map_err(app_err)?;
        Ok(Json(report))
    }
}

#[tool_handler(
    name = "tiny-time",
    instructions = "Tiny Time: time tracking. log_time books hours for the signed-in person (link them to tiny-projects with project_id and task_id), list_time lists entries, time_report sums hours over a period. Pay data is not available here."
)]
impl ServerHandler for TimeMcp {}
