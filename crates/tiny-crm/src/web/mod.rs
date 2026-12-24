//! Server-rendered web UI: Askama templates, enhanced with HTMX.
//! Every form also works without JavaScript (plain POST + redirect);
//! HTMX requests get small HTML partials back instead.

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;

use crate::db;
use crate::default_deal_currency;
use crate::i18n::tr;
use crate::AppState;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_crm_api::*;
use tiny_orders_client::api::{InvoiceWithOrder, OrderWithCustomer};

mod actions;
mod common;
mod consent;
mod create;
mod forms;
mod import;
mod inbox;
mod mail;
mod mailboxes;
mod meeting;
mod modals;
mod pages;
mod settings;
mod templates;
mod views;

use actions::*;
use common::*;
pub(crate) use common::{redirect_response, SelectOption};
use consent::*;
use create::*;
use forms::*;
use import::*;
use inbox::*;
use mail::*;
use mailboxes::*;
use meeting::*;
use modals::*;
use pages::*;
use settings::*;
use templates::*;
use views::*;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(dashboard))
        .route("/search", get(search_page))
        .route("/contacts", get(contacts_page))
        .route("/contacts/{id}", get(contact_detail))
        .route("/contacts/{id}/edit", get(edit_contact).post(save_contact_edit))
        .route("/contacts/{id}/meeting-link", get(meeting_link_page).post(meeting_link_send))
        .route("/contacts/{id}/consent", get(consent_page).post(consent_save))
        .route("/contacts/new", get(new_contact).post(create_contact_web))
        .route("/contacts/import", get(import_page).post(import_upload).layer(axum::extract::DefaultBodyLimit::max(IMPORT_BODY_LIMIT)))
        .route("/contacts/import/preview", post(import_preview).layer(axum::extract::DefaultBodyLimit::max(IMPORT_BODY_LIMIT)))
        .route("/contacts/import/run", post(import_run).layer(axum::extract::DefaultBodyLimit::max(IMPORT_BODY_LIMIT)))
        .route("/web/contacts/{id}/delete", post(delete_contact_web))
        .route("/companies", get(companies_page))
        .route("/companies/new", get(new_company).post(create_company_web))
        .route("/companies/{id}", get(company_detail))
        .route("/companies/{id}/edit", get(edit_company).post(save_company_edit))
        .route("/web/companies/{id}/delete", post(delete_company_web))
        .route("/deals", get(deals_page))
        .route("/deals/{id}/edit", get(edit_deal).post(save_deal_edit))
        .route("/deals/new", get(new_deal).post(create_deal_web))
        .route("/web/deals/{id}/quotes", get(deal_quotes))
        .route("/web/deals/{id}/delete", post(delete_deal_web))
        .route("/tickets", get(tickets_page))
        .route("/tickets/{id}", get(ticket_detail))
        .route("/tickets/{id}/edit", get(edit_ticket).post(save_ticket_edit))
        .route("/tickets/new", get(new_ticket).post(create_ticket_web))
        .route("/web/tickets/{id}/delete", post(delete_ticket_web))
        .route("/web/tickets/{id}/messages", post(add_message))
        .route("/web/tickets/{id}/status", post(set_status))
        .route("/web/messages/{id}/delete", post(delete_message_web))
        .route("/web/messages/{id}/raw", get(message_raw))
        .route("/web/messages/{id}/retry", post(retry_message))
        .route("/dev/mail", get(dev_mail_page).post(dev_mail_submit))
        .route("/mailboxes", get(mailboxes_page))
        .route("/mailboxes/convert-members", post(convert_members_web))
        .route("/mailboxes/new", get(new_mailbox).post(create_mailbox_web))
        .route("/mailboxes/{id}/edit", get(edit_mailbox).post(save_mailbox_edit))
        .route("/mailboxes/{id}/delete", post(delete_mailbox_web))
        .route("/mailboxes/{id}/test", post(test_mailbox_web))
        .route("/mailboxes/{id}/fetch", post(fetch_mailbox_web))
        .route("/mailboxes/{id}/oauth/start", post(oauth_start_web))
        .route("/mailboxes/oauth/callback", get(oauth_callback_web))
        .route("/web/modal/close", get(modal_close))
        .route("/inbox", get(inbox_page))
        .route("/inbox/{id}", get(inbox_detail))
        .route("/web/inbox/nav-item", get(inbox_nav))
        .route("/web/inbox/bulk", post(bulk_web))
        .route("/web/inbox/blocked/{id}/delete", post(unblock_web))
        .route("/web/inbox/{id}/accept", post(accept_web))
        .route("/web/inbox/{id}/dismiss", post(dismiss_web))
        .route("/web/inbox/{id}/undo", post(undo_web))
        .route("/settings", get(settings_page))
        .route("/settings/categories/new", get(new_category).post(create_category_web))
        .route("/settings/categories/{id}/edit", get(edit_category).post(save_category_web))
        .route("/web/settings/categories/{id}/move", post(move_category_web))
        .route("/settings/tags/{id}/edit", get(edit_tag).post(rename_tag_web))
        .route("/web/settings/tags/{id}/merge", post(merge_tag_web))
        .route("/web/settings/tags/{id}/delete", post(delete_tag_web))
}

// ---- Template rendering ----

pub(crate) struct HtmlTemplate<T>(pub(crate) T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.get("HX-Request").and_then(|v| v.to_str().ok()).map(|v| v == "true").unwrap_or(false)
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
struct SearchTemplate {
    tr: Tr,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(headers: HeaderMap, Query(q): Query<tiny_ui::search::SearchQuery>) -> HtmlTemplate<SearchTemplate> {
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    HtmlTemplate(SearchTemplate { tr: tr(&headers), q: q.q, results })
}
