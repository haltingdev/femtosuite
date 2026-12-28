//! Server-rendered web UI (ADR 38): "My week", entries, approvals,
//! settings. Every form works without JavaScript; HTMX saves the week
//! grid as you type and swaps it in place.

use std::collections::{BTreeMap, HashMap};

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_time_api::*;

use crate::access::Me;
use crate::i18n::tr;
use crate::names::{Names, Sight};
use crate::{caller, clock, db, service, AppState, CallerExt};

mod roster;
mod swaps;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(|| async { Redirect::to("/week") }))
        .route("/week", get(week_page).post(save_week))
        .route("/week/submit", post(submit_week))
        .route("/week/withdraw", post(withdraw_week))
        .route("/timer/start", post(start_timer))
        .route("/timer/stop", post(stop_timer))
        .route("/timer/discard", post(discard_timer))
        .route("/entries", get(entries_page))
        .route("/entries/new", get(new_entry).post(create_entry))
        .route("/entries/{id}/edit", get(edit_entry).post(save_entry))
        .route("/entries/{id}/delete", post(delete_entry))
        .route("/approvals", get(approvals_page))
        .route("/approvals/{user}/{week}/approve", post(approve_week))
        .route("/approvals/{user}/{week}/return", post(return_week))
        .route("/approvals/{user}/{week}/reopen", post(reopen_week))
        .route("/settings", get(settings_page).post(save_settings))
        .route("/search", get(search_page))
        .route("/month", get(month_page))
        .route("/worktime", get(worktime_page))
        .route("/reports", get(reports_page))
        .route("/team", get(team_page))
        .route("/team/{user}", get(person_page))
        .route("/team/{user}/pay-models", post(add_pay_model))
        .route("/team/{user}/pay-models/{id}/delete", post(delete_pay_model_web))
        .route("/absences", get(absences_page).post(add_absence))
        .route("/absences/{id}/delete", post(delete_absence_web))
        .route("/team/{user}/overtime", post(add_overtime))
        .route("/team/{user}/overtime/{id}/delete", post(delete_overtime_web))
        .route("/team/{user}/{month}", get(team_statement))
        .route("/team/{user}/{month}/close", post(close_month_web))
        .route("/team/{user}/{month}/reopen", post(reopen_month_web))
        .route("/roster", get(roster::page))
        .route("/roster/publish", post(roster::publish))
        .route("/roster/shifts/new", get(roster::new_shift).post(roster::create_shift))
        .route("/roster/shifts/{id}/edit", get(roster::edit_shift).post(roster::save_shift))
        .route("/roster/shifts/{id}/delete", post(roster::delete_shift))
        .route("/roster/fill", get(roster::fill_page).post(roster::fill))
        .route("/roster/usual", get(roster::usual_page))
        .route("/roster/usual/new", get(roster::new_usual).post(roster::create_usual))
        .route("/roster/usual/{id}/edit", get(roster::edit_usual).post(roster::save_usual))
        .route("/roster/usual/{id}/delete", post(roster::delete_usual))
        .route("/roster/swaps", get(swaps::page))
        .route("/roster/swaps/offers", post(swaps::offer))
        .route("/roster/swaps/offers/{id}/withdraw", post(swaps::withdraw))
        .route("/roster/swaps/requests", post(swaps::ask))
        .route("/roster/swaps/requests/{id}/agree", post(swaps::agree))
        .route("/roster/swaps/requests/{id}/approve", post(swaps::approve))
        .route("/roster/swaps/requests/{id}/end", post(swaps::end))
        .route("/roster/positions", get(roster::positions).post(roster::add_position))
        .route("/roster/positions/{id}", post(roster::rename_position))
        .route("/roster/positions/{id}/delete", post(roster::delete_position))
        .route("/static/time.js", get(time_js))
}

struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

/// What the navigation shows.
pub struct Nav {
    pub current: &'static str,
    pub approves: bool,
    /// Everyone's pay (`time.pay.read`), and whether the org keeps track of
    /// pay at all (ADR 97).
    pub team: bool,
    pub pay: bool,
    /// The org plans shifts (ADR 99).
    pub roster: bool,
    /// The settings gear (`time.settings.manage`).
    pub settings: bool,
}

impl Nav {
    fn of(me: &Me, current: &'static str) -> Nav {
        let pay = tiny_core::features::on("time.pay");
        Nav {
            current,
            approves: me.approves,
            team: pay && me.pay_read,
            pay,
            roster: tiny_core::features::on("time.roster"),
            settings: me.settings,
        }
    }
}

fn token(headers: &HeaderMap) -> Option<String> {
    tiny_core::web::session_token(headers)
}

/// Project sight of the acting person, for bookings.
fn sight(state: &AppState, headers: &HeaderMap) -> Sight {
    Sight::new(state, token(headers))
}

pub struct SelectOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// Row keys of the week grid: `p<project>t<task>`, `-` for none.
fn row_key(project: Option<i64>, task: Option<i64>) -> String {
    let part = |v: Option<i64>| v.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
    format!("p{}t{}", part(project), part(task))
}

fn parse_row_key(key: &str) -> Option<(Option<i64>, Option<i64>)> {
    let rest = key.strip_prefix('p')?;
    let (p, t) = rest.split_once('t')?;
    let part = |s: &str| if s == "-" { Some(None) } else { s.parse().ok().map(Some) };
    Some((part(p)?, part(t)?))
}

/// "Project › Task" options for pickers (projects the reader sees).
fn work_options(names: &Names, tr: &Tr, selected: Option<(Option<i64>, Option<i64>)>) -> Vec<SelectOption> {
    let mut opts =
        vec![SelectOption { value: row_key(None, None), label: tr.t("row-no-project"), selected: selected == Some((None, None)) }];
    let mut projects: Vec<(&i64, &String)> = names.projects.iter().collect();
    projects.sort_by_key(|a| a.1.to_lowercase());
    for (pid, pname) in projects {
        opts.push(SelectOption { value: row_key(Some(*pid), None), label: pname.clone(), selected: selected == Some((Some(*pid), None)) });
        let mut tasks: Vec<(&i64, &String)> =
            names.tasks.iter().filter(|(_, (_, p))| *p == Some(*pid)).map(|(id, (t, _))| (id, t)).collect();
        tasks.sort_by_key(|a| a.1.to_lowercase());
        for (tid, title) in tasks {
            opts.push(SelectOption {
                value: row_key(Some(*pid), Some(*tid)),
                label: format!("{pname} › {title}"),
                selected: selected == Some((Some(*pid), Some(*tid))),
            });
        }
    }
    opts
}

fn row_label(names: &Names, tr: &Tr, project: Option<i64>, task: Option<i64>) -> String {
    match (names.project(project), names.task(task)) {
        (Some(p), Some(t)) => format!("{p} › {t}"),
        (Some(p), None) => p,
        (None, Some(t)) => t,
        (None, None) => tr.t("row-no-project"),
    }
}

// ---- My week ----

#[derive(Default)]
pub struct WeekQuery {
    week: Option<String>,
    /// Rows to show even without hours (`p3t-`), from "Add row".
    add: Vec<String>,
    /// Bring back last week's rows.
    copy: Option<String>,
}

impl WeekQuery {
    /// From the query string's pairs (`add` repeats, which a struct
    /// can't take).
    fn from_pairs(pairs: Vec<(String, String)>) -> WeekQuery {
        let mut q = WeekQuery::default();
        for (k, v) in pairs {
            match k.as_str() {
                "week" => q.week = Some(v),
                "add" if !v.is_empty() && !q.add.contains(&v) => q.add.push(v),
                "copy" => q.copy = Some(v),
                _ => {}
            }
        }
        q
    }
}

pub struct DayHead {
    pub date: String,
    pub weekday: String,
    pub label: String,
    pub is_today: bool,
    pub total: String,
}

pub struct Cell {
    /// Weekday and date, for the input's label.
    pub day: String,
    /// Form field name and element id.
    pub name: String,
    pub value: String,
    /// Several entries, timed entries or locked ones: not typed into.
    pub editable: bool,
    /// Link to the day's entries for a read-only cell.
    pub link: String,
    pub title: String,
}

pub struct GridRow {
    pub key: String,
    pub label: String,
    pub cells: Vec<Cell>,
    pub total: String,
}

#[derive(Template)]
#[template(path = "week.html")]
pub struct WeekTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub week: String,
    pub range: String,
    pub prev: String,
    pub next: String,
    pub this_week: String,
    pub days: Vec<DayHead>,
    pub rows: Vec<GridRow>,
    pub total: String,
    /// Target and difference for fixed-salary employees, else empty.
    pub target: String,
    /// `empty`, `open`, `submitted`, `approved`, `mixed`.
    pub status: String,
    pub can_submit: bool,
    pub can_withdraw: bool,
    /// An approver's own week is waiting: they are told someone else
    /// has to approve it.
    pub own_approval: bool,
    pub return_note: String,
    pub add_options: Vec<SelectOption>,
    pub added: Vec<String>,
    pub timer: Option<TimerView>,
    pub start_options: Vec<SelectOption>,
    /// Service types for the timer (tiny-orders); empty: no picker.
    pub service_options: Vec<SelectOption>,
    pub approval_required: bool,
    pub error: String,
    pub projects_up: bool,
    /// Past shifts of the roster without hours.
    pub shifts: Vec<PastShift>,
}

/// A shift to take over into one's hours (ADR 99).
pub struct PastShift {
    pub href: String,
    pub label: String,
    pub day: String,
    pub text: String,
}

/// The autosave answer: parts of [`WeekTemplate`], out of band.
#[derive(Template)]
#[template(path = "week_oob.html")]
pub struct WeekOobTemplate {
    pub page: WeekTemplate,
}

impl std::ops::Deref for WeekOobTemplate {
    type Target = WeekTemplate;
    fn deref(&self) -> &WeekTemplate {
        &self.page
    }
}

pub struct TimerView {
    pub label: String,
    pub description: String,
    pub since: String,
}

async fn week_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> AppResult<Response> {
    let q = WeekQuery::from_pairs(pairs);
    let page = render_week(&state, &c, &headers, &q, HashMap::new(), String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

async fn render_week(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    q: &WeekQuery,
    typed: HashMap<String, String>,
    error: String,
) -> AppResult<WeekTemplate> {
    let me = Me::of(caller(c))?;
    let user = me.own()?;
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let tz = clock::zone(caller(c));
    let today = clock::today(&tz);
    let week = q.week.clone().filter(|w| clock::week_bounds(w).is_some()).unwrap_or_else(|| clock::week_of(today));
    let (monday, sunday) = clock::week_bounds(&week).expect("checked");
    let days = clock::days(monday);
    let names = Names::load(state, token(headers)).await;
    let p = ListEntriesParams { from: Some(monday.to_string()), to: Some(sunday.to_string()), ..Default::default() };
    let entries = db::list_entries(&state.pool, Some(user), &p).await?;

    // Rows: those with entries, the ones added, and last week's on "copy".
    let mut keys: Vec<(Option<i64>, Option<i64>)> = Vec::new();
    let mut push = |k: (Option<i64>, Option<i64>)| {
        if !keys.contains(&k) {
            keys.push(k);
        }
    };
    for e in &entries {
        push((e.project_id, e.task_id));
    }
    // Rows without hours yet are only for projects the person sees:
    // nothing new is booked on the others (`Sight`).
    let offered = |k: &(Option<i64>, Option<i64>)| k.0.is_none_or(|p| names.sees_project(p));
    let mut copied: Vec<String> = Vec::new();
    if q.copy.is_some() {
        let last = clock::week_bounds(&clock::shift_week(&week, -1).unwrap_or_default());
        if let Some((m, s)) = last {
            let p = ListEntriesParams { from: Some(m.to_string()), to: Some(s.to_string()), ..Default::default() };
            for e in db::list_entries(&state.pool, Some(user), &p).await? {
                if offered(&(e.project_id, e.task_id)) {
                    push((e.project_id, e.task_id));
                    copied.push(row_key(e.project_id, e.task_id));
                }
            }
        }
    }
    for a in &q.add {
        if let Some(k) = parse_row_key(a).filter(offered) {
            push(k);
        }
    }
    // Both forms on the page carry these on, so copied rows stay when
    // another row is added.
    let mut added: Vec<String> = q.add.iter().filter(|a| parse_row_key(a).is_some_and(|k| offered(&k))).cloned().collect();
    for key in copied {
        if !added.contains(&key) {
            added.push(key);
        }
    }
    let mut rows: Vec<GridRow> = keys
        .iter()
        .map(|(project, task)| {
            let key = row_key(*project, *task);
            let mut row_total = 0;
            let cells = days
                .iter()
                .map(|d| {
                    let date = d.to_string();
                    let here: Vec<&Entry> =
                        entries.iter().filter(|e| e.date == date && e.project_id == *project && e.task_id == *task).collect();
                    let minutes: i64 = here.iter().map(|e| e.minutes).sum();
                    row_total += minutes;
                    let editable = match here.as_slice() {
                        // A new entry: only on a project the person sees.
                        [] => offered(&(*project, *task)),
                        [one] => one.status == "open" && one.start_time.is_none(),
                        _ => false,
                    };
                    let name = format!("c_{key}_{date}");
                    let value =
                        typed.get(&name).cloned().unwrap_or_else(|| if minutes > 0 { format_minutes(minutes) } else { String::new() });
                    let title = here.iter().map(|e| e.description.as_str()).filter(|d| !d.is_empty()).collect::<Vec<_>>().join(" · ");
                    Cell {
                        day: format!("{} {}", tr.t(&format!("weekday-{}", d.weekday().to_monday_one_offset())), fmt.date(&date)),
                        link: format!("/entries?from={date}&to={date}"),
                        name,
                        value,
                        editable,
                        title,
                    }
                })
                .collect();
            GridRow { label: row_label(&names, &tr, *project, *task), key, cells, total: format_minutes(row_total) }
        })
        .collect();
    rows.sort_by_key(|a| a.label.to_lowercase());
    let day_heads = days
        .iter()
        .map(|d| {
            let date = d.to_string();
            let total: i64 = entries.iter().filter(|e| e.date == date).map(|e| e.minutes).sum();
            DayHead {
                weekday: tr.t(&format!("weekday-{}", d.weekday().to_monday_one_offset())),
                label: fmt.date(&date),
                is_today: *d == today,
                total: format_minutes(total),
                date,
            }
        })
        .collect();
    let summary = service::summarize(&week, user, monday.to_string(), sunday.to_string(), &entries);
    let target = match tiny_core::features::on("time.pay") {
        true => crate::pay::week_target(&state.pool, user, monday).await?,
        false => None,
    };
    for row in rows.iter_mut() {
        for cell in row.cells.iter_mut() {
            let date = cell.name.rsplit('_').next().unwrap_or("");
            if cell.editable && db::is_closed(&state.pool, user, date).await? {
                cell.editable = false;
            }
        }
    }
    let shifts = match tiny_core::features::on("time.roster") {
        true => past_shifts(state, &me, &tr, &fmt, (monday, sunday), &entries).await?,
        false => Vec::new(),
    };
    let settings = db::settings(&state.pool).await?;
    // The start form's service picker; the autosave answer (HTMX) does
    // not show the timer, so it skips the call to tiny-orders.
    let services = if headers.get("HX-Request").is_none() { crate::service_types::load(state, token(headers)).await } else { Vec::new() };
    let timer = db::get_timer(&state.pool, user).await?.map(|t| {
        let since = t.started_at.parse::<jiff::Timestamp>().map(|ts| {
            let dt = tz.to_datetime(ts);
            format!("{:02}:{:02}", dt.hour(), dt.minute())
        });
        let mut label = row_label(&names, &tr, t.project_id, t.task_id);
        if let Some(s) = t.service_id.and_then(|id| services.iter().find(|s| s.id == id)) {
            label = format!("{label} · {}", s.name);
        }
        TimerView { label, description: t.description, since: since.unwrap_or_default() }
    });
    Ok(WeekTemplate {
        nav: Nav::of(&me, "week"),
        range: format!("{} – {}", fmt.date(&monday.to_string()), fmt.date(&sunday.to_string())),
        prev: clock::shift_week(&week, -1).unwrap_or_default(),
        next: clock::shift_week(&week, 1).unwrap_or_default(),
        this_week: clock::week_of(today),
        days: day_heads,
        rows,
        total: format_minutes(summary.minutes),
        target: target
            .map(|t| {
                tr.t_args(
                    "week-target",
                    Some(&{
                        let mut a = tiny_core::i18n::FluentArgs::new();
                        a.set("target", format_minutes(t));
                        a.set("difference", format_balance(summary.minutes - t));
                        a
                    }),
                )
            })
            .unwrap_or_default(),
        can_submit: entries.iter().any(|e| e.status == "open"),
        can_withdraw: entries.iter().any(|e| e.status == "submitted"),
        own_approval: me.approves && settings.approval_required && entries.iter().any(|e| e.status == "submitted"),
        status: summary.status,
        return_note: summary.return_note,
        add_options: work_options(&names, &tr, None),
        added,
        timer,
        start_options: work_options(&names, &tr, Some((None, None))),
        service_options: crate::service_types::options(&services, None, tr.t("service-none")),
        approval_required: settings.approval_required,
        error,
        // Switched off isn't a fault to report (ADR 97).
        projects_up: names.projects_up || !tiny_core::features::on("projects"),
        shifts,
        week,
        tr,
    })
}

async fn past_shifts(
    state: &AppState,
    me: &Me,
    tr: &Tr,
    fmt: &Fmt,
    window: (jiff::civil::Date, jiff::civil::Date),
    entries: &[Entry],
) -> AppResult<Vec<PastShift>> {
    let shifts = crate::roster::own_shifts(&state.pool, me, window).await?;
    if shifts.is_empty() {
        return Ok(Vec::new());
    }
    let now = tiny_core::fmt::tz().to_datetime(jiff::Timestamp::now());
    let positions = crate::roster::position_names(&state.pool).await?;
    let view = |s: Shift| {
        let weekday = clock::parse_date(&s.date).map(|d| crate::roster::weekday(tr, d)).unwrap_or_default();
        let details = crate::roster::details(tr, &s, &positions);
        let day = format!("{weekday}, {}", fmt.date(&s.date));
        PastShift {
            href: format!("/entries/new?shift={}&on={}", s.id, s.date),
            label: tr.t_var("week-shift-take-label", "day", day.as_str()),
            day,
            text: [crate::roster::times(tr, &s), details].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · "),
        }
    };
    Ok(crate::roster::to_take_over(shifts, entries, now).into_iter().map(view).collect())
}

/// Saves the typed cells: a new value creates, changes or (empty, 0)
/// deletes the cell's single untimed open entry.
async fn save_week(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(form): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let user = me.own()?;
    let tr = tr(&headers);
    let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
    let week = get("week").filter(|w| clock::week_bounds(w).is_some()).ok_or_else(|| AppError::bad_request("week missing"))?;
    let added = WeekQuery::from_pairs(form.clone()).add;
    let (monday, sunday) = clock::week_bounds(&week).expect("checked");
    let p = ListEntriesParams { from: Some(monday.to_string()), to: Some(sunday.to_string()), ..Default::default() };
    let entries = db::list_entries(&state.pool, Some(user), &p).await?;
    let mut typed = HashMap::new();
    let mut errors: Vec<String> = Vec::new();
    for (name, value) in &form {
        let Some(rest) = name.strip_prefix("c_") else { continue };
        let Some((key, date)) = rest.rsplit_once('_') else { continue };
        let (Some((project, task)), Some(_)) = (parse_row_key(key), clock::parse_date(date)) else { continue };
        if date < monday.to_string().as_str() || date > sunday.to_string().as_str() {
            continue;
        }
        let here: Vec<&Entry> = entries.iter().filter(|e| e.date == date && e.project_id == project && e.task_id == task).collect();
        let current: i64 = here.iter().map(|e| e.minutes).sum();
        let value = value.trim();
        let minutes = if value.is_empty() {
            0
        } else {
            match parse_duration(value) {
                Ok(m) if m <= MAX_MINUTES => m,
                Ok(_) => {
                    errors.push(tr.t("entry-duration-range"));
                    typed.insert(name.clone(), value.to_string());
                    continue;
                }
                Err(e) => {
                    errors.push(tr.t_code(e.code, &e.args));
                    typed.insert(name.clone(), value.to_string());
                    continue;
                }
            }
        };
        if minutes == current {
            continue;
        }
        match here.as_slice() {
            [] if minutes > 0 => {
                let input = EntryInput {
                    date: date.to_string(),
                    minutes: Some(minutes),
                    project_id: project,
                    task_id: task,
                    billable: project.is_some(),
                    ..Default::default()
                };
                // A project the person doesn't see (or tiny-projects
                // down): the grid says so and keeps what was typed.
                if let Err(e) = service::create(&state.pool, &me, &sight(&state, &headers), &input).await {
                    let Some(msg) = message(&headers, &e) else { return Err(e) };
                    errors.push(msg);
                    typed.insert(name.clone(), value.to_string());
                }
            }
            [one] if one.status == "open" && one.start_time.is_none() => {
                if minutes == 0 {
                    service::delete(&state.pool, &me, one.id).await?;
                } else {
                    let mut input = service::input_of(one);
                    input.minutes = Some(minutes);
                    service::update(&state.pool, &me, &sight(&state, &headers), one.id, &input).await?;
                }
            }
            _ => {}
        }
    }
    errors.dedup();
    if errors.is_empty() && headers.get("HX-Request").is_none() {
        let mut url = format!("/week?week={week}");
        for a in &added {
            url.push_str(&format!("&add={a}"));
        }
        return Ok(Redirect::to(&url).into_response());
    }
    let q = WeekQuery { week: Some(week), add: added, copy: None };
    let page = render_week(&state, &c, &headers, &q, typed, errors.join(" ")).await?;
    let status = if errors.is_empty() { StatusCode::OK } else { StatusCode::UNPROCESSABLE_ENTITY };
    if headers.get("HX-Request").is_some() {
        // HTMX swaps 422 too (see base.html): only totals, the error and
        // the submit area, so cells typed meanwhile keep their text.
        return Ok((status, HtmlTemplate(WeekOobTemplate { page })).into_response());
    }
    Ok((status, HtmlTemplate(page)).into_response())
}

#[derive(Deserialize)]
pub struct WeekForm {
    week: String,
}

async fn submit_week(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<WeekForm>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    match service::submit(&state.pool, &me, &f.week).await {
        Ok(_) => Ok(Redirect::to(&format!("/week?week={}", f.week)).into_response()),
        Err(AppError::BadRequestCode { code, .. }) => {
            let q = WeekQuery { week: Some(f.week), ..Default::default() };
            let msg = tr(&headers).t(&code);
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(render_week(&state, &c, &headers, &q, HashMap::new(), msg).await?))
                .into_response())
        }
        Err(e) => Err(e),
    }
}

async fn withdraw_week(State(state): State<AppState>, c: CallerExt, Form(f): Form<WeekForm>) -> AppResult<Redirect> {
    service::withdraw(&state.pool, &Me::of(caller(&c))?, &f.week).await?;
    Ok(Redirect::to(&format!("/week?week={}", f.week)))
}

// ---- Timer ----

#[derive(Deserialize)]
pub struct StartForm {
    #[serde(default)]
    work: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    billable: Option<String>,
    /// A tiny-orders service type; empty: none.
    #[serde(default)]
    service: String,
    #[serde(default)]
    week: String,
}

fn back_to_week(week: &str) -> Redirect {
    if clock::week_bounds(week).is_some() {
        Redirect::to(&format!("/week?week={week}"))
    } else {
        Redirect::to("/week")
    }
}

async fn start_timer(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<StartForm>) -> AppResult<Response> {
    let (project_id, task_id) = parse_row_key(&f.work).unwrap_or((None, None));
    let input = StartTimer {
        description: f.description,
        project_id,
        task_id,
        billable: f.billable.is_some(),
        service_id: crate::service_types::parse(&f.service),
    };
    match service::start_timer(&state.pool, &Me::of(caller(&c))?, &sight(&state, &headers), &input).await {
        // Conflict: one already runs, started in another tab. The week shows it.
        Ok(_) | Err(AppError::Conflict(_)) => Ok(back_to_week(&f.week).into_response()),
        Err(e) => week_error(&state, &c, &headers, f.week, e).await,
    }
}

async fn stop_timer(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<WeekForm>) -> AppResult<Response> {
    let tz = clock::zone(caller(&c));
    match service::stop_timer(&state.pool, &Me::of(caller(&c))?, &tz).await {
        // Not found: stopped in another tab. The week shows the entry.
        Ok(_) | Err(AppError::NotFound(_)) => Ok(back_to_week(&f.week).into_response()),
        Err(e) => week_error(&state, &c, &headers, f.week, e).await,
    }
}

/// The week again, with an error it can explain in place.
async fn week_error(state: &AppState, c: &CallerExt, headers: &HeaderMap, week: String, e: AppError) -> AppResult<Response> {
    let Some(msg) = message(headers, &e) else { return Err(e) };
    let q = WeekQuery { week: Some(week), ..Default::default() };
    let page = render_week(state, c, headers, &q, HashMap::new(), msg).await?;
    Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
}

async fn discard_timer(State(state): State<AppState>, c: CallerExt, Form(f): Form<WeekForm>) -> AppResult<Redirect> {
    service::discard_timer(&state.pool, &Me::of(caller(&c))?).await?;
    Ok(back_to_week(&f.week))
}

// ---- Entries ----

#[derive(Deserialize, Default)]
pub struct EntriesQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    user: Option<String>,
}

pub struct EntryRow {
    pub id: i64,
    pub date: String,
    pub times: String,
    pub person: String,
    pub work: String,
    pub description: String,
    pub duration: String,
    pub billable: bool,
    pub status: String,
    pub can_edit: bool,
    pub return_note: String,
}

#[derive(Template)]
#[template(path = "entries.html")]
pub struct EntriesTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub rows: Vec<EntryRow>,
    pub total: String,
    pub billable_total: String,
    pub from: String,
    pub to: String,
    pub status_options: Vec<SelectOption>,
    /// Approvers pick a person.
    pub people: Vec<SelectOption>,
    pub show_person: bool,
}

fn blank(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

async fn entries_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<EntriesQuery>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let today = clock::today(&clock::zone(caller(&c)));
    // Default: the last four weeks.
    let from = blank(&q.from).unwrap_or_else(|| today.checked_sub(jiff::Span::new().days(27)).unwrap_or(today).to_string());
    let to = blank(&q.to).unwrap_or_else(|| today.to_string());
    let user = blank(&q.user).and_then(|u| u.parse().ok());
    let p =
        ListEntriesParams { user_id: user, from: Some(from.clone()), to: Some(to.clone()), status: blank(&q.status), ..Default::default() };
    let entries = service::list(&state.pool, &me, &p).await?;
    let names = Names::load(&state, token(&headers)).await;
    let total: i64 = entries.iter().map(|e| e.minutes).sum();
    let billable: i64 = entries.iter().filter(|e| e.billable).map(|e| e.minutes).sum();
    let rows = entries
        .iter()
        .map(|e| EntryRow {
            id: e.id,
            date: fmt.date(&e.date),
            times: match (&e.start_time, &e.end_time) {
                (Some(s), Some(t)) => format!("{s}–{t}"),
                _ => String::new(),
            },
            person: names.user(e.user_id),
            work: row_label(&names, &tr, e.project_id, e.task_id),
            description: e.description.clone(),
            duration: format_minutes(e.minutes),
            billable: e.billable,
            status: e.status.clone(),
            can_edit: e.status == "open" && Some(e.user_id) == me.user_id,
            return_note: e.return_note.clone(),
        })
        .collect();
    let status = blank(&q.status).unwrap_or_default();
    let mut status_options = vec![SelectOption { value: String::new(), label: tr.t("filter-all"), selected: status.is_empty() }];
    status_options.extend(STATUSES.iter().map(|s| SelectOption {
        value: s.to_string(),
        label: tr.t_enum("status", s),
        selected: status == *s,
    }));
    let mut people = Vec::new();
    if me.sees_all {
        people.push(SelectOption { value: String::new(), label: tr.t("filter-everyone"), selected: user.is_none() });
        let mut all: Vec<(&i64, &String)> =
            names.users.iter().filter(|(id, _)| **id != crate::access::DEV_USER || me.user_id == Some(crate::access::DEV_USER)).collect();
        all.sort_by_key(|a| a.1.to_lowercase());
        people.extend(all.into_iter().map(|(id, n)| SelectOption { value: id.to_string(), label: n.clone(), selected: user == Some(*id) }));
    }
    Ok(HtmlTemplate(EntriesTemplate {
        nav: Nav::of(&me, "entries"),
        show_person: me.sees_all,
        rows,
        total: format_minutes(total),
        billable_total: format_minutes(billable),
        from,
        to,
        status_options,
        people,
        tr,
    })
    .into_response())
}

#[derive(Template)]
#[template(path = "entry_form.html")]
pub struct EntryFormTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub action: String,
    pub heading: String,
    pub date: String,
    pub duration: String,
    pub start_time: String,
    pub end_time: String,
    pub description: String,
    pub billable: bool,
    /// The week to go back to when a shift is taken over, else empty.
    pub shift_week: String,
    pub break_start: String,
    pub break_end: String,
    pub work_options: Vec<SelectOption>,
    /// Customer picker (tiny-crm companies), for hours without a project.
    pub customer_options: Vec<SelectOption>,
    /// Service types (tiny-orders); empty: no picker.
    pub service_options: Vec<SelectOption>,
    pub error: String,
    pub delete_action: String,
}

#[derive(Deserialize, Default)]
pub struct EntryForm {
    #[serde(default)]
    date: String,
    #[serde(default)]
    duration: String,
    #[serde(default)]
    start_time: String,
    #[serde(default)]
    end_time: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    work: String,
    /// A tiny-crm company id, for hours without a project. Absent when
    /// the form had no picker (tiny-crm down): the entry keeps its own.
    #[serde(default)]
    customer: Option<String>,
    /// A tiny-orders service type id, empty for none. Absent when the
    /// form had no picker (tiny-orders down): the entry keeps its type.
    #[serde(default)]
    service: Option<String>,
    #[serde(default)]
    billable: Option<String>,
    /// A shift is taken over (ADR 99): the form asks for its break and has
    /// no duration.
    #[serde(default)]
    from_shift: Option<String>,
    #[serde(default)]
    break_start: String,
    #[serde(default)]
    break_end: String,
}

impl EntryForm {
    /// The week of a shift that is taken over.
    fn shift_week(&self) -> Option<String> {
        self.from_shift.as_ref()?;
        Some(clock::parse_date(&self.date).map(clock::week_of).unwrap_or_default())
    }

    fn input(&self) -> EntryInput {
        let (project_id, task_id) = parse_row_key(&self.work).unwrap_or((None, None));
        EntryInput {
            date: self.date.trim().to_string(),
            duration: Some(self.duration.clone()).filter(|d| !d.trim().is_empty()),
            start_time: Some(self.start_time.clone()),
            end_time: Some(self.end_time.clone()),
            description: self.description.clone(),
            project_id,
            task_id,
            // A project's hours count for the project's customer.
            crm_company_id: if project_id.is_none() { self.customer.as_deref().and_then(|c| c.trim().parse().ok()) } else { None },
            billable: self.billable.is_some(),
            service_id: self.service.as_deref().and_then(crate::service_types::parse),
            ..Default::default()
        }
    }
}

#[allow(clippy::too_many_arguments, reason = "the form's fields and its page context")]
async fn entry_form(
    state: &AppState,
    me: &Me,
    headers: &HeaderMap,
    action: String,
    heading: String,
    form: &EntryForm,
    error: String,
    delete_action: String,
) -> EntryFormTemplate {
    let tr = tr(headers);
    let (names, services) = tokio::join!(Names::load(state, token(headers)), crate::service_types::load(state, token(headers)));
    let selected = parse_row_key(&form.work).or(Some((None, None)));
    let current_service = form.service.as_deref().and_then(crate::service_types::parse);
    let mut work_options = work_options(&names, &tr, selected);
    // An entry on a project the person no longer sees (or while
    // tiny-projects is down) keeps it: without its own option the picker
    // would fall back to "No project" and saving would move the entry.
    if let Some((project, task)) = selected.filter(|_| !work_options.iter().any(|o| o.selected)) {
        work_options.push(SelectOption { value: row_key(project, task), label: row_label(&names, &tr, project, task), selected: true });
    }
    EntryFormTemplate {
        service_options: crate::service_types::options(&services, current_service, tr.t("service-none")),
        nav: Nav::of(me, "entries"),
        work_options,
        customer_options: {
            let current: Option<i64> = form.customer.as_deref().and_then(|c| c.trim().parse().ok());
            let mut v: Vec<SelectOption> = names
                .companies
                .iter()
                .map(|(id, n)| SelectOption { value: id.to_string(), label: n.clone(), selected: current == Some(*id) })
                .collect();
            v.sort_by_key(|o| o.label.to_lowercase());
            if !v.is_empty() {
                // A customer the list doesn't have (deleted, say) stays chosen.
                if let Some(id) = current.filter(|_| !v.iter().any(|o| o.selected)) {
                    v.push(SelectOption { value: id.to_string(), label: format!("#{id}"), selected: true });
                }
                v.insert(0, SelectOption { value: String::new(), label: tr.t("entry-customer-none"), selected: current.is_none() });
            }
            v
        },
        action,
        heading,
        date: form.date.clone(),
        duration: form.duration.clone(),
        start_time: form.start_time.clone(),
        end_time: form.end_time.clone(),
        description: form.description.clone(),
        billable: form.billable.is_some(),
        shift_week: form.shift_week().unwrap_or_default(),
        break_start: form.break_start.clone(),
        break_end: form.break_end.clone(),
        error,
        delete_action,
        tr,
    }
}

/// What a form shows for an error it can explain in place.
fn message(headers: &HeaderMap, e: &AppError) -> Option<String> {
    match e {
        AppError::BadRequestCode { code, .. } => Some(tr(headers).t(code)),
        // Only a booking on a project asks another app (`Sight`).
        AppError::Unavailable(_) => Some(tr(headers).t("entry-project-unavailable")),
        // Handlers catch the other conflicts first; what is left is a closed month.
        AppError::Conflict(_) => Some(tr(headers).t("month-locked")),
        _ => None,
    }
}

#[derive(Deserialize, Default)]
pub struct NewEntryQuery {
    #[serde(default)]
    date: Option<String>,
    /// One of the caller's published shifts.
    #[serde(default)]
    shift: Option<i64>,
    /// Its day: a shift can stand in two weeks until both are published.
    #[serde(default)]
    on: Option<String>,
}

/// The form filled with a shift, for the hours really worked.
async fn shift_form(state: &AppState, me: &Me, id: i64, on: Option<&str>) -> AppResult<EntryForm> {
    let missing = || AppError::NotFound("no such shift".into());
    let day = on.and_then(clock::parse_date).filter(|_| tiny_core::features::on("time.roster")).ok_or_else(missing)?;
    let shifts = crate::roster::own_shifts(&state.pool, me, (day, day)).await?;
    let shift = shifts.into_iter().find(|s| s.id == id).ok_or_else(missing)?;
    let (break_start, break_end) = crate::roster::likely_break(&shift).unwrap_or_default();
    let position = match shift.position_id {
        Some(p) => crate::roster::position_names(&state.pool).await?.remove(&p).unwrap_or_default(),
        None => String::new(),
    };
    Ok(EntryForm {
        date: shift.date,
        start_time: shift.start_time,
        end_time: shift.end_time,
        break_start,
        break_end,
        description: position,
        work: row_key(None, None),
        from_shift: Some("on".into()),
        ..Default::default()
    })
}

async fn new_entry(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<NewEntryQuery>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    me.own()?;
    let today = clock::today(&clock::zone(caller(&c))).to_string();
    let form = match q.shift {
        Some(id) => shift_form(&state, &me, id, q.on.as_deref()).await?,
        None => EntryForm {
            date: q.date.filter(|d| check_date(d).is_ok()).unwrap_or(today),
            work: row_key(None, None),
            billable: Some("on".into()),
            ..Default::default()
        },
    };
    let heading = tr(&headers).t(if form.from_shift.is_some() { "entry-from-shift" } else { "entry-new" });
    Ok(HtmlTemplate(entry_form(&state, &me, &headers, "/entries/new".into(), heading, &form, String::new(), String::new()).await)
        .into_response())
}

async fn create_entry(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<EntryForm>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let sight = sight(&state, &headers);
    let created = match form.shift_week() {
        Some(week) => {
            let pause = (form.break_start.as_str(), form.break_end.as_str());
            service::create_around_break(&state.pool, &me, &sight, &form.input(), pause).await.map(|_| format!("/week?week={week}"))
        }
        None => service::create(&state.pool, &me, &sight, &form.input()).await.map(|e| format!("/entries?from={0}&to={0}", e.date)),
    };
    match created {
        Ok(to) => Ok(Redirect::to(&to).into_response()),
        Err(e) => match message(&headers, &e) {
            Some(msg) => {
                let heading = tr(&headers).t(if form.from_shift.is_some() { "entry-from-shift" } else { "entry-new" });
                let page = entry_form(&state, &me, &headers, "/entries/new".into(), heading, &form, msg, String::new()).await;
                Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
            }
            None => Err(e),
        },
    }
}

/// Minutes between two clock times; `None` without both.
fn clock_span(start: &Option<String>, end: &Option<String>) -> Option<i64> {
    let clock = |t: &Option<String>| t.as_deref().and_then(|t| parse_clock(t).ok());
    Some(span(clock(start)?, clock(end)?))
}

/// The length of an entry whose times were changed while the duration
/// was left as the form showed it: the new span, keeping what the old one
/// differed by (a break taken off, the timer's rounding). `None`: the form
/// says it itself.
fn minutes_after_new_times(stored: &Entry, form: &EntryForm) -> Option<i64> {
    let same = |a: &Option<String>, b: &str| a.as_deref().unwrap_or("") == b.trim();
    if form.duration.trim() != format_minutes(stored.minutes)
        || (same(&stored.start_time, &form.start_time) && same(&stored.end_time, &form.end_time))
    {
        return None;
    }
    let old = clock_span(&stored.start_time, &stored.end_time)?;
    let new = clock_span(&Some(form.start_time.clone()), &Some(form.end_time.clone()))?;
    let kept = new - (old - stored.minutes);
    Some(if (1..=MAX_MINUTES).contains(&kept) { kept } else { new })
}

async fn edit_entry(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let e = service::entry(&state.pool, &me, id).await?;
    if e.status != "open" || Some(e.user_id) != me.user_id {
        return Err(AppError::Conflict("only your own open entries can be changed".into()));
    }
    let form = EntryForm {
        date: e.date.clone(),
        duration: if clock_span(&e.start_time, &e.end_time) == Some(e.minutes) { String::new() } else { format_minutes(e.minutes) },
        start_time: e.start_time.clone().unwrap_or_default(),
        end_time: e.end_time.clone().unwrap_or_default(),
        description: e.description.clone(),
        work: row_key(e.project_id, e.task_id),
        customer: Some(e.crm_company_id.map(|c| c.to_string()).unwrap_or_default()),
        service: Some(e.service_id.map(|s| s.to_string()).unwrap_or_default()),
        billable: e.billable.then(|| "on".to_string()),
        ..Default::default()
    };
    let heading = tr(&headers).t("entry-edit");
    Ok(HtmlTemplate(
        entry_form(&state, &me, &headers, format!("/entries/{id}/edit"), heading, &form, String::new(), format!("/entries/{id}/delete"))
            .await,
    )
    .into_response())
}

async fn save_entry(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(mut form): Form<EntryForm>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let stored = service::entry(&state.pool, &me, id).await?;
    // A picker the form didn't have (tiny-orders or tiny-crm down) keeps
    // what the entry has.
    if form.service.is_none() {
        form.service = Some(stored.service_id.map(|s| s.to_string()).unwrap_or_default());
    }
    if form.customer.is_none() {
        form.customer = Some(stored.crm_company_id.map(|c| c.to_string()).unwrap_or_default());
    }
    let mut input = form.input();
    input.minutes = minutes_after_new_times(&stored, &form);
    // Set over the API only; the form doesn't show it.
    input.crm_contact_id = stored.crm_contact_id;
    if stored.status != "open" {
        // Submitted in another tab, for example: the list shows where it stands.
        return Err(AppError::Conflict("only your own open entries can be changed".into()));
    }
    match service::update(&state.pool, &me, &sight(&state, &headers), id, &input).await {
        Ok(e) => Ok(Redirect::to(&format!("/entries?from={0}&to={0}", e.date)).into_response()),
        Err(e) => match message(&headers, &e) {
            Some(msg) => {
                let heading = tr(&headers).t("entry-edit");
                let page =
                    entry_form(&state, &me, &headers, format!("/entries/{id}/edit"), heading, &form, msg, format!("/entries/{id}/delete"))
                        .await;
                Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
            }
            None => Err(e),
        },
    }
}

async fn delete_entry(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    service::delete(&state.pool, &Me::of(caller(&c))?, id).await?;
    Ok(Redirect::to("/entries"))
}

// ---- Approvals ----

pub struct WeekRow {
    pub user_id: i64,
    pub person: String,
    pub week: String,
    pub range: String,
    /// First and last day, for the link to its entries.
    pub from: String,
    pub to: String,
    pub total: String,
    pub lines: Vec<(String, String)>,
    /// The reader's own week: shown, but without approve and send back.
    pub own: bool,
}

#[derive(Template)]
#[template(path = "approvals.html")]
pub struct ApprovalsTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub pending: Vec<WeekRow>,
    pub approved: Vec<WeekRow>,
    pub approval_required: bool,
}

async fn week_rows(
    state: &AppState,
    me: &Me,
    names: &Names,
    tr: &Tr,
    fmt: &Fmt,
    weeks: Vec<(i64, String)>,
    status: &str,
) -> AppResult<Vec<WeekRow>> {
    let mut rows = Vec::new();
    for (user, week) in weeks {
        let Some((m, s)) = clock::week_bounds(&week) else { continue };
        let p = ListEntriesParams {
            user_id: Some(user),
            from: Some(m.to_string()),
            to: Some(s.to_string()),
            status: Some(status.into()),
            ..Default::default()
        };
        let entries = service::list(&state.pool, me, &p).await?;
        let mut by_work: BTreeMap<String, i64> = BTreeMap::new();
        for e in &entries {
            *by_work.entry(row_label(names, tr, e.project_id, e.task_id)).or_default() += e.minutes;
        }
        rows.push(WeekRow {
            person: names.user(user),
            own: me.is_own_week(user),
            user_id: user,
            range: format!("{} – {}", fmt.date(&m.to_string()), fmt.date(&s.to_string())),
            from: m.to_string(),
            to: s.to_string(),
            week,
            total: format_minutes(entries.iter().map(|e| e.minutes).sum()),
            lines: by_work.into_iter().map(|(k, v)| (k, format_minutes(v))).collect(),
        });
    }
    Ok(rows)
}

async fn approvals_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    me.require_approver()?;
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let names = Names::load(&state, token(&headers)).await;
    let pending = service::pending(&state.pool, &me).await?;
    let pending = week_rows(&state, &me, &names, &tr, &fmt, pending, "submitted").await?;
    // Approved weeks of the last eight weeks, for reopening (admins).
    let mut approved = Vec::new();
    if me.admin {
        let since =
            clock::today(&clock::zone(caller(&c))).checked_sub(jiff::Span::new().days(56)).map(|d| d.to_string()).unwrap_or_default();
        let mut weeks: Vec<(i64, String)> = Vec::new();
        for (user, date) in db::dates_with_status(&state.pool, "approved").await? {
            if date < since {
                continue;
            }
            if let Some(d) = clock::parse_date(&date) {
                let w = (user, clock::week_of(d));
                if !weeks.contains(&w) {
                    weeks.push(w);
                }
            }
        }
        weeks.reverse();
        approved = week_rows(&state, &me, &names, &tr, &fmt, weeks, "approved").await?;
    }
    let approval_required = db::settings(&state.pool).await?.approval_required;
    Ok(HtmlTemplate(ApprovalsTemplate { nav: Nav::of(&me, "approvals"), pending, approved, approval_required, tr }).into_response())
}

async fn approve_week(State(state): State<AppState>, c: CallerExt, Path((user, week)): Path<(i64, String)>) -> AppResult<Redirect> {
    service::approve(&state.pool, &Me::of(caller(&c))?, user, &week).await?;
    Ok(Redirect::to("/approvals"))
}

#[derive(Deserialize)]
pub struct NoteForm {
    #[serde(default)]
    note: String,
}

async fn return_week(
    State(state): State<AppState>,
    c: CallerExt,
    Path((user, week)): Path<(i64, String)>,
    Form(f): Form<NoteForm>,
) -> AppResult<Redirect> {
    service::return_week(&state.pool, &Me::of(caller(&c))?, user, &week, &f.note).await?;
    Ok(Redirect::to("/approvals"))
}

async fn reopen_week(State(state): State<AppState>, c: CallerExt, Path((user, week)): Path<(i64, String)>) -> AppResult<Redirect> {
    service::reopen(&state.pool, &Me::of(caller(&c))?, user, &week).await?;
    Ok(Redirect::to("/approvals"))
}

// ---- Settings ----

#[derive(Template)]
#[template(path = "settings.html")]
pub struct SettingsTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub approval_required: bool,
    pub rounding: Vec<SelectOption>,
    pub roster_for_everyone: bool,
    pub roster_swaps: bool,
    /// The shared settings head (`tiny_ui::settings_head`).
    pub head: String,
}

#[derive(Deserialize, Default)]
pub struct SavedQuery {
    #[serde(default)]
    saved: Option<String>,
}

async fn settings_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<SavedQuery>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    me.require_settings()?;
    let tr = tr(&headers);
    let s = db::settings(&state.pool).await?;
    let rounding = [1, 5, 6, 10, 15, 30, 60]
        .iter()
        .map(|m| SelectOption {
            value: m.to_string(),
            label: tr.t_var("settings-rounding-option", "minutes", *m),
            selected: s.rounding_minutes == *m,
        })
        .collect();
    let nav = Nav::of(&me, "settings");
    let mut sections = vec![tiny_ui::SettingsSection::new(tr.t("settings-weeks"), "#weeks")];
    if nav.roster {
        sections.push(tiny_ui::SettingsSection::new(tr.t("nav-roster"), "#roster"));
    }
    let head = tiny_ui::settings_head(&tr, &sections, q.saved.is_some(), false);
    let page = SettingsTemplate {
        nav,
        approval_required: s.approval_required,
        rounding,
        roster_for_everyone: s.roster_for_everyone,
        roster_swaps: s.roster_swaps,
        head,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

#[derive(Deserialize)]
pub struct SettingsForm {
    /// The part that was sent; the others stay as they are.
    #[serde(default)]
    part: String,
    #[serde(default)]
    approval_required: Option<String>,
    #[serde(default)]
    rounding_minutes: Option<i64>,
    #[serde(default)]
    roster_for_everyone: Option<String>,
    #[serde(default)]
    roster_swaps: Option<String>,
}

async fn save_settings(State(state): State<AppState>, c: CallerExt, Form(f): Form<SettingsForm>) -> AppResult<Redirect> {
    let mut s = db::settings(&state.pool).await?;
    if f.part == "roster" {
        s.roster_for_everyone = f.roster_for_everyone.is_some();
        s.roster_swaps = f.roster_swaps.is_some();
    } else {
        s.approval_required = f.approval_required.is_some();
        s.rounding_minutes = f.rounding_minutes.unwrap_or(s.rounding_minutes);
    }
    service::save_settings(&state.pool, &Me::of(caller(&c))?, &s).await?;
    Ok(Redirect::to("/settings?saved=1"))
}

// ---- Suite-wide search (plan search.md) ----

#[derive(Template)]
#[template(path = "search.html")]
pub struct SearchTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub q: String,
    pub results: String,
}

async fn search_page(
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<tiny_ui::search::SearchQuery>,
) -> AppResult<HtmlTemplate<SearchTemplate>> {
    let me = Me::of(caller(&c))?;
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), nav: Nav::of(&me, ""), q: q.q, results }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_keys_round_trip() {
        for k in [(None, None), (Some(3), None), (Some(3), Some(12)), (None, Some(5))] {
            assert_eq!(parse_row_key(&row_key(k.0, k.1)), Some(k));
        }
        assert_eq!(parse_row_key("x"), None);
        assert_eq!(parse_row_key("pat-"), None);
    }
}

// ---- Pay pages (step 2) ----

pub struct DayRow {
    pub label: String,
    pub target: String,
    pub worked: String,
    pub note: String,
    /// `is-off` (weekend, holiday), `is-absent`, or empty.
    pub class: &'static str,
}

/// A statement, formatted for the page.
pub struct StatementView {
    pub user_id: i64,
    pub person: String,
    pub month: String,
    pub month_label: String,
    pub prev: String,
    pub next: String,
    pub closed: bool,
    pub closed_info: String,
    pub kind: String,
    pub kind_label: String,
    pub worked: String,
    pub billable: String,
    pub pending: String,
    pub pay: String,
    pub salary: String,
    pub target: String,
    pub difference: String,
    pub counted: String,
    pub paid_out: String,
    pub opening: String,
    pub closing: String,
    pub absences: String,
    pub cost_per_hour: String,
    pub lines: Vec<(String, String)>,
    pub days: Vec<DayRow>,
    pub csv_url: String,
}

fn month_label(tr: &Tr, month: &str) -> String {
    let m: usize = month.get(5..7).and_then(|m| m.parse().ok()).unwrap_or(1);
    format!("{} {}", tr.t(&format!("month-{m}")), month.get(..4).unwrap_or(""))
}

fn days_text(d: f64, german: bool) -> String {
    let s = format!("{d}");
    if german {
        s.replace('.', ",")
    } else {
        s
    }
}

fn statement_view(s: &Statement, tr: &Tr, fmt: &Fmt) -> StatementView {
    let german = tr.lang() == "de";
    let money = |c: i64| format!("{} {}", format_amount(c, german), s.currency);
    let mut absences = Vec::new();
    for (n, key) in [(s.vacation_days, "vacation"), (s.sick_days, "sick"), (s.overtime_off_days, "overtime_off"), (s.other_days, "other")] {
        if n > 0.0 {
            absences.push(format!("{}: {}", tr.t_enum("absence", key), days_text(n, german)));
        }
    }
    if s.holidays > 0 {
        absences.push(tr.t_var("statement-holidays", "count", s.holidays));
    }
    let days = s
        .days
        .iter()
        .map(|d| {
            let date: Option<jiff::civil::Date> = d.date.parse().ok();
            let weekday = date.map(|d| d.weekday().to_monday_one_offset()).unwrap_or(1);
            let note = match (&d.holiday, &d.absence) {
                (Some(h), _) => tr.t(&format!("holiday-{h}")),
                (None, Some(a)) if d.half_day => format!("{} ({})", tr.t_enum("absence", a), tr.t("half-day")),
                (None, Some(a)) => tr.t_enum("absence", a),
                _ => String::new(),
            };
            DayRow {
                label: format!("{} {}", tr.t(&format!("weekday-{weekday}")), fmt.date(&d.date)),
                target: if d.target_minutes > 0 { format_minutes(d.target_minutes) } else { String::new() },
                worked: if d.worked_minutes > 0 { format_minutes(d.worked_minutes) } else { String::new() },
                class: if d.holiday.is_some() || weekday >= 6 {
                    "is-off"
                } else if d.absence.is_some() {
                    "is-absent"
                } else {
                    ""
                },
                note,
            }
        })
        .collect();
    let kind = s.kind.clone().unwrap_or_default();
    StatementView {
        user_id: s.user_id,
        person: s.user_name.clone(),
        month: s.month.clone(),
        month_label: month_label(tr, &s.month),
        prev: crate::pay::shift_month(&s.month, -1),
        next: crate::pay::shift_month(&s.month, 1),
        closed: s.closed,
        closed_info: match (&s.closed_by, &s.closed_at) {
            (Some(by), Some(at)) => tr.t_args(
                "month-closed-by",
                Some(&{
                    let mut a = tiny_core::i18n::FluentArgs::new();
                    a.set("by", by.clone());
                    a.set("at", fmt.datetime(at));
                    a
                }),
            ),
            _ => String::new(),
        },
        kind_label: if kind.is_empty() { tr.t("pay-none") } else { tr.t_enum("pay-kind", &kind) },
        kind,
        worked: format_minutes(s.worked_minutes),
        billable: format_minutes(s.billable_minutes),
        pending: if s.pending_minutes > 0 { format_minutes(s.pending_minutes) } else { String::new() },
        pay: s.pay_cents.map(money).unwrap_or_default(),
        salary: s.salary_cents.map(money).unwrap_or_default(),
        target: format_minutes(s.target_minutes),
        difference: format_balance(s.difference_minutes),
        counted: if s.counted_minutes != s.difference_minutes { format_balance(s.counted_minutes) } else { String::new() },
        paid_out: if s.paid_out_minutes > 0 { format_minutes(s.paid_out_minutes) } else { String::new() },
        opening: format_balance(s.opening_balance_minutes),
        closing: format_balance(s.closing_balance_minutes),
        absences: absences.join(" · "),
        cost_per_hour: s.cost_per_hour_cents.map(money).unwrap_or_default(),
        lines: s.by_project.iter().map(|l| (l.label.clone(), format_minutes(l.minutes))).collect(),
        days,
        csv_url: format!("/api/v1/statements/{}/{}/csv", s.user_id, s.month),
    }
}

async fn pay_context(state: &AppState, c: &CallerExt, headers: &HeaderMap) -> (Names, jiff::civil::Date) {
    (Names::load(state, token(headers)).await, clock::today(&clock::zone(caller(c))))
}

#[derive(Deserialize, Default)]
pub struct MonthQuery {
    #[serde(default)]
    month: Option<String>,
}

#[derive(Template)]
#[template(path = "month.html")]
pub struct MonthTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub s: StatementView,
}

/// "My month": the caller's own statement.
async fn month_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<MonthQuery>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let user = me.own()?;
    let tr = tr(&headers);
    let (names, today) = pay_context(&state, &c, &headers).await;
    let month = q.month.filter(|m| check_month(m).is_ok()).unwrap_or_else(|| today.strftime("%Y-%m").to_string());
    let ctx = crate::pay::Context { names: &names, today, no_project: tr.t("row-no-project") };
    let s = crate::pay::statement(&state.pool, &me, &ctx, user, &month).await?;
    let fmt = Fmt::from_headers(&headers);
    Ok(HtmlTemplate(MonthTemplate { nav: Nav::of(&me, "month"), s: statement_view(&s, &tr, &fmt), tr }).into_response())
}

#[derive(Deserialize, Default)]
pub struct ReportsQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    customer: Option<String>,
}

pub struct ReportLine {
    pub label: String,
    pub hours: String,
    pub billable: String,
    pub share: String,
    pub budget: String,
    pub budget_level: &'static str,
}

pub struct Preset {
    pub label: String,
    pub href: String,
    pub current: bool,
}

#[derive(Template)]
#[template(path = "reports.html")]
pub struct ReportsTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub from: String,
    pub to: String,
    pub presets: Vec<Preset>,
    pub groups: Vec<SelectOption>,
    pub people: Vec<SelectOption>,
    pub projects: Vec<SelectOption>,
    pub customers: Vec<SelectOption>,
    pub group_label: String,
    pub show_budget: bool,
    pub rows: Vec<ReportLine>,
    pub total: String,
    pub billable_total: String,
    pub share_total: String,
    pub csv_url: String,
    pub error: String,
}

fn share(part: i64, all: i64) -> String {
    if all > 0 {
        format!("{} %", part * 100 / all)
    } else {
        String::new()
    }
}

/// Reports (plan step 4): hours per project, task, customer, person or
/// day over a period, billable share and budgets, as CSV too.
async fn reports_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<ReportsQuery>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let tr = tr(&headers);
    let today = clock::today(&clock::zone(caller(&c)));
    let month_start = today.first_of_month();
    let from = blank(&q.from).unwrap_or_else(|| month_start.to_string());
    let to = blank(&q.to).unwrap_or_else(|| today.last_of_month().to_string());
    let group = blank(&q.group).filter(|g| GROUPINGS.contains(&g.as_str())).unwrap_or_else(|| "project".into());
    let user = blank(&q.user).and_then(|u| u.parse::<i64>().ok());
    let project = blank(&q.project).and_then(|u| u.parse::<i64>().ok());
    let customer = blank(&q.customer).and_then(|u| u.parse::<i64>().ok());
    let names = Names::load(&state, token(&headers)).await;
    let p = ReportParams {
        from: from.clone(),
        to: to.clone(),
        group_by: Some(group.clone()),
        user_id: user,
        project_id: project,
        crm_company_id: customer,
    };
    let (report, error) = match service::report(&state.pool, &me, &p, &names, &tr.t("report-none")).await {
        Ok(r) => (Some(r), String::new()),
        Err(AppError::BadRequestCode { code, .. }) => (None, tr.t(&code)),
        Err(AppError::Unavailable(_)) if !tiny_core::features::on("projects") => (None, tr.t("report-projects-off")),
        Err(AppError::Unavailable(_)) => (None, tr.t("report-projects-down")),
        Err(e) => return Err(e),
    };
    // Query string for presets and the CSV, keeping the filters.
    let keep = |from: &str, to: &str| {
        let mut qs = format!("from={from}&to={to}&group={group}");
        for (k, v) in [("user", user), ("project", project), ("customer", customer)] {
            if let Some(v) = v {
                qs.push_str(&format!("&{k}={v}"));
            }
        }
        qs
    };
    let monday = today.checked_sub(jiff::Span::new().days(i64::from(today.weekday().to_monday_zero_offset()))).unwrap_or(today);
    let last_month = month_start.yesterday().unwrap_or(month_start).first_of_month();
    let presets = [
        ("report-this-week", monday, monday.checked_add(jiff::Span::new().days(6)).unwrap_or(monday)),
        ("report-this-month", month_start, today.last_of_month()),
        ("report-last-month", last_month, last_month.last_of_month()),
        ("report-this-year", today.first_of_year(), today.last_of_year()),
    ]
    .into_iter()
    .map(|(key, a, b)| Preset {
        label: tr.t(key),
        href: format!("/reports?{}", keep(&a.to_string(), &b.to_string())),
        current: a.to_string() == from && b.to_string() == to,
    })
    .collect();
    let groups = GROUPINGS
        .iter()
        .map(|g| SelectOption { value: g.to_string(), label: tr.t(&format!("report-group-{g}")), selected: *g == group })
        .collect();
    let mut people = Vec::new();
    if me.sees_all {
        people.push(SelectOption { value: String::new(), label: tr.t("filter-everyone"), selected: user.is_none() });
        let mut all: Vec<(&i64, &String)> =
            names.users.iter().filter(|(id, _)| **id != crate::access::DEV_USER || me.user_id == Some(crate::access::DEV_USER)).collect();
        all.sort_by_key(|a| a.1.to_lowercase());
        people.extend(all.into_iter().map(|(id, n)| SelectOption { value: id.to_string(), label: n.clone(), selected: user == Some(*id) }));
    }
    let pick = |all: &std::collections::HashMap<i64, String>, current: Option<i64>| {
        let mut v: Vec<SelectOption> =
            all.iter().map(|(id, n)| SelectOption { value: id.to_string(), label: n.clone(), selected: current == Some(*id) }).collect();
        v.sort_by_key(|o| o.label.to_lowercase());
        if !v.is_empty() {
            v.insert(0, SelectOption { value: String::new(), label: tr.t("filter-all"), selected: current.is_none() });
        }
        v
    };
    let projects = pick(&names.projects, project);
    let customers = pick(&names.companies, customer);
    let rows = report
        .as_ref()
        .map(|r| {
            r.rows
                .iter()
                .map(|x| ReportLine {
                    label: x.label.clone(),
                    hours: format_minutes(x.minutes),
                    billable: format_minutes(x.billable_minutes),
                    share: share(x.billable_minutes, x.minutes),
                    budget: match (x.budget_used_minutes, x.budget_minutes) {
                        (Some(u), Some(b)) => tr.t_args(
                            "report-budget-of",
                            Some(&{
                                let mut a = tiny_core::i18n::FluentArgs::new();
                                a.set("used", format_minutes(u));
                                a.set("budget", format_minutes(b));
                                a.set("percent", if b > 0 { u * 100 / b } else { 100 });
                                a
                            }),
                        ),
                        _ => String::new(),
                    },
                    budget_level: match (x.budget_used_minutes, x.budget_minutes) {
                        (Some(u), Some(b)) => budget_level(u, b),
                        _ => "",
                    },
                })
                .collect()
        })
        .unwrap_or_default();
    let (total, billable) = report.as_ref().map(|r| (r.minutes, r.billable_minutes)).unwrap_or((0, 0));
    let page = ReportsTemplate {
        nav: Nav::of(&me, "reports"),
        csv_url: format!(
            "/api/v1/report/csv?from={from}&to={to}&group_by={group}{}{}{}",
            user.map(|u| format!("&user_id={u}")).unwrap_or_default(),
            project.map(|u| format!("&project_id={u}")).unwrap_or_default(),
            customer.map(|u| format!("&crm_company_id={u}")).unwrap_or_default()
        ),
        group_label: tr.t(&format!("report-group-{group}")),
        show_budget: group == "project",
        from,
        to,
        presets,
        groups,
        people,
        projects,
        customers,
        rows,
        total: format_minutes(total),
        billable_total: format_minutes(billable),
        share_total: share(billable, total),
        error,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

#[derive(Deserialize, Default)]
pub struct WorktimeQuery {
    #[serde(default)]
    month: Option<String>,
    #[serde(default)]
    user: Option<i64>,
}

pub struct WorkRow {
    pub label: String,
    pub class: &'static str,
    pub start: String,
    pub end: String,
    pub breaks: String,
    pub worked: String,
    pub rest: String,
    pub note: String,
    pub warnings: Vec<String>,
}

#[derive(Template)]
#[template(path = "worktime.html")]
pub struct WorktimeTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub user_id: i64,
    pub person: String,
    pub own: bool,
    pub people: Vec<SelectOption>,
    pub month: String,
    pub month_label: String,
    pub prev: String,
    pub next: String,
    pub worked: String,
    pub warning_days: i64,
    pub warning_class: &'static str,
    pub rows: Vec<WorkRow>,
    pub csv_url: String,
}

/// The working-time sheet with the ArbZG checks (plan step 3): one's
/// own, or anyone's for approvers and `time.pay.read`.
async fn worktime_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<WorktimeQuery>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let own = me.own()?;
    let user = q.user.unwrap_or(own);
    let tr = tr(&headers);
    let (names, today) = pay_context(&state, &c, &headers).await;
    let month = q.month.filter(|m| check_month(m).is_ok()).unwrap_or_else(|| today.strftime("%Y-%m").to_string());
    let ws = crate::worktime::load(&state.pool, &me, &names, user, &month).await?;
    let fmt = Fmt::from_headers(&headers);
    let people = if me.approves || me.pay_read {
        let mut ids = db::known_users(&state.pool).await?;
        if !ids.contains(&own) {
            ids.push(own);
        }
        let mut v: Vec<SelectOption> =
            ids.into_iter().map(|id| SelectOption { value: id.to_string(), label: names.user(id), selected: id == user }).collect();
        v.sort_by_key(|o| o.label.to_lowercase());
        v
    } else {
        Vec::new()
    };
    let rows = ws
        .days
        .iter()
        .map(|d| {
            let date: Option<jiff::civil::Date> = d.date.parse().ok();
            let weekday = date.map(|d| d.weekday().to_monday_one_offset()).unwrap_or(1);
            let opt = |m: i64| if m > 0 { format_minutes(m) } else { String::new() };
            WorkRow {
                label: format!("{} {}", tr.t(&format!("weekday-{weekday}")), fmt.date(&d.date)),
                class: if !d.warnings.is_empty() {
                    "is-warn"
                } else if d.holiday.is_some() || weekday >= 6 {
                    "is-off"
                } else {
                    ""
                },
                start: d.start.clone().unwrap_or_default(),
                end: d.end.clone().unwrap_or_default(),
                breaks: opt(d.break_minutes),
                worked: opt(d.worked_minutes),
                rest: d.rest_minutes.map(format_minutes).unwrap_or_default(),
                note: d.holiday.as_ref().map(|h| tr.t(&format!("holiday-{h}"))).unwrap_or_default(),
                warnings: d.warnings.iter().map(|w| tr.t(w)).collect(),
            }
        })
        .collect();
    let page = WorktimeTemplate {
        nav: Nav::of(&me, "worktime"),
        user_id: user,
        person: ws.user_name.clone(),
        own: user == own,
        people,
        month_label: month_label(&tr, &month),
        prev: crate::pay::shift_month(&month, -1),
        next: crate::pay::shift_month(&month, 1),
        worked: format_minutes(ws.worked_minutes),
        warning_days: ws.warning_days,
        warning_class: if ws.warning_days > 0 { "is-key" } else { "" },
        rows,
        csv_url: format!("/api/v1/worktime/{user}/{month}/csv"),
        month,
        tr,
    };
    Ok(HtmlTemplate(page).into_response())
}

pub struct TeamRow {
    pub user_id: i64,
    pub person: String,
    pub model: String,
    pub balance: String,
    pub last_closed: String,
}

#[derive(Template)]
#[template(path = "team.html")]
pub struct TeamTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub rows: Vec<TeamRow>,
    pub last_month: String,
}

fn model_summary(m: &PayModel, tr: &Tr) -> String {
    let german = tr.lang() == "de";
    match m.kind.as_str() {
        "hourly" => {
            tr.t_var("pay-summary-hourly", "rate", format!("{} {}", format_amount(m.hourly_rate_cents.unwrap_or(0), german), m.currency))
        }
        _ => tr.t_args(
            "pay-summary-fixed",
            Some(&{
                let mut a = tiny_core::i18n::FluentArgs::new();
                a.set("salary", format!("{} {}", format_amount(m.monthly_salary_cents.unwrap_or(0), german), m.currency));
                a.set("hours", format_minutes(m.weekly_minutes.unwrap_or(0)));
                a
            }),
        ),
    }
}

async fn team_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    me.require_pay_read()?;
    let tr = tr(&headers);
    let (names, today) = pay_context(&state, &c, &headers).await;
    let ctx = crate::pay::Context { names: &names, today, no_project: tr.t("row-no-project") };
    let team = crate::pay::team(&state.pool, &me, &ctx).await?;
    let rows = team
        .iter()
        .map(|t| TeamRow {
            user_id: t.user_id,
            person: t.user_name.clone(),
            model: t.model.as_ref().map(|m| model_summary(m, &tr)).unwrap_or_else(|| tr.t("pay-none")),
            balance: t.balance_minutes.map(format_balance).unwrap_or_default(),
            last_closed: t.last_closed.as_deref().map(|m| month_label(&tr, m)).unwrap_or_default(),
        })
        .collect();
    let last_month = month_label(&tr, &crate::pay::shift_month(&today.strftime("%Y-%m").to_string(), -1));
    Ok(HtmlTemplate(TeamTemplate { nav: Nav::of(&me, "team"), rows, last_month, tr }).into_response())
}

pub struct ModelRow {
    pub id: i64,
    pub valid_from: String,
    pub summary: String,
    pub days: String,
    pub state: String,
    pub cap: String,
}

pub struct AbsenceRow {
    pub id: i64,
    pub date: String,
    pub kind: String,
    pub note: String,
}

pub struct BookingRow {
    pub id: i64,
    pub month: String,
    pub hours: String,
    pub note: String,
}

pub struct MonthRow {
    pub month: String,
    pub label: String,
    pub closed: bool,
    pub balance: String,
}

#[derive(Template)]
#[template(path = "person.html")]
pub struct PersonTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub user_id: i64,
    pub person: String,
    pub can_edit: bool,
    pub error: String,
    pub models: Vec<ModelRow>,
    pub bookings: Vec<BookingRow>,
    pub months: Vec<MonthRow>,
    /// The two forms: what was typed, or where they start.
    pub pay: PayModelForm,
    pub overtime: OvertimeForm,
    pub states: Vec<SelectOption>,
    pub weekdays: Vec<SelectOption>,
}

async fn person_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(user): Path<i64>) -> AppResult<Response> {
    let page = render_person(&state, &c, &headers, user, PersonTyped::default(), String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

/// What was typed into the form that was refused.
#[derive(Default)]
struct PersonTyped {
    pay: Option<PayModelForm>,
    overtime: Option<OvertimeForm>,
}

async fn render_person(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    user: i64,
    typed: PersonTyped,
    error: String,
) -> AppResult<PersonTemplate> {
    let me = Me::of(caller(c))?;
    me.require_pay_read()?;
    me.read_pay(user)?;
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let (names, today) = pay_context(state, c, headers).await;
    let models = db::pay_models(&state.pool, user).await?;
    let state_name = |code: &str| STATES.iter().find(|(c, _)| *c == code).map(|(_, n)| n.to_string()).unwrap_or_else(|| tr.t("state-none"));
    let model_rows = models
        .iter()
        .rev()
        .map(|m| ModelRow {
            id: m.id,
            valid_from: fmt.date(&m.valid_from),
            summary: model_summary(m, &tr),
            days: m
                .working_days
                .chars()
                .filter_map(|d| d.to_digit(10))
                .map(|d| tr.t(&format!("weekday-{d}")))
                .collect::<Vec<_>>()
                .join(" "),
            state: state_name(&m.state),
            cap: m.overtime_cap_minutes.map(format_minutes).unwrap_or_default(),
        })
        .collect();
    let bookings = db::overtime_bookings(&state.pool, user)
        .await?
        .into_iter()
        .map(|b| BookingRow { id: b.id, month: month_label(&tr, &b.month), hours: format_minutes(b.minutes), note: b.note })
        .collect();
    // The last twelve months, newest first.
    let this_month = today.strftime("%Y-%m").to_string();
    let mut months = Vec::new();
    for i in 0..12 {
        let m = crate::pay::shift_month(&this_month, -i);
        let stored = db::closed_month(&state.pool, user, &m).await?;
        let balance = stored
            .as_ref()
            .and_then(|(json, _, _)| serde_json::from_str::<Statement>(json).ok())
            .filter(|s| s.kind.as_deref() == Some("fixed"))
            .map(|s| format_balance(s.closing_balance_minutes))
            .unwrap_or_default();
        months.push(MonthRow { label: month_label(&tr, &m), closed: stored.is_some(), balance, month: m });
    }
    let current = crate::pay::model_on(&models, &today.to_string());
    let pay = typed.pay.unwrap_or_else(|| PayModelForm {
        valid_from: today.to_string(),
        kind: "fixed".into(),
        currency: current.map(|m| m.currency.clone()).unwrap_or_else(tiny_core::org::default_currency),
        state: current.map(|m| m.state.clone()).unwrap_or_default(),
        days: current.map(|m| m.working_days.clone()).unwrap_or_else(|| "12345".into()),
        ..Default::default()
    });
    let overtime = typed.overtime.unwrap_or_else(|| OvertimeForm { month: this_month, ..Default::default() });
    let mut states = vec![SelectOption { value: String::new(), label: tr.t("state-none"), selected: pay.state.is_empty() }];
    states.extend(STATES.iter().map(|(code, name)| SelectOption {
        value: code.to_string(),
        label: name.to_string(),
        selected: pay.state == *code,
    }));
    Ok(PersonTemplate {
        nav: Nav::of(&me, "team"),
        user_id: user,
        person: names.user(user),
        can_edit: me.admin,
        error,
        models: model_rows,
        bookings,
        months,
        states,
        weekdays: (1..=7)
            .map(|d| SelectOption {
                value: d.to_string(),
                label: tr.t(&format!("weekday-{d}")),
                selected: pay.days.contains(char::from(b'0' + d as u8)),
            })
            .collect(),
        pay,
        overtime,
        tr,
    })
}

/// What a failed form says about it; other errors stay errors.
fn form_error(headers: &HeaderMap, e: AppError) -> AppResult<String> {
    match &e {
        AppError::BadRequestCode { .. } => Ok(e.localized(&tr(headers))),
        AppError::Conflict(_) => Ok(tr(headers).t("month-locked")),
        _ => Err(e),
    }
}

/// A failed form on the person page: the page again with the message.
async fn person_error(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    user: i64,
    typed: PersonTyped,
    e: AppError,
) -> AppResult<Response> {
    let page = render_person(state, c, headers, user, typed, form_error(headers, e)?).await?;
    Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
}

#[derive(Default)]
pub struct PayModelForm {
    valid_from: String,
    kind: String,
    amount: String,
    currency: String,
    weekly_hours: String,
    state: String,
    cap: String,
    /// ISO weekdays, such as `12345`.
    days: String,
}

async fn add_pay_model(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(user): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let get = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut days: Vec<String> = pairs.iter().filter(|(n, _)| n == "day").map(|(_, v)| v.clone()).collect();
    days.sort();
    let f = PayModelForm {
        days: days.concat(),
        valid_from: get("valid_from"),
        kind: get("kind"),
        amount: get("amount"),
        currency: get("currency"),
        weekly_hours: get("weekly_hours"),
        state: get("state"),
        cap: get("cap"),
    };
    let parsed = (|| -> Result<PayModelInput, ValidationError> {
        let amount = parse_amount(&f.amount)?;
        let blank = |s: &str| s.trim().is_empty();
        Ok(PayModelInput {
            user_id: user,
            valid_from: f.valid_from.trim().to_string(),
            kind: f.kind.clone(),
            currency: if blank(&f.currency) { tiny_core::org::default_currency() } else { f.currency.trim().to_uppercase() },
            hourly_rate_cents: (f.kind == "hourly").then_some(amount),
            monthly_salary_cents: (f.kind == "fixed").then_some(amount),
            weekly_minutes: if blank(&f.weekly_hours) { None } else { Some(parse_duration(&f.weekly_hours)?) },
            working_days: f.days.clone(),
            state: f.state.clone(),
            overtime_cap_minutes: if blank(&f.cap) { None } else { Some(parse_duration(&f.cap)?) },
        })
    })();
    let result = match parsed {
        Ok(input) => crate::pay::add_pay_model(&state.pool, &me, &input).await.map(|_| ()),
        Err(e) => Err(crate::i18n::validation_err(e)),
    };
    match result {
        Ok(()) => Ok(Redirect::to(&format!("/team/{user}")).into_response()),
        Err(e) => person_error(&state, &c, &headers, user, PersonTyped { pay: Some(f), ..Default::default() }, e).await,
    }
}

async fn delete_pay_model_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, id)): Path<(i64, i64)>,
) -> AppResult<Response> {
    match crate::pay::delete_pay_model(&state.pool, &Me::of(caller(&c))?, id).await {
        Ok(()) => Ok(Redirect::to(&format!("/team/{user}")).into_response()),
        Err(e) => person_error(&state, &c, &headers, user, PersonTyped::default(), e).await,
    }
}

// ---- Absences ----
//
// A page of their own and not part of the person page: the calendar and the
// booking pages need them, whether the org keeps track of pay or not
// (ADR 97).

#[derive(Template)]
#[template(path = "absences.html")]
pub struct AbsencesTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub user_id: i64,
    pub person: String,
    pub own: bool,
    /// Who else may be looked at; empty without `time.pay.read`.
    pub people: Vec<SelectOption>,
    pub can_edit: bool,
    pub error: String,
    pub absences: Vec<AbsenceRow>,
    pub year: i16,
    pub prev_year: i16,
    pub next_year: i16,
    /// The form: what was typed, or where it starts.
    pub form: AbsenceForm,
    pub absence_kinds: Vec<SelectOption>,
}

#[derive(Deserialize, Default)]
pub struct AbsencesQuery {
    #[serde(default)]
    user: Option<i64>,
    #[serde(default)]
    year: Option<i16>,
}

async fn absences_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<AbsencesQuery>,
) -> AppResult<Response> {
    Ok(HtmlTemplate(render_absences(&state, &c, &headers, q, None, String::new()).await?).into_response())
}

async fn render_absences(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    q: AbsencesQuery,
    typed: Option<AbsenceForm>,
    error: String,
) -> AppResult<AbsencesTemplate> {
    let me = Me::of(caller(c))?;
    let own = me.own()?;
    let user = q.user.unwrap_or(own);
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let (names, today) = pay_context(state, c, headers).await;
    let year = q.year.filter(|y| (1900..=2200).contains(y)).unwrap_or(today.year());
    let absences = crate::pay::absences(&state.pool, &me, user, &format!("{year}-01-01"), &format!("{year}-12-31")).await?;
    let absences = absences
        .iter()
        .map(|a| AbsenceRow {
            id: a.id,
            date: fmt.date(&a.date),
            kind: if a.half_day {
                format!("{} ({})", tr.t_enum("absence", &a.kind), tr.t("half-day"))
            } else {
                tr.t_enum("absence", &a.kind)
            },
            note: a.note.clone(),
        })
        .collect();
    // Also people who haven't booked anything yet.
    let mut people = Vec::new();
    if me.pay_read {
        let mut ids: std::collections::BTreeSet<i64> = db::known_users(&state.pool).await?.into_iter().collect();
        ids.extend(names.users.keys().filter(|id| **id != crate::access::DEV_USER));
        ids.extend([own, user]);
        people.extend(ids.into_iter().map(|id| SelectOption { value: id.to_string(), label: names.user(id), selected: id == user }));
        people.sort_by_key(|o| o.label.to_lowercase());
    }
    let pay = tiny_core::features::on("time.pay");
    let form = typed.unwrap_or_else(|| AbsenceForm { from: today.to_string(), kind: "vacation".into(), ..Default::default() });
    Ok(AbsencesTemplate {
        nav: Nav::of(&me, "absences"),
        user_id: user,
        person: names.user(user),
        own: user == own,
        people,
        can_edit: me.admin,
        error,
        absences,
        year,
        prev_year: year - 1,
        next_year: year + 1,
        // Overtime is only counted along with pay.
        absence_kinds: ABSENCE_KINDS
            .iter()
            .filter(|k| pay || **k != "overtime_off")
            .map(|k| SelectOption { value: k.to_string(), label: tr.t_enum("absence", k), selected: *k == form.kind })
            .collect(),
        form,
        tr,
    })
}

/// A failed form: the page again with the message.
async fn absences_error(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    q: AbsencesQuery,
    typed: Option<AbsenceForm>,
    e: AppError,
) -> AppResult<Response> {
    let page = render_absences(state, c, headers, q, typed, form_error(headers, e)?).await?;
    Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
}

#[derive(Default, Deserialize)]
pub struct AbsenceForm {
    user_id: i64,
    from: String,
    #[serde(default)]
    to: String,
    kind: String,
    #[serde(default)]
    half_day: Option<String>,
    #[serde(default)]
    note: String,
}

async fn add_absence(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<AbsenceForm>) -> AppResult<Response> {
    let user = f.user_id;
    let to = Some(f.to.trim().to_string()).filter(|t| !t.is_empty() && *t != f.from);
    let input = AbsenceInput {
        user_id: user,
        from: f.from.trim().to_string(),
        to,
        kind: f.kind.clone(),
        half_day: f.half_day.is_some(),
        note: f.note.clone(),
    };
    let year = input.from.get(..4).and_then(|y| y.parse::<i16>().ok());
    match crate::pay::add_absences(&state.pool, &Me::of(caller(&c))?, &input).await {
        Ok(_) => {
            let year = year.map(|y| format!("&year={y}")).unwrap_or_default();
            Ok(Redirect::to(&format!("/absences?user={user}{year}")).into_response())
        }
        Err(e) => absences_error(&state, &c, &headers, AbsencesQuery { user: Some(user), year }, Some(f), e).await,
    }
}

async fn delete_absence_web(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    match crate::pay::delete_absence(&state.pool, &me, id).await {
        Ok(a) => Ok(Redirect::to(&format!("/absences?user={}&year={}", a.user_id, &a.date[..4])).into_response()),
        Err(e) => {
            // Back to the page it was on; that is only refused to admins.
            let a = db::get_absence(&state.pool, id).await.ok().filter(|_| me.admin);
            let Some(a) = a else { return Err(e) };
            let q = AbsencesQuery { user: Some(a.user_id), year: a.date.get(..4).and_then(|y| y.parse().ok()) };
            absences_error(&state, &c, &headers, q, None, e).await
        }
    }
}

#[derive(Default, Deserialize)]
pub struct OvertimeForm {
    month: String,
    hours: String,
    #[serde(default)]
    note: String,
}

async fn add_overtime(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(user): Path<i64>,
    Form(f): Form<OvertimeForm>,
) -> AppResult<Response> {
    let input = OvertimeInput {
        user_id: user,
        month: f.month.trim().to_string(),
        minutes: None,
        duration: Some(f.hours.clone()),
        note: f.note.clone(),
    };
    match crate::pay::book_overtime(&state.pool, &Me::of(caller(&c))?, &input).await {
        Ok(_) => Ok(Redirect::to(&format!("/team/{user}")).into_response()),
        Err(e) => person_error(&state, &c, &headers, user, PersonTyped { overtime: Some(f), ..Default::default() }, e).await,
    }
}

async fn delete_overtime_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, id)): Path<(i64, i64)>,
) -> AppResult<Response> {
    match crate::pay::delete_overtime(&state.pool, &Me::of(caller(&c))?, id).await {
        Ok(_) => Ok(Redirect::to(&format!("/team/{user}")).into_response()),
        Err(e) => person_error(&state, &c, &headers, user, PersonTyped::default(), e).await,
    }
}

#[derive(Template)]
#[template(path = "team_statement.html")]
pub struct TeamStatementTemplate {
    pub tr: Tr,
    pub nav: Nav,
    pub s: StatementView,
    pub can_close: bool,
    pub can_reopen: bool,
    /// The month that has to close before this one: `2026-11`, its name.
    pub close_first: Option<(String, String)>,
    pub error: String,
}

async fn team_statement(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<Response> {
    let page = render_team_statement(&state, &c, &headers, user, &month, String::new()).await?;
    Ok(HtmlTemplate(page).into_response())
}

async fn render_team_statement(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    user: i64,
    month: &str,
    error: String,
) -> AppResult<TeamStatementTemplate> {
    let me = Me::of(caller(c))?;
    me.require_pay_read()?;
    let tr = tr(headers);
    let (names, today) = pay_context(state, c, headers).await;
    let ctx = crate::pay::Context { names: &names, today, no_project: tr.t("row-no-project") };
    let s = crate::pay::statement(&state.pool, &me, &ctx, user, month).await?;
    let latest = db::closed_months(&state.pool, user).await?.into_iter().next();
    let over = crate::pay::month_bounds(month).map(|(_, last)| last < today).unwrap_or(false);
    let fmt = Fmt::from_headers(headers);
    let closable = me.admin && !s.closed && over && latest.as_deref().is_none_or(|l| l < month);
    let close_first = if closable { crate::pay::earlier_open(&state.pool, user, month).await? } else { None };
    Ok(TeamStatementTemplate {
        nav: Nav::of(&me, "team"),
        can_close: closable && close_first.is_none(),
        close_first: close_first.map(|m| (m.clone(), month_label(&tr, &m))),
        can_reopen: me.admin && s.closed && latest.as_deref() == Some(month),
        s: statement_view(&s, &tr, &fmt),
        error,
        tr,
    })
}

#[derive(Deserialize)]
pub struct CloseForm {
    #[serde(default)]
    force: Option<String>,
}

async fn close_month_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
    Form(f): Form<CloseForm>,
) -> AppResult<Response> {
    let me = Me::of(caller(&c))?;
    let tr_ = tr(&headers);
    let (names, today) = pay_context(&state, &c, &headers).await;
    let ctx = crate::pay::Context { names: &names, today, no_project: tr_.t("row-no-project") };
    match crate::pay::close(&state.pool, &me, &ctx, user, &month, f.force.is_some()).await {
        Ok(_) => Ok(Redirect::to(&format!("/team/{user}/{month}")).into_response()),
        // Closed already, from an old page or by someone else.
        Err(AppError::Conflict(_)) => Ok(Redirect::to(&format!("/team/{user}/{month}")).into_response()),
        Err(AppError::BadRequestCode { code, args, .. }) => {
            let mut page = render_team_statement(&state, &c, &headers, user, &month, String::new()).await?;
            page.error = match (code.as_str(), &page.close_first) {
                ("month-pending", _) => tr_.t_var("month-pending", "hours", page.s.pending.clone()),
                ("month-earlier-open", Some((_, name))) => tr_.t_var("month-earlier-open", "month", name.as_str()),
                _ => tr_.t_code(&code, &args),
            };
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
        Err(e) => Err(e),
    }
}

async fn reopen_month_web(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((user, month)): Path<(i64, String)>,
) -> AppResult<Response> {
    match crate::pay::reopen(&state.pool, &Me::of(caller(&c))?, user, &month).await {
        Ok(()) => Ok(Redirect::to(&format!("/team/{user}/{month}")).into_response()),
        Err(e @ AppError::BadRequestCode { .. }) => {
            let page = render_team_statement(&state, &c, &headers, user, &month, form_error(&headers, e)?).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
        Err(e) => Err(e),
    }
}

pub const TIME_JS: &str = include_str!("../assets/time.js");

async fn time_js() -> Response {
    (
        [(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8"), (axum::http::header::CACHE_CONTROL, "public, max-age=300")],
        TIME_JS,
    )
        .into_response()
}
