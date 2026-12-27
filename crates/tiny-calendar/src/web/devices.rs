//! Connecting calendar programs on phones and computers (ADR 92): a
//! password for each, and where to enter it. tiny-auth keeps them; this
//! page asks it in the name of the person, with their own session.

use askama::Template;
use axum::extract::{Form, Path, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use tiny_auth_client::api::{clean_device_name, DeviceAdded, NewDevice, DEVICE_PURPOSE_CALENDAR, MAX_DEVICES, MAX_DEVICE_NAME};
use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::http::ApiError;
use tiny_core::i18n::Tr;
use tiny_core::web::{bearer_token, cookie_value, SESSION_COOKIE};

use super::{form_status, reader, HtmlTemplate};
use crate::i18n::tr;
use crate::{caller, AppState, CallerExt};

struct Device {
    id: i64,
    name: String,
    created: String,
    /// Empty when no program has used it.
    used: String,
}

#[derive(Template)]
#[template(path = "devices.html")]
struct DevicesTemplate {
    tr: Tr,
    current: &'static str,
    /// Nobody signs in here, so there are no passwords either.
    no_sign_in: bool,
    max_name: usize,
    /// As entered, after a refusal.
    name: String,
    error: String,
    server: String,
    user: String,
    /// Only right after it was made, with the name of the device.
    password: String,
    made_for: String,
    devices: Vec<Device>,
}

fn session(headers: &HeaderMap) -> AppResult<String> {
    let token = bearer_token(headers).or_else(|| cookie_value(headers, SESSION_COOKIE));
    token.ok_or_else(|| AppError::Unauthorized("authentication required".into()))
}

fn asking(e: ApiError) -> AppError {
    AppError::Unavailable(format!("asking tiny-auth about devices failed: {e}"))
}

#[derive(Default)]
struct Shown {
    made: Option<DeviceAdded>,
    name: String,
    error: String,
}

async fn devices_page(state: &AppState, c: &CallerExt, headers: &HeaderMap, shown: Shown) -> AppResult<Response> {
    let (tr, fmt) = (tr(headers), Fmt::from_headers(headers));
    let no_sign_in = !state.auth.is_enabled();
    let all = if no_sign_in { Vec::new() } else { state.auth.devices(&session(headers)?).await.map_err(asking)? };
    let devices = all.into_iter().filter(|p| p.purpose == DEVICE_PURPOSE_CALENDAR).map(|p| Device {
        id: p.id,
        name: p.name,
        created: fmt.datetime(&p.created_at),
        used: p.last_used_at.map(|at| fmt.datetime(&at)).unwrap_or_default(),
    });
    let status = form_status(&shown.error);
    let page = DevicesTemplate {
        current: "calendars",
        no_sign_in,
        max_name: MAX_DEVICE_NAME,
        name: shown.name,
        error: shown.error,
        server: crate::public_url(),
        user: match caller(c) {
            Some(Caller::User(user)) => user.email.clone(),
            _ => String::new(),
        },
        devices: devices.collect(),
        made_for: shown.made.as_ref().map(|m| m.device.name.clone()).unwrap_or_default(),
        password: shown.made.map(|m| m.password).unwrap_or_default(),
        tr,
    };
    // The password must not come back from a cache.
    Ok((status, [(header::CACHE_CONTROL, "no-store")], HtmlTemplate(page)).into_response())
}

pub async fn page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    reader(&state, &c).await?;
    devices_page(&state, &c, &headers, Shown::default()).await
}

#[derive(Deserialize)]
pub struct NewDeviceForm {
    #[serde(default)]
    name: String,
}

pub async fn create(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Form(form): Form<NewDeviceForm>,
) -> AppResult<Response> {
    reader(&state, &c).await?;
    let tr = tr(&headers);
    let refused = |error: String| Shown { made: None, name: form.name.clone(), error };
    let new = NewDevice { name: clean_device_name(&form.name), purpose: DEVICE_PURPOSE_CALENDAR.into() };
    let shown = if new.name.is_empty() || form.name.trim().chars().count() > MAX_DEVICE_NAME {
        refused(tr.t_var("device-name-invalid", "max", MAX_DEVICE_NAME.to_string()))
    } else {
        match state.auth.add_device(&session(&headers)?, &new).await {
            Ok(made) => Shown { made: Some(made), ..Default::default() },
            Err(ApiError::Status { status: 400, body }) if body.contains("devices-too-many") => {
                refused(tr.t_var("devices-too-many", "max", MAX_DEVICES.to_string()))
            }
            Err(e) => return Err(asking(e)),
        }
    };
    devices_page(&state, &c, &headers, shown).await
}

pub async fn remove(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Redirect> {
    reader(&state, &c).await?;
    match state.auth.remove_device(&session(&headers)?, id).await {
        // Gone already is fine.
        Ok(()) => Ok(Redirect::to("/devices#connected")),
        Err(ApiError::Status { status: 400, body }) if body.contains("device-not-found") => Ok(Redirect::to("/devices#connected")),
        Err(e) => Err(asking(e)),
    }
}
