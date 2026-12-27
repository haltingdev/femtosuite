//! "Hours": what tiny-time has booked on a project or for a customer
//! (plan time-tracking.md step 4). Record pages load it lazily, like
//! "In the wiki":
//!
//! ```html
//! <div hx-get="/web/time-hours?project=12" hx-trigger="load" hx-swap="outerHTML"></div>
//! <div hx-get="/web/time-hours?company=3" hx-trigger="load" hx-swap="outerHTML"></div>
//! ```
//!
//! tiny-time answers as the signed-in user: totals of everyone, for
//! projects the user may see. Nothing is shown when tiny-time isn't
//! deployed, is down, turns the user away, or has no hours to show.

use askama::Template;
use axum::extract::Query;
use axum::http::HeaderMap;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use tiny_core::i18n::{resolve_locale, FluentArgs, Tr};
use tiny_time_api::{budget_level, format_minutes, Hours};

#[derive(Deserialize)]
pub struct HoursQuery {
    #[serde(default)]
    pub project: Option<i64>,
    #[serde(default)]
    pub company: Option<i64>,
    /// The customer's name, for the heading on a contact page.
    #[serde(default)]
    pub name: Option<String>,
}

pub struct Line {
    pub label: String,
    pub hours: String,
}

#[derive(Template)]
#[template(path = "time_hours.html")]
struct HoursTemplate {
    tr: Tr,
    heading: String,
    total: String,
    month: String,
    billable: String,
    budget: String,
    /// `near` or `over` (80 % / 100 %), or empty.
    level: &'static str,
    /// 0–100, for the bar.
    percent: i64,
    lines: Vec<Line>,
    more: usize,
    report_url: String,
}

/// Lines shown before "and n more".
const SHOWN: usize = 6;

pub async fn time_hours(headers: HeaderMap, Query(q): Query<HoursQuery>) -> Response {
    let empty = || Html(String::new()).into_response();
    let (param, filter) = match (q.project, q.company) {
        (Some(p), _) => (format!("project_id={p}"), format!("project={p}&group=task")),
        (None, Some(c)) => (format!("crm_company_id={c}"), format!("customer={c}&group=project")),
        _ => return empty(),
    };
    let Some(time) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == "time") else {
        return empty();
    };
    if !tiny_core::availability::is_available(&time.url).await {
        return empty();
    }
    let token = tiny_core::web::session_token(&headers);
    let Some(h) = crate::search::get_json::<Hours>(format!("{}/api/v1/hours?{param}", time.url), token.as_deref()).await else {
        return empty();
    };
    if h.minutes == 0 && h.budget_minutes.is_none() {
        return empty();
    }
    let tr = crate::suite_tr(resolve_locale(&headers));
    let (budget, level, percent) = match h.budget_minutes {
        Some(b) => {
            let pct = if b > 0 { h.minutes * 100 / b } else { 100 };
            let mut a = FluentArgs::new();
            a.set("used", format_minutes(h.minutes));
            a.set("budget", format_minutes(b));
            a.set("percent", pct);
            (tr.t_args("time-hours-budget-of", Some(&a)), budget_level(h.minutes, b), pct.clamp(0, 100))
        }
        None => (String::new(), "", 0),
    };
    let more = h.lines.len().saturating_sub(SHOWN);
    let heading = match q.name.as_deref().map(str::trim).filter(|n| !n.is_empty() && q.company.is_some()) {
        Some(name) => tr.t_var("time-hours-heading-customer", "name", name.to_string()),
        None => tr.t("time-hours-heading"),
    };
    let page = HoursTemplate {
        heading,
        total: format_minutes(h.minutes),
        month: format_minutes(h.month_minutes),
        billable: format_minutes(h.billable_minutes),
        budget,
        level,
        percent,
        lines: h
            .lines
            .into_iter()
            .take(SHOWN)
            .map(|l| Line {
                // tiny-time labels in its own default language; "none" is ours.
                label: if l.key == "none" {
                    tr.t(if q.project.is_some() { "time-hours-no-task" } else { "time-hours-no-project" })
                } else {
                    l.label
                },
                hours: format_minutes(l.minutes),
            })
            .collect(),
        more,
        report_url: format!("{}/reports?{filter}&from=2000-01-01&to=2099-12-31", time.public_url),
        tr,
    };
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
    }
}
