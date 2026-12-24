//! MCP server exposing tiny-files as tools for AI assistants, at `/mcp`.
//!
//! List folders and files, search by name, read text files, and the
//! attachments of records (list, attach a stored file). No upload over
//! MCP (plan files.md).

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tiny_auth_client::Caller;
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_files_api::*;

use crate::access::Reader;
use crate::{api, AppState};

/// Longest text returned by `get_file_text`, in bytes.
const MAX_TEXT: i64 = 1_000_000;

#[derive(Clone)]
pub struct FilesMcp {
    state: AppState,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct FileText {
    pub file: FileMeta,
    pub text: String,
}

#[tool_router]
impl FilesMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    #[tool(description = "List a folder's subfolders and files (name, type, size, uploader). Leave folder_id out for the top level")]
    async fn list_files(
        &self,
        Parameters(p): Parameters<ListParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Listing>, ErrorData> {
        Ok(Json(api::listing(&self.state, &reader(&parts), p.folder_id).await.map_err(app_err)?))
    }

    #[tool(description = "Search files and folders by name")]
    async fn search_files(
        &self,
        Parameters(params): Parameters<SearchParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<SearchResponse>, ErrorData> {
        Ok(Json(api::search_files(&self.state, &reader(&parts), &params).await.map_err(map_err)?))
    }

    #[tool(description = "Read the text of a text file (plain text, Markdown, CSV and the like, up to 1 MB). Other types are refused")]
    async fn get_file_text(
        &self,
        Parameters(p): Parameters<FileIdParam>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<FileText>, ErrorData> {
        let file = api::visible_file(&self.state, &reader(&parts), p.file_id).await.map_err(app_err)?;
        if !file.content_type.starts_with("text/") {
            return Err(ErrorData::invalid_params(format!("{} is not a text file ({})", file.name, file.content_type), None));
        }
        if file.size > MAX_TEXT {
            return Err(ErrorData::invalid_params(format!("{} is larger than 1 MB", file.name), None));
        }
        let bytes = self
            .state
            .store
            .get_bytes(&file.sha256)
            .await
            .map_err(|e| ErrorData::internal_error(tiny_core::mcp::internal_error(&e), None))?;
        Ok(Json(FileText { text: String::from_utf8_lossy(&bytes).into_owned(), file }))
    }

    #[tool(
        description = "List the files attached to a record, e.g. target crm:deal:4 (app:kind:id; crm contact/company/deal/ticket, projects project/task, orders order/invoice, wiki page)"
    )]
    async fn list_attachments(
        &self,
        Parameters(p): Parameters<TargetParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Attachments>, ErrorData> {
        let target = Target::parse(&p.target).map_err(|e| ErrorData::invalid_params(e.to_string(), None))?;
        if parts.extensions.get::<Caller>().is_none_or(|c| c.is_guest() || matches!(c, Caller::Public)) {
            return Err(ErrorData::invalid_params("guests can't see attachments", None));
        }
        Ok(Json(Attachments { attachments: api::attachments(&self.state, &reader(&parts), &target).await.map_err(app_err)? }))
    }

    #[tool(description = "Attach a stored file (file_id from list_files or search_files) to a record, e.g. target crm:deal:4")]
    async fn attach_file(
        &self,
        Parameters(p): Parameters<Attach>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Attachment>, ErrorData> {
        let target = p.validate().map_err(|e| ErrorData::invalid_params(e.to_string(), None))?;
        let who = parts.extensions.get::<Caller>();
        if who.is_none_or(|c| c.is_guest() || matches!(c, Caller::Public)) {
            return Err(ErrorData::invalid_params("guests can't attach files", None));
        }
        let a = crate::service::attach(&self.state, &reader(&parts), p.file_id, &target, &crate::service::author(who))
            .await
            .map_err(app_err)?;
        Ok(Json(a))
    }
}

/// The files on a record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct Attachments {
    pub attachments: Vec<Attachment>,
}

#[tool_handler(
    name = "tiny-files",
    instructions = "Tiny Files: the team's documents in folders, and files attached to records in the other apps. Use list_files to browse, search_files to find a file by name, get_file_text to read a text file, list_attachments to see a record's files and attach_file to attach a stored file to a record."
)]
impl ServerHandler for FilesMcp {}

fn map_err(e: sqlx::Error) -> ErrorData {
    match e {
        sqlx::Error::RowNotFound => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

/// Who is asking: the `Caller` on the HTTP request (ADR 24, 37); none
/// sees nothing (fail closed).
fn reader(parts: &Parts) -> Reader {
    Reader::new(parts.extensions.get::<Caller>(), &parts.headers)
}

fn app_err(e: tiny_core::error::AppError) -> ErrorData {
    match e {
        tiny_core::error::AppError::NotFound(_) => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}
