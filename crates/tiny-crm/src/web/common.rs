//! Web UI: shared helpers (select options, redirects).

use super::*;

/// Resolve a user-supplied `next` URL to a safe local path.
pub(super) fn safe_next(next: &Option<String>) -> String {
    next.as_deref().filter(|n| tiny_core::security::is_safe_relative_path(n)).unwrap_or("/").to_string()
}

#[derive(Clone)]
pub(crate) struct SelectOption {
    pub(crate) value: String,
    pub(crate) label: String,
    pub(crate) selected: bool,
}

/// Enum picker options (deal stage, ticket status): the option VALUE
/// stays the raw English enum value (form POST, API, DB); the LABEL is
/// the translated enum label from the shared `status-*` suite keys.
pub(super) fn opts_enum(values: &[&str], current: &str, tr: &Tr) -> Vec<SelectOption> {
    values.iter().map(|v| SelectOption { value: v.to_string(), label: tr.t_enum("status", v), selected: *v == current }).collect()
}

/// Like [`opts_enum`] with another label prefix (`priority-*`).
pub(super) fn opts_prefixed(prefix: &str, values: &[&str], current: &str, tr: &Tr) -> Vec<SelectOption> {
    values.iter().map(|v| SelectOption { value: v.to_string(), label: tr.t_enum(prefix, v), selected: *v == current }).collect()
}

/// Category picker: "no category" plus the active categories, and the
/// current one even when it was archived since (so saving keeps it).
pub(super) async fn category_options(state: &AppState, current: Option<i64>, tr: &Tr) -> AppResult<Vec<SelectOption>> {
    let mut options = vec![SelectOption { value: String::new(), label: tr.t("option-no-category"), selected: current.is_none() }];
    for c in db::list_ticket_categories(&state.pool, true).await? {
        if !c.archived || current == Some(c.id) {
            options.push(SelectOption { value: c.id.to_string(), label: c.name, selected: current == Some(c.id) });
        }
    }
    Ok(options)
}

/// "In use: a, b, c" under a tag field, so people pick existing tags;
/// empty when there are none yet. The viewer matters for ticket tags.
pub(super) async fn tag_hint(state: &AppState, viewer: &db::Viewer, scope: db::TagScope, tr: &Tr) -> AppResult<String> {
    let names: Vec<String> = db::list_tags(&state.pool, viewer, scope).await?.into_iter().take(30).map(|t| t.name).collect();
    Ok(if names.is_empty() { String::new() } else { tr.t_var("tags-in-use", "tags", names.join(", ")) })
}

/// Currency picker options: the common currencies plus the current value
/// when it is something else (e.g. a deal already in SEK stays selectable).
pub(super) fn currency_options(current: &str) -> Vec<SelectOption> {
    let current = current.trim().to_uppercase();
    let mut options: Vec<SelectOption> =
        COMMON_CURRENCIES.iter().map(|c| SelectOption { value: c.to_string(), label: c.to_string(), selected: *c == current }).collect();
    if !current.is_empty() && !COMMON_CURRENCIES.contains(&current.as_str()) {
        options.push(SelectOption { value: current.clone(), label: current, selected: true });
    }
    options
}

/// Normalize a form currency input: trimmed/uppercased, empty → server default.
pub(super) fn parse_currency(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        default_deal_currency()
    } else {
        trimmed.to_uppercase()
    }
}

/// Response that makes HTMX navigate to `url` after mutations (modal
/// saves, deletes) so every page shows fresh data. Plain requests get a 303.
pub(crate) fn redirect_response(headers: &HeaderMap, url: &str) -> Response {
    if is_htmx(headers) {
        let mut resp = String::new().into_response();
        // A URL that can't be a header value goes to the start page.
        let value = axum::http::HeaderValue::from_str(url).unwrap_or(axum::http::HeaderValue::from_static("/"));
        resp.headers_mut().insert(axum::http::HeaderName::from_static("hx-redirect"), value);
        resp
    } else {
        Redirect::to(url).into_response()
    }
}

pub(super) async fn modal_close() -> &'static str {
    ""
}

/// `path` with the filters that are set, to come back to the same list
/// after a form or a delete.
pub(super) fn with_filters(path: &str, filters: &[(&str, &str)]) -> String {
    let query: Vec<String> =
        filters.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", tiny_core::web::urlencode(v))).collect();
    if query.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", query.join("&"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_paths_are_redirect_targets() {
        for bad in ["/\\evil.example", "//evil.example", "/a\nb", "https://evil.example"] {
            assert_eq!(safe_next(&Some(bad.to_string())), "/", "{bad:?}");
        }
        assert_eq!(safe_next(&Some("/tickets?status=open&page=2".to_string())), "/tickets?status=open&page=2");
        assert_eq!(safe_next(&None), "/");
    }

    #[test]
    fn a_url_that_is_no_header_value_redirects_to_the_start_page() {
        let mut headers = HeaderMap::new();
        headers.insert("HX-Request", "true".parse().unwrap());
        assert_eq!(redirect_response(&headers, "/a\nb").headers()["hx-redirect"], "/");
        assert_eq!(redirect_response(&headers, "/tickets?x=1").headers()["hx-redirect"], "/tickets?x=1");
    }
}
