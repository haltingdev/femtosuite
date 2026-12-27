//! Import of an `.ics` file: choose it, see what is in it, add it. The
//! text travels in a hidden field between the second and the third page,
//! so the server keeps nothing in between.

use askama::Template;
use axum::extract::{Form, Multipart, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tiny_core::error::AppResult;
use tiny_core::fmt::display_tz;
use tiny_core::i18n::Tr;

use super::events::{calendar_options, CalendarOption};
use super::{form_error, form_status, reader, text, HtmlTemplate};
use crate::i18n::tr;
use crate::service::{self, Import};
use crate::{AppState, CallerExt};

/// Events and problems listed by name; the counts cover all of them.
const LISTED: usize = 100;

#[derive(Template)]
#[template(path = "import.html")]
struct UploadTemplate {
    tr: Tr,
    current: &'static str,
    calendars: Vec<CalendarOption>,
    max_mb: String,
    error: String,
}

struct EventRow {
    title: String,
    when: String,
    repeating: bool,
}

struct SkippedRow {
    title: String,
    reason: String,
}

#[derive(Template)]
#[template(path = "import_preview.html")]
struct PreviewTemplate {
    tr: Tr,
    current: &'static str,
    /// It has been added; otherwise it is asked.
    done: bool,
    calendar: i64,
    calendar_label: String,
    data: String,
    new: usize,
    summary: String,
    known: String,
    rows: Vec<EventRow>,
    more: String,
    skipped: Vec<SkippedRow>,
    skipped_note: String,
}

async fn upload_page(state: &AppState, c: &CallerExt, tr: Tr, calendar: Option<i64>, error: String) -> AppResult<Response> {
    let own = reader(state, c).await?.own_calendar();
    let calendars = calendar_options(state, c, &tr, calendar.or(own)).await?;
    let status = form_status(&error);
    let max_mb = (tiny_ical::MAX_FILE_BYTES / (1024 * 1024)).to_string();
    Ok((status, HtmlTemplate(UploadTemplate { tr, current: "import", calendars, max_mb, error })).into_response())
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    upload_page(&state, &c, tr(&headers), None, String::new()).await
}

/// iCalendar is UTF-8; old exports can be Latin-1.
fn decode(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|b| *b as char).collect(),
    }
}

pub async fn preview(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, mut form: Multipart) -> AppResult<Response> {
    let t = tr(&headers);
    let r = reader(&state, &c).await?;
    let (mut calendar, mut file): (Option<i64>, Option<Vec<u8>>) = (None, None);
    let too_large = t.t("ical-too-large");
    loop {
        match form.next_field().await {
            Ok(Some(field)) if field.name() == Some("calendar") => {
                calendar = field.text().await.ok().and_then(|t| t.parse().ok());
            }
            Ok(Some(field)) if field.name() == Some("file") => match field.bytes().await {
                Ok(b) => file = Some(b.to_vec()),
                Err(_) => return upload_page(&state, &c, t, calendar, too_large).await,
            },
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(_) => return upload_page(&state, &c, t, calendar, too_large).await,
        }
    }
    let Some(file) = file.filter(|f| !f.is_empty()) else {
        let error = t.t("import-no-file");
        return upload_page(&state, &c, t, calendar, error).await;
    };
    let Some(id) = calendar.or(r.own_calendar()) else {
        return Err(crate::access::calendar_not_found());
    };
    let data = decode(&file);
    match service::read_import(&state, &r, id, data.clone()).await {
        Ok(import) => result_page(&state, &c, &headers, id, import, data, false).await,
        Err(e) => {
            let error = form_error(e, &t)?;
            upload_page(&state, &c, t, Some(id), error).await
        }
    }
}

#[derive(Deserialize)]
pub struct RunForm {
    calendar: i64,
    data: String,
}

pub async fn run(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<RunForm>) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    match service::run_import(&state, &r, form.calendar, form.data).await {
        Ok(import) => result_page(&state, &c, &headers, form.calendar, import, String::new(), true).await,
        Err(e) => {
            let t = tr(&headers);
            let error = form_error(e, &t)?;
            upload_page(&state, &c, t, Some(form.calendar), error).await
        }
    }
}

async fn result_page(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    calendar: i64,
    import: Import,
    data: String,
    done: bool,
) -> AppResult<Response> {
    let (tr, zone) = (tr(headers), display_tz(headers));
    let count = |key: &str, n: usize| if n == 0 { String::new() } else { tr.t_var(key, "count", n) };
    let calendar_label =
        calendar_options(state, c, &tr, None).await?.into_iter().find(|o| o.id == calendar).map(|o| o.label).unwrap_or_default();
    let when = |e: &service::ImportedEvent| match e.when.instants(&zone) {
        Ok((start, end)) => text::when(&tr, e.when.all_day(), zone.to_datetime(start), zone.to_datetime(end)),
        Err(_) => String::new(),
    };
    let new = import.new.len();
    let page = PreviewTemplate {
        current: "import",
        done,
        calendar,
        calendar_label,
        data,
        new,
        summary: tr.t_var(if done { "import-added" } else { "import-new" }, "count", new),
        known: count("import-known", import.known),
        rows: import
            .new
            .iter()
            .take(LISTED)
            .map(|e| EventRow { title: e.title().to_string(), when: when(e), repeating: e.repeating })
            .collect(),
        more: count("import-more", new.saturating_sub(LISTED)),
        skipped_note: count("import-skipped", import.skipped.len()),
        skipped: import
            .skipped
            .into_iter()
            .take(LISTED)
            .map(|(title, e)| SkippedRow { title: if title.is_empty() { tr.t("event-untitled") } else { title }, reason: e.localized(&tr) })
            .collect(),
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn old_exports_keep_their_umlauts() {
        assert_eq!(decode("\u{feff}Büro".as_bytes()), "Büro");
        assert_eq!(decode(b"B\xfcro"), "Büro");
    }
}
