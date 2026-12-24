//! MCP server exposing the wiki as tools for AI assistants, at `/mcp`.
//!
//! Read and create, plus appending to a page (notes written by agents).
//! Changing existing text stays behind ADR 10's rule.

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_wiki_api::*;

use crate::access::Reader;
use crate::i18n::tr_en;
use crate::{api, service, AppState};

#[derive(Clone)]
pub struct WikiMcp {
    state: AppState,
}

/// Who an MCP edit is credited to: the request's caller, as in the REST
/// API and the web UI (the auth middleware runs before the tools). So a
/// person's session or token gives their e-mail; the stack secret gives
/// "stack", auth switched off "dev", and no caller at all "unknown".
fn author(parts: &Parts) -> String {
    service::author(tiny_auth_client::Caller::from_parts(parts))
}

#[tool_router]
impl WikiMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    /// Page reads as the HTTP request's caller (ADR 24, 37); none sees
    /// nothing.
    async fn reader(&self, parts: &Parts) -> Result<Reader, ErrorData> {
        Reader::new(&self.state.pool, parts.extensions.get::<tiny_auth_client::Caller>()).await.map_err(map_err)
    }

    #[tool(description = "Search wiki pages by words in their title and text. Returns pages with a snippet around the match")]
    async fn search_wiki(
        &self,
        Parameters(params): Parameters<SearchParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<SearchResponse>, ErrorData> {
        let r = self.reader(&parts).await?;
        Ok(Json(api::search_pages(&self.state, &r, &params).await.map_err(map_err)?))
    }

    #[tool(description = "List all wiki pages (titles and tree, without text)")]
    async fn list_pages(&self, Extension(parts): Extension<Parts>) -> Result<Json<Vec<PageSummary>>, ErrorData> {
        Ok(Json(self.reader(&parts).await?.list_pages().await.map_err(app_err)?))
    }

    #[tool(description = "Read a wiki page: its Markdown text and current revision id")]
    async fn read_page(&self, Parameters(p): Parameters<PageIdParam>, Extension(parts): Extension<Parts>) -> Result<Json<Page>, ErrorData> {
        Ok(Json(self.reader(&parts).await?.get_page(p.page_id).await.map_err(app_err)?))
    }

    #[tool(
        description = "Create a wiki page. body is Markdown; link records with [[crm:contact:12]], [[projects:task:7]], [[orders:order:3]], and pages with [[Page title]]. parent_id puts it under another page"
    )]
    async fn create_page(
        &self,
        Parameters(input): Parameters<CreatePage>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Page>, ErrorData> {
        input.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        if !self.reader(&parts).await?.sees_parent(input.parent_id) {
            return Err(invalid("not found".into()));
        }
        service::create(&self.state, &input, &author(&parts))
            .await
            .map(Json)
            .map_err(|e| ErrorData::internal_error(tiny_core::mcp::internal_error(&e), None))
    }

    #[tool(
        description = "Append Markdown to the end of a wiki page, as a new revision (for notes and logs). Does not change existing text"
    )]
    async fn append_to_page(
        &self,
        Parameters(p): Parameters<AppendParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Page>, ErrorData> {
        let input = AppendToPage { text: p.text, note: p.note };
        input.validate().map_err(|e| invalid(tr_en().t_code(e.code, &e.args)))?;
        let r = self.reader(&parts).await?;
        service::append(&self.state, &r, p.page_id, &input, &author(&parts)).await.map(Json).map_err(app_err)
    }
}

#[tool_handler(
    name = "tiny-wiki",
    instructions = "Tiny Wiki: the team's pages in Markdown. Use search_wiki to find pages, read_page to read one, create_page for a new page and append_to_page to add notes to an existing one. Pages link to suite records with [[crm:contact:12]]-style links."
)]
impl ServerHandler for WikiMcp {}

fn invalid(msg: String) -> ErrorData {
    ErrorData::invalid_params(msg, None)
}

fn map_err(e: sqlx::Error) -> ErrorData {
    match e {
        sqlx::Error::RowNotFound => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

fn app_err(e: tiny_core::error::AppError) -> ErrorData {
    match e {
        tiny_core::error::AppError::NotFound(_) => ErrorData::invalid_params("not found", None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}
