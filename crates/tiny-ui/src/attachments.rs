//! "Attachments": the files tiny-files keeps for a record (plan
//! files.md step 2, ADR 45). Record pages load it lazily, like "In the
//! wiki":
//!
//! ```html
//! <div hx-get="/web/attachments?target=crm:deal:4" hx-trigger="load" hx-swap="outerHTML"></div>
//! ```
//!
//! The list comes from tiny-files' REST API, asked as the signed-in
//! user (so private folders stay private). The upload and "remove"
//! forms post **straight to tiny-files** (its public URL), so a file
//! never passes through the app showing the panel; tiny-files sends the
//! browser back to the page (`return_to`, a suite URL) with
//! `#attachments`, and with `files_error=<code>` when it refused the
//! upload, which this panel then shows.
//!
//! Nothing is shown when tiny-files isn't deployed, is down, or turns
//! the user away (guests), so a record page never breaks on it.

use askama::Template;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{resolve_locale, Locale, Tr};
use tiny_files_client::api::{human_size, Target};
use tiny_files_client::TinyFilesClient;

#[derive(Deserialize)]
pub struct AttachmentsQuery {
    /// `app:kind:id`, e.g. `crm:deal:4`.
    pub target: String,
}

pub struct Row {
    pub id: i64,
    pub name: String,
    pub open_url: String,
    pub details_url: String,
    /// Empty: no thumbnail (the file icon instead).
    pub thumb_url: String,
    /// Opens in the browser (images, PDFs): a new tab.
    pub inline: bool,
    pub size: String,
    pub meta: String,
}

#[derive(Template)]
#[template(path = "attachments.html")]
struct AttachmentsTemplate {
    tr: Tr,
    target: String,
    rows: Vec<Row>,
    upload_url: String,
    /// `{files}/attach/` (+ id + `/detach`).
    detach_base: String,
    /// tiny-files' picker for a stored document, back to this page.
    pick_url: String,
    return_to: String,
    error: String,
}

/// Upload refusals tiny-files reports back, with a message of their own.
const KNOWN_ERRORS: &[&str] = &[
    "upload-too-large",
    "upload-over-quota",
    "upload-no-file",
    "upload-broken",
    "target-invalid",
    "record-not-found",
    "record-unavailable",
    "file-locked",
];

/// The page the panel sits on: htmx sends it as `HX-Current-URL`; else
/// the `Referer`. Without any `files_error` from an earlier round.
fn current_page(headers: &HeaderMap) -> (String, Option<String>) {
    let raw = ["hx-current-url", "referer"]
        .iter()
        .find_map(|h| headers.get(*h).and_then(|v| v.to_str().ok()).filter(|v| !v.is_empty()))
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .to_string();
    let Some((base, query)) = raw.split_once('?') else {
        return (raw, None);
    };
    let mut error = None;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| match kv.strip_prefix("files_error=") {
            Some(code) => {
                error = Some(code.to_string());
                false
            }
            None => !kv.is_empty(),
        })
        .collect();
    let page = if kept.is_empty() { base.to_string() } else { format!("{base}?{}", kept.join("&")) };
    (page, error)
}

fn empty() -> Response {
    Html(String::new()).into_response()
}

/// The "Attachments" panel of a record. Mounted by [`crate::suite_routes`].
pub async fn attachments_panel(headers: HeaderMap, Query(q): Query<AttachmentsQuery>) -> Response {
    let Ok(target) = Target::parse(&q.target) else {
        return empty();
    };
    let Some(files) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "files") else {
        return empty();
    };
    if !tiny_core::availability::is_available(&files.url).await {
        return empty();
    }
    let mut client = TinyFilesClient::new(&files.url).with_http(crate::search::http().clone());
    if let Some(token) = tiny_core::web::session_token(&headers) {
        client = client.with_token(token);
    }
    let list = match client.attachments(&target).await {
        Ok(list) => list,
        Err(e) => {
            if !matches!(e, tiny_core::http::ApiError::Status { status: 401 | 403, .. }) {
                tracing::warn!("attachments of {target} from tiny-files: {e}");
            }
            return empty();
        }
    };
    let locale = resolve_locale(&headers);
    let tr = crate::suite_tr(locale);
    let fmt = Fmt::from_headers(&headers);
    let (return_to, code) = current_page(&headers);
    let error = match code.as_deref() {
        None => String::new(),
        Some("upload-too-large") => {
            let max = client.usage().await.map(|u| human_size(u.max_file_bytes, locale == Locale::De)).unwrap_or_default();
            tr.t_var("attachments-error-upload-too-large", "max", max)
        }
        // Names the quota, so an instance over it is not a riddle.
        Some("upload-over-quota") => {
            let quota = client.usage().await.ok().and_then(|u| u.quota_bytes).map(|q| human_size(q, locale == Locale::De));
            tr.t_var("attachments-error-upload-over-quota", "quota", quota.unwrap_or_default())
        }
        Some(c) if KNOWN_ERRORS.contains(&c) => tr.t(&format!("attachments-error-{c}")),
        Some(_) => tr.t("attachments-error-upload-failed"),
    };
    let public = files.public_url.trim_end_matches('/');
    let rows = list
        .into_iter()
        .map(|a| {
            let f = a.file;
            let image = matches!(f.content_type.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp");
            Row {
                open_url: format!("{public}/d/{}", f.id),
                details_url: format!("{public}/files/{}", f.id),
                thumb_url: if image { format!("{public}/t/{}", f.id) } else { String::new() },
                inline: f.content_type == "application/pdf" || f.content_type.starts_with("image/"),
                size: human_size(f.size, locale == Locale::De),
                meta: format!("{} · {}", a.attached_by, fmt.datetime(&a.attached_at)),
                id: f.id,
                name: f.name,
            }
        })
        .collect();
    let page = AttachmentsTemplate {
        tr,
        target: target.to_string(),
        rows,
        upload_url: format!("{public}/attach/upload"),
        detach_base: format!("{public}/attach/"),
        pick_url: format!(
            "{public}/attach/pick?target={}&return_to={}",
            tiny_core::web::urlencode(&target.to_string()),
            tiny_core::web::urlencode(&return_to)
        ),
        return_to,
        error,
    };
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_and_error_from_the_current_url() {
        let mut h = HeaderMap::new();
        h.insert("hx-current-url", "http://crm.test/contacts/4?tab=x&files_error=upload-too-large#attachments".parse().unwrap());
        assert_eq!(current_page(&h), ("http://crm.test/contacts/4?tab=x".into(), Some("upload-too-large".into())));
        let mut h = HeaderMap::new();
        h.insert("referer", "http://crm.test/tickets/2".parse().unwrap());
        assert_eq!(current_page(&h), ("http://crm.test/tickets/2".into(), None));
        let mut h = HeaderMap::new();
        h.insert("hx-current-url", "http://crm.test/deals/1/edit?files_error=x".parse().unwrap());
        assert_eq!(current_page(&h).0, "http://crm.test/deals/1/edit");
    }
}
