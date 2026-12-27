//! MCP server at `/mcp`: the state of the mail domains and addresses, to
//! look at only.
//! Mail itself is not offered to assistants (ADR 77, a deviation from
//! ADR 10): it is text from strangers.

use axum::http::request::Parts;
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::{Json, Parameters};
use rmcp::{tool, tool_handler, tool_router, ErrorData, ServerHandler};
use tiny_auth_client::{require_capability, Caller};
use tiny_core::error::AppError;
use tiny_mail_api::{AddressList, Domain};

use crate::{addresses, service, AppState};

#[derive(Clone)]
pub struct MailMcp {
    state: AppState,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
pub struct CheckParams {
    /// The domain's id, from list_mail_domains.
    pub id: i64,
}

fn app_err(e: AppError) -> ErrorData {
    match e {
        AppError::NotFound(m) | AppError::BadRequest(m) | AppError::Conflict(m) | AppError::Forbidden(m) | AppError::Unauthorized(m) => {
            ErrorData::invalid_params(m, None)
        }
        AppError::BadRequestCode { message, .. } => ErrorData::invalid_params(message, None),
        other => ErrorData::internal_error(tiny_core::mcp::internal_error(&other), None),
    }
}

fn manager(parts: &Parts) -> Result<(), ErrorData> {
    let caller = parts.extensions.get::<Caller>();
    require_capability(caller, "mail.domains.manage").map_err(app_err)
}

#[tool_router]
impl MailMcp {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }

    #[tool(
        description = "List the org's mail domains with their status (setup, connected, broken) and, from the last check, which DNS records are right, missing or wrong and what to set. Needs the right to set up mail domains"
    )]
    async fn list_mail_domains(&self, Extension(parts): Extension<Parts>) -> Result<Json<Vec<Domain>>, ErrorData> {
        manager(&parts)?;
        service::list(&self.state).await.map(Json).map_err(app_err)
    }

    #[tool(
        description = "List the org's email addresses created in the suite, who has each one, and how many the org may have. Needs the right to manage addresses"
    )]
    async fn list_mail_addresses(&self, Extension(parts): Extension<Parts>) -> Result<Json<AddressList>, ErrorData> {
        let caller = parts.extensions.get::<Caller>();
        require_capability(caller, "mail.addresses.manage").map_err(app_err)?;
        addresses::list(&self.state).await.map(Json).map_err(app_err)
    }

    #[tool(description = "Look up a mail domain's DNS records now and say what is right, missing or wrong. Changes no DNS record")]
    async fn check_mail_domain(
        &self,
        Parameters(p): Parameters<CheckParams>,
        Extension(parts): Extension<Parts>,
    ) -> Result<Json<Domain>, ErrorData> {
        manager(&parts)?;
        service::check(&self.state, p.id, jiff::Timestamp::now()).await.map(Json).map_err(app_err)
    }
}

#[tool_handler(
    name = "tiny-mail",
    instructions = "Tiny Mail: the org's mail domains. list_mail_domains shows them with their DNS records, check_mail_domain looks again. The records are changed at the domain's registrar, not here. list_mail_addresses shows the email addresses and who has them. Mail itself is not available here."
)]
impl ServerHandler for MailMcp {}
