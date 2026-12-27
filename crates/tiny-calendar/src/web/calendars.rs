//! The calendars themselves: name, colour, who sees them; and the trash.

use std::collections::HashMap;

use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use tiny_calendar_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::{display_tz, Fmt};
use tiny_core::i18n::Tr;

use super::{calendar_label, form_error, form_status, is_member, reader, text, HtmlTemplate};
use crate::i18n::{tr, validation_err};
use crate::{caller, service, AppState, CallerExt};

const CALENDARS: &str = "calendars";

struct Row {
    id: i64,
    label: String,
    color: String,
    /// Who sees it, in words.
    access: String,
    manages: bool,
}

#[derive(Template)]
#[template(path = "calendars.html")]
struct ListTemplate {
    tr: Tr,
    current: &'static str,
    can_add: bool,
    rows: Vec<Row>,
}

type GroupNames = Option<Vec<(i64, String)>>;

/// `None` when the user directory can't be asked.
async fn groups(state: &AppState) -> GroupNames {
    match state.auth.list_groups().await {
        Ok(groups) => groups.map(|g| g.into_iter().map(|g| (g.id, g.name)).collect()),
        Err(e) => {
            tracing::warn!("asking for the groups failed: {e}");
            None
        }
    }
}

fn who_sees(tr: &Tr, c: &Calendar, names: &GroupNames) -> String {
    if c.own {
        return tr.t_enum("share-own", c.share.as_deref().unwrap_or(SHARE_BUSY));
    }
    if c.kind == KIND_PERSONAL {
        return tr.t_enum("share-theirs", &c.access);
    }
    if c.group_ids.is_empty() {
        return tr.t("team-open");
    }
    let name = |id: &i64| names.iter().flatten().find(|(g, _)| g == id).map_or_else(|| format!("#{id}"), |(_, n)| n.clone());
    tr.t_var("team-groups", "groups", c.group_ids.iter().map(name).collect::<Vec<_>>().join(", "))
}

pub async fn list(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let tr = tr(&headers);
    reader(&state, &c).await?;
    let names = groups(&state).await;
    let mut all = service::calendars(&state, caller(&c)).await?;
    all.sort_by_key(|c| (!c.own, c.kind != KIND_TEAM, calendar_label(&tr, c).to_lowercase()));
    let row = |c: &Calendar| Row {
        id: c.id,
        label: calendar_label(&tr, c),
        color: c.color.clone(),
        access: who_sees(&tr, c, &names),
        manages: c.access == ACCESS_MANAGE,
    };
    let rows = all.iter().map(row).collect();
    Ok(HtmlTemplate(ListTemplate { rows, tr, current: CALENDARS, can_add: is_member(&c) }).into_response())
}

struct GroupChoice {
    id: i64,
    name: String,
    checked: bool,
}

struct ShareChoice {
    value: &'static str,
    label: String,
    checked: bool,
}

#[derive(Template)]
#[template(path = "calendar_form.html")]
struct FormTemplate {
    tr: Tr,
    current: &'static str,
    /// `None` when adding.
    id: Option<i64>,
    heading: String,
    personal: bool,
    name: String,
    color: String,
    shares: Vec<ShareChoice>,
    groups: Vec<GroupChoice>,
    directory_missing: bool,
    error: String,
}

async fn form_page(state: &AppState, tr: Tr, calendar: Calendar, error: String) -> Response {
    let personal = calendar.kind == KIND_PERSONAL;
    let id = Some(calendar.id).filter(|id| *id != 0);
    let names = if personal { None } else { groups(state).await };
    let share =
        |s: &'static str| ShareChoice { value: s, label: tr.t(&format!("share-{s}")), checked: calendar.share.as_deref() == Some(s) };
    let shares = [share(SHARE_BUSY), share(SHARE_READ), share(SHARE_EDIT)].into();
    let status = form_status(&error);
    let page = FormTemplate {
        current: CALENDARS,
        id,
        heading: if id.is_some() { calendar_label(&tr, &calendar) } else { tr.t("calendar-add") },
        personal,
        shares,
        directory_missing: names.is_none(),
        groups: names
            .unwrap_or_default()
            .into_iter()
            .map(|(id, name)| GroupChoice { id, name, checked: calendar.group_ids.contains(&id) })
            .collect(),
        name: calendar.name,
        color: calendar.color,
        error,
        tr,
    };
    (status, HtmlTemplate(page)).into_response()
}

fn blank(color: &str) -> Calendar {
    Calendar {
        id: 0,
        kind: KIND_TEAM.into(),
        name: String::new(),
        color: color.into(),
        owner_id: None,
        owner_name: None,
        own: false,
        share: None,
        group_ids: Vec::new(),
        access: ACCESS_MANAGE.into(),
    }
}

type Fields = HashMap<String, String>;

/// A calendar with what was typed over it.
fn filled(mut c: Calendar, form: &Fields) -> Calendar {
    let text = |key: &str| form.get(key).cloned().unwrap_or_default();
    c.name = text("name");
    c.color = text("color");
    if c.kind == KIND_PERSONAL {
        c.share = Some(text("share"));
    }
    c.group_ids = form.keys().filter_map(|k| k.strip_prefix("group_")?.parse().ok()).collect();
    c.group_ids.sort_unstable();
    c
}

pub async fn new_calendar(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    if !is_member(&c) {
        return Err(AppError::Forbidden("not for guests".into()));
    }
    let color = COLORS[r.calendars().len() % COLORS.len()];
    Ok(form_page(&state, tr(&headers), blank(color), String::new()).await)
}

pub async fn create(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(form): Form<Fields>) -> AppResult<Response> {
    reader(&state, &c).await?;
    let wanted = filled(blank(DEFAULT_COLOR), &form);
    let input = NewCalendar { name: wanted.name.clone(), color: Some(wanted.color.clone()), group_ids: wanted.group_ids.clone() };
    match service::create_calendar(&state, caller(&c), &input).await {
        Ok(_) => Ok(Redirect::to("/calendars").into_response()),
        Err(e) => {
            let tr = tr(&headers);
            let error = form_error(e, &tr)?;
            Ok(form_page(&state, tr, wanted, error).await)
        }
    }
}

/// A calendar the person may manage.
async fn managed(state: &AppState, c: &CallerExt, id: i64) -> AppResult<Calendar> {
    let r = reader(state, c).await?;
    r.require(id, crate::access::Level::Manage)?;
    r.calendar(id)
}

pub async fn edit(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let calendar = managed(&state, &c, id).await?;
    Ok(form_page(&state, tr(&headers), calendar, String::new()).await)
}

pub async fn save(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Fields>,
) -> AppResult<Response> {
    let was = managed(&state, &c, id).await?;
    let wanted = filled(was.clone(), &form);
    let personal = was.kind == KIND_PERSONAL;
    let result = async {
        // All of it is checked before any of it is saved.
        if !personal {
            validate_name(&wanted.name).map_err(validation_err)?;
        }
        validate_color(&wanted.color).map_err(validation_err)?;
        // Without the user directory the page had no groups to tick.
        let access = if personal {
            Some(CalendarAccess { share: wanted.share.clone(), group_ids: None })
        } else {
            form.contains_key("groups").then(|| CalendarAccess { share: None, group_ids: Some(wanted.group_ids.clone()) })
        };
        if let Some(access) = access.filter(|_| wanted.share != was.share || wanted.group_ids != was.group_ids) {
            service::set_access(&state, caller(&c), id, &access).await?;
        }
        service::update_calendar(&state, caller(&c), id, &CalendarInput { name: wanted.name.clone(), color: wanted.color.clone() }).await
    };
    match result.await {
        Ok(_) => Ok(Redirect::to("/calendars").into_response()),
        Err(e) => {
            let tr = tr(&headers);
            let error = form_error(e, &tr)?;
            Ok(form_page(&state, tr, wanted, error).await)
        }
    }
}

pub async fn delete(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    reader(&state, &c).await?;
    service::delete_calendar(&state, caller(&c), id).await?;
    Ok(Redirect::to("/calendars"))
}

// ---- Trash ----

struct TrashRow {
    action: String,
    title: String,
    /// The day of the event; empty for a calendar.
    when: String,
    /// Where the event was, or that this is a calendar.
    place: String,
    deleted: String,
}

#[derive(Template)]
#[template(path = "trash.html")]
struct TrashTemplate {
    tr: Tr,
    current: &'static str,
    days: String,
    rows: Vec<TrashRow>,
    error: String,
}

async fn trash_page(state: &AppState, c: &CallerExt, headers: &HeaderMap, error: String) -> AppResult<Response> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let trash = reader(state, c).await?.trash().await?;
    let calendars = service::calendars(state, caller(c)).await?;
    let place = |id: i64| calendars.iter().find(|c| c.id == id).map(|c| calendar_label(&tr, c)).unwrap_or_default();
    let zone = display_tz(headers);
    let day = |at: &str| at.parse::<jiff::Timestamp>().map(|at| text::day_long(&tr, zone.to_datetime(at).date())).unwrap_or_default();
    let mut rows: Vec<(String, TrashRow)> = Vec::new();
    for e in trash.events {
        let action = format!("/trash/events/{}/restore", e.id);
        rows.push((
            e.deleted_at.clone(),
            TrashRow {
                action,
                title: if e.title.is_empty() { tr.t("event-untitled") } else { e.title },
                when: day(&e.starts_at),
                place: place(e.calendar_id),
                deleted: fmt.datetime(&e.deleted_at),
            },
        ));
    }
    for c in trash.calendars {
        let action = format!("/trash/calendars/{}/restore", c.id);
        rows.push((
            c.deleted_at.clone(),
            TrashRow { action, title: c.name, when: String::new(), place: tr.t("trash-calendar"), deleted: fmt.datetime(&c.deleted_at) },
        ));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0));
    let rows = rows.into_iter().map(|(_, r)| r).collect();
    let status = form_status(&error);
    Ok((status, HtmlTemplate(TrashTemplate { tr, current: "trash", days: TRASH_DAYS.to_string(), rows, error })).into_response())
}

pub async fn trash(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    trash_page(&state, &c, &headers, String::new()).await
}

pub async fn restore_event(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    let r = reader(&state, &c).await?;
    match service::restore_event(&state, &r, id).await {
        Ok(e) => Ok(Redirect::to(&format!("/events/{}", e.id)).into_response()),
        Err(AppError::Conflict(_)) => trash_page(&state, &c, &headers, tr(&headers).t("trash-back-already")).await,
        Err(e) => Err(e),
    }
}

pub async fn restore_calendar(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Redirect> {
    reader(&state, &c).await?;
    service::restore_calendar(&state, caller(&c), id).await?;
    Ok(Redirect::to("/calendars"))
}
