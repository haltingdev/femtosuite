//! REST API for tiny-auth (mounted at `/api/v1`).
//!
//! Public: request-link, redeem. Session-bearing: session, logout,
//! me/locale, me/devices.
//! Directory (`users`): an admin session or the stack secret, so other
//! apps can name people and pick mailbox members (id, email, name).
//! Devices (`device-requests`, `device-check`): the stack secret only.
//! Admin (an admin user's session — the stack secret is NOT accepted
//! here, ADR 24): users, roles, sessions, invites, org settings.
//! Public: the org settings and logo (`GET /org`, `GET /org/logo`).

use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use tiny_auth_api::{
    CapabilityInfo, Group, GroupCapabilitiesInput, GroupDetail, GroupInput, GroupMembersInput, GroupSummary, InviteInput, OkResponse,
    RedeemInput, RequestLinkInput, SessionInfo, SetLocaleInput, UpdateUserInput, User,
};
use tiny_core::error::AppError;
use tiny_core::health::HealthResponse;
use tiny_core::i18n::{resolve_locale, Locale};

use crate::db;
use crate::devices;
use crate::service;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/request-link", post(request_link))
        .route("/redeem", post(redeem))
        .route("/session", get(session))
        .route("/logout", post(logout))
        .route("/me/locale", put(set_my_locale))
        .route("/me/devices", get(my_devices).post(add_device))
        .route("/me/devices/{id}", axum::routing::delete(remove_device))
        .route("/commands", get(commands))
        .route("/users", get(list_users))
        .route("/users/{id}", get(user_for_apps))
        .route("/admin-notice", post(admin_notice))
        .route("/user-notice", post(user_notice))
        .route("/device-requests", post(device_request))
        .route("/device-requests/poll", post(device_poll))
        .route("/device-check", post(device_check))
        .route("/admin/users", get(admin_users))
        .route("/admin/users/{id}", put(admin_update_user).delete(admin_remove_user))
        .route("/admin/users/{id}/revoke-sessions", post(admin_revoke_sessions))
        .route("/admin/invites", post(admin_invite))
        .route("/groups", get(list_groups))
        .route("/admin/groups", get(admin_groups).post(admin_create_group))
        .route("/admin/groups/{id}", get(admin_group).put(admin_rename_group).delete(admin_delete_group))
        .route("/admin/groups/{id}/members", put(admin_set_members))
        .route("/admin/groups/{id}/capabilities", put(admin_set_capabilities))
        .route("/admin/capabilities", get(admin_capabilities))
        .route("/org", get(org_settings).put(org_save))
        .route("/org/integrations/{id}", put(org_integration_save))
        .route("/org/features/{id}", put(org_feature_save))
        .route("/org/logo", get(org_logo).put(org_logo_save).delete(org_logo_remove))
}

/// `GET /api/v1/org` — the org settings (plan settings.md). Public:
/// name, language, time zone and currency are no secret, and the
/// sign-in page shows the name anyway. Apps read this with a cache.
async fn org_settings(State(state): State<AppState>) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    Ok(Json(crate::org::settings(&state.pool).await?))
}

/// `PUT /api/v1/org` — an admin session only; the stack secret is not
/// accepted (ADR 24).
async fn org_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::OrgSettingsInput>,
) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(crate::org::save(&state, &admin, &input).await?))
}

/// `PUT /api/v1/org/integrations/{id}` — switch an integration on or
/// off; an admin session only, like the other org settings.
async fn org_integration_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(input): Json<tiny_auth_api::IntegrationInput>,
) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(crate::org::set_integration(&state, &admin, &id, input.enabled).await?))
}

/// `PUT /api/v1/org/features/{id}` — use an app or an area or not (ADR 97); an
/// admin session only, like the other org settings.
async fn org_feature_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(input): Json<tiny_auth_api::FeatureInput>,
) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    use crate::org::Along;
    let admin = require_admin(&state, &headers).await?;
    let along = if input.with_related { Along::All } else { Along::These(&[]) };
    Ok(Json(crate::org::set_feature(&state, &admin, &id, input.enabled, along).await?))
}

/// `GET /api/v1/org/logo` — the image, public like the settings. An
/// SVG is served so that it can't run anything even when opened
/// directly (CSP sandbox), and never sniffed as something else.
async fn org_logo(State(state): State<AppState>, headers: HeaderMap) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;
    let Some(logo) = crate::org::logo(&state.pool).await? else {
        return Err(AppError::NotFound("no logo".to_string()));
    };
    let etag = format!("\"{}\"", logo.version);
    let common = [
        (header::ETAG, etag.clone()),
        (header::CACHE_CONTROL, "public, max-age=300".to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'; style-src 'unsafe-inline'; sandbox".to_string()),
    ];
    if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str()) {
        return Ok((StatusCode::NOT_MODIFIED, common).into_response());
    }
    Ok((common, [(header::CONTENT_TYPE, logo.content_type)], logo.data).into_response())
}

/// `PUT /api/v1/org/logo` — the image as the body (PNG or SVG, at most
/// 256 KB); an admin session only.
async fn org_logo_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(crate::org::set_logo(&state, &admin, &body).await?))
}

async fn org_logo_remove(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<tiny_auth_api::OrgSettings>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(crate::org::remove_logo(&state, &admin).await?))
}

/// tiny-auth's slash commands for the search bar (ADR 48): your
/// settings, and for admins the users and groups. Nobody signed in
/// gets none.
async fn commands(
    State(state): State<AppState>,
    headers: HeaderMap,
    axum::extract::Query(params): axum::extract::Query<tiny_core::commands::CommandsParams>,
) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    let session = match tiny_core::web::bearer_token(&headers) {
        Some(token) => service::validate_session(&state, &token).await,
        None => None,
    };
    if let Some(info) = session {
        specs.push(C::new("settings", "/settings"));
        if info.user.is_admin() {
            specs.push(C::new("admin.users", "/admin"));
            specs.push(C::new("admin.groups", "/admin/groups"));
            specs.push(C::new("admin.apps", "/admin/apps"));
        }
    }
    Json(tiny_ui::command_list(
        "auth",
        &[("en", crate::i18n::AUTH_FTL_EN), ("de", crate::i18n::AUTH_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("auth", draining)
}

/// Admin guard: a session whose user is an admin. The stack secret
/// is deliberately not accepted (ADR 24): every app holds it, so a
/// single compromised app must not be able to mint accounts.
async fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<User, AppError> {
    let Some(token) = tiny_core::web::bearer_token(headers) else {
        return Err(AppError::Unauthorized("missing bearer token".to_string()));
    };
    let user = service::validate_session(state, &token)
        .await
        .ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?
        .user;
    if !user.is_admin() {
        return Err(AppError::Forbidden("admin role required".to_string()));
    }
    Ok(user)
}

/// The user directory: id, email and name of every user. Readable by
/// other apps with the stack secret (background jobs have no session),
/// or by an admin session. Members can't list everyone.
async fn list_users(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<tiny_auth_api::UserSummary>>, AppError> {
    if !state.config.stack_caller(&headers) {
        require_admin(&state, &headers).await?;
    }
    let users = db::list_users(&state.pool)
        .await?
        .into_iter()
        .map(|u| tiny_auth_api::UserSummary { guest: u.is_guest(), id: u.id, email: u.email, name: u.name })
        .collect();
    Ok(Json(users))
}

/// Mail a notice from another app to every admin (ADR 77). Only with
/// the stack secret: people have no business writing in the suite's name.
async fn admin_notice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(notice): Json<tiny_auth_api::AdminNotice>,
) -> Result<Json<tiny_auth_api::NoticeSent>, AppError> {
    if !state.config.stack_caller(&headers) {
        return Err(AppError::Unauthorized("only for the stack's apps".to_string()));
    }
    if !notice.is_valid() {
        return Err(AppError::bad_request("a notice needs a subject of one line and a text, for each language"));
    }
    Ok(Json(tiny_auth_api::NoticeSent { sent: service::notify_admins(&state, &notice).await? }))
}

fn only_apps(state: &AppState, headers: &HeaderMap) -> Result<(), AppError> {
    if state.config.stack_caller(headers) {
        Ok(())
    } else {
        Err(AppError::Unauthorized("only for the stack's apps".to_string()))
    }
}

/// A refusal because of a limit per client: the shape of every coded
/// error, with the status that tells a client to wait.
fn throttled(e: &AppError, code: &'static str) -> axum::response::Response {
    use axum::response::IntoResponse;
    #[derive(serde::Serialize)]
    struct Throttled {
        error: String,
        code: &'static str,
    }
    (StatusCode::TOO_MANY_REQUESTS, Json(Throttled { error: e.to_string(), code })).into_response()
}

/// An app asks for a program on a person's device (ADR 83).
async fn device_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::DeviceRequestInput>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    only_apps(&state, &headers)?;
    match devices::start(&state, &input).await {
        Ok(request) => Ok(Json(request).into_response()),
        Err(e) if e.code() == Some(devices::THROTTLED) => Ok(throttled(&e, devices::THROTTLED)),
        Err(e) => Err(e),
    }
}

async fn device_poll(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::DevicePollInput>,
) -> Result<Json<tiny_auth_api::DeviceGrant>, AppError> {
    only_apps(&state, &headers)?;
    let grant = devices::redeem(&state, &input.poll_token).await?;
    grant.map(Json).ok_or_else(|| AppError::NotFound("not approved".to_string()))
}

async fn device_check(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::DeviceCheckInput>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    only_apps(&state, &headers)?;
    match devices::check(&state, &input.purpose, &input.password, &input.client).await {
        Ok(Some(device)) => Ok(Json(device).into_response()),
        Ok(None) => Err(AppError::Unauthorized("unknown device password".to_string())),
        Err(e) if e.code() == Some(devices::THROTTLED) => Ok(throttled(&e, devices::THROTTLED)),
        Err(e) => Err(e),
    }
}

/// One person as their own session has them, with role and groups, so
/// that a job without a session can decide what they may see (ADR 90).
/// Only with the stack secret; the meeting link stays theirs.
async fn user_for_apps(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Result<Json<User>, AppError> {
    if !state.config.stack_caller(&headers) {
        return Err(AppError::Unauthorized("only for the stack's apps".to_string()));
    }
    let mut user = service::person(&state, id).await?;
    user.meeting_url = None;
    Ok(Json(user))
}

/// Mail one person a notice from another app (ADR 82, 90). The app names the
/// person, not an address, so it can't write to strangers.
async fn user_notice(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::UserNotice>,
) -> Result<Json<tiny_auth_api::NoticeSent>, AppError> {
    if !state.config.stack_caller(&headers) {
        return Err(AppError::Unauthorized("only for the stack's apps".to_string()));
    }
    if !input.notice.is_valid() {
        return Err(AppError::bad_request("a notice needs a subject of one line and a text, for each language"));
    }
    service::notify_user(&state, &input).await?;
    Ok(Json(tiny_auth_api::NoticeSent { sent: 1 }))
}

async fn request_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    crate::ClientAddr(client): crate::ClientAddr,
    Json(input): Json<RequestLinkInput>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    input.validate().map_err(crate::i18n::validation_err)?;
    // Per client address, before the email is looked at (ADR 59): the
    // refusal is the same for an address with an account and without.
    if let Err(e) = service::allow_link_request(&state, &client).await {
        if e.code() == Some(service::LINK_REQUESTS_THROTTLED) {
            return Ok(throttled(&e, service::LINK_REQUESTS_THROTTLED));
        }
        return Err(e);
    }
    // Anti-enumeration: respond identically whether or not the user exists.
    // The mail itself goes out in the recipient's stored language when
    // they have one (service overrides), else the request locale (step 6).
    let _ = service::request_sign_in_link(&state, &client, &input.email, input.next.as_deref(), resolve_locale(&headers)).await?;
    Ok(Json(OkResponse::ok()).into_response())
}

async fn redeem(State(state): State<AppState>, Json(input): Json<RedeemInput>) -> Result<Json<tiny_auth_api::RedeemResult>, AppError> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let result = service::redeem(&state, &input).await?;
    Ok(Json(result))
}

async fn session(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<SessionInfo>, AppError> {
    let Some(token) = tiny_core::web::bearer_token(&headers) else {
        return Err(AppError::Unauthorized("missing bearer token".to_string()));
    };
    let info =
        service::validate_session(&state, &token).await.ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?;
    Ok(Json(info))
}

/// `PUT /api/v1/me/locale` — save the caller's own display language.
/// Authenticated by the user's session (bearer token); the suite's
/// language switch calls it server-to-server with the session of the
/// browser that clicked (ADR 30). Returns the updated user.
async fn set_my_locale(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<SetLocaleInput>,
) -> Result<Json<User>, AppError> {
    let Some(token) = tiny_core::web::bearer_token(&headers) else {
        return Err(AppError::Unauthorized("missing bearer token".to_string()));
    };
    let info =
        service::validate_session(&state, &token).await.ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?;
    input.validate().map_err(crate::i18n::validation_err)?;
    let locale = service::update_locale(&state, info.user.id, input.locale.as_deref()).await?;
    let mut user = info.user;
    user.locale = locale;
    Ok(Json(user))
}

/// The person whose session the bearer token is. Not for the stack secret:
/// an app must not make passwords for people who aren't there.
async fn me(state: &AppState, headers: &HeaderMap) -> Result<User, AppError> {
    let token = tiny_core::web::bearer_token(headers).ok_or_else(|| AppError::Unauthorized("missing bearer token".to_string()))?;
    let info = service::validate_session(state, &token).await;
    Ok(info.ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?.user)
}

/// The person's devices, without the passwords.
async fn my_devices(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<tiny_auth_api::Device>>, AppError> {
    let user = me(&state, &headers).await?;
    Ok(Json(devices::list(&state.pool, user.id).await?))
}

/// Add a device whose password the person types themselves (ADR 92).
async fn add_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<tiny_auth_api::NewDevice>,
) -> Result<(StatusCode, Json<tiny_auth_api::DeviceAdded>), AppError> {
    let user = me(&state, &headers).await?;
    Ok((StatusCode::CREATED, Json(devices::add(&state, &user, &input).await?)))
}

async fn remove_device(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Result<StatusCode, AppError> {
    let user = me(&state, &headers).await?;
    devices::remove(&state, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<OkResponse>, AppError> {
    if let Some(token) = tiny_core::web::bearer_token(&headers) {
        service::logout(&state, &token).await?;
    }
    Ok(Json(OkResponse::ok()))
}

async fn admin_users(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<User>>, AppError> {
    require_admin(&state, &headers).await?;
    let users = db::list_users(&state.pool).await?;
    Ok(Json(users))
}

async fn admin_update_user(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<UpdateUserInput>,
) -> Result<Json<User>, AppError> {
    require_admin(&state, &headers).await?;
    input.validate().map_err(crate::i18n::validation_err)?;
    Ok(Json(service::set_role(&state, id, &input.role).await?))
}

async fn admin_remove_user(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Result<StatusCode, AppError> {
    require_admin(&state, &headers).await?;
    service::remove_user(&state, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn admin_revoke_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<Json<OkResponse>, AppError> {
    require_admin(&state, &headers).await?;
    service::revoke_sessions(&state, id).await?;
    Ok(Json(OkResponse::ok()))
}

async fn admin_invite(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<InviteInput>,
) -> Result<Json<OkResponse>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    input.validate().map_err(crate::i18n::validation_err)?;
    // The invite mail goes out in the language the admin picked
    // (input.locale), default their own preference, then the request
    // locale (i18n plan step 6). The contract validated the format;
    // supported-ness is suite configuration, checked here.
    let mail_locale = match input.locale.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(tag) => match Locale::supported(tag) {
            Some(l) => l,
            None => return Err(AppError::bad_request_code("locale-invalid", crate::i18n::tr_en().t_var("locale-invalid", "value", tag))),
        },
        None => admin.locale.as_deref().and_then(Locale::supported).unwrap_or_else(|| resolve_locale(&headers)),
    };
    let email = input.email.trim().to_lowercase();
    let role = input.role.as_deref().unwrap_or(tiny_auth_api::ROLE_MEMBER);
    let _ = service::invite(&state, &admin, &email, &input.name, role, mail_locale).await?;
    Ok(Json(OkResponse::ok()))
}

// ---- Groups and capabilities (plan permissions.md) ----

/// The group directory (id, name), for pickers in the apps: the stack
/// secret and members get every group, a guest only their own.
async fn list_groups(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<GroupSummary>>, AppError> {
    let Some(token) = tiny_core::web::bearer_token(&headers) else {
        return Err(AppError::Unauthorized("missing bearer token".to_string()));
    };
    let groups = if state.config.stack_caller(&headers) {
        db::list_groups(&state.pool).await?
    } else {
        let user = service::validate_session(&state, &token)
            .await
            .ok_or_else(|| AppError::Unauthorized("invalid or expired session".to_string()))?
            .user;
        if user.is_guest() {
            db::groups_of_user(&state.pool, user.id).await?
        } else {
            db::list_groups(&state.pool).await?
        }
    };
    Ok(Json(groups.into_iter().map(|g| GroupSummary { id: g.id, name: g.name }).collect()))
}

async fn admin_groups(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<Group>>, AppError> {
    require_admin(&state, &headers).await?;
    Ok(Json(db::list_groups(&state.pool).await?))
}

async fn admin_create_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(input): Json<GroupInput>,
) -> Result<(StatusCode, Json<Group>), AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok((StatusCode::CREATED, Json(service::create_group(&state, &input, &admin.email).await?)))
}

async fn admin_group(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Result<Json<GroupDetail>, AppError> {
    require_admin(&state, &headers).await?;
    Ok(Json(service::group_detail(&state, id).await?))
}

async fn admin_rename_group(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<GroupInput>,
) -> Result<Json<Group>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(service::rename_group(&state, id, &input, &admin.email).await?))
}

async fn admin_delete_group(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Result<StatusCode, AppError> {
    let admin = require_admin(&state, &headers).await?;
    service::delete_group(&state, id, &admin.email).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn admin_set_members(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<GroupMembersInput>,
) -> Result<Json<GroupDetail>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(service::set_group_members(&state, id, &input.user_ids, &admin.email).await?))
}

async fn admin_set_capabilities(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(input): Json<GroupCapabilitiesInput>,
) -> Result<Json<GroupDetail>, AppError> {
    let admin = require_admin(&state, &headers).await?;
    Ok(Json(service::set_group_capabilities(&state, id, &input.capabilities, &admin.email).await?))
}

/// Every capability the suite declares (key, app, description).
async fn admin_capabilities(State(state): State<AppState>, headers: HeaderMap) -> Result<Json<Vec<CapabilityInfo>>, AppError> {
    require_admin(&state, &headers).await?;
    Ok(Json(
        tiny_core::access::CAPABILITIES
            .iter()
            .map(|(key, app, description)| CapabilityInfo {
                key: key.to_string(),
                app: app.to_string(),
                description: description.to_string(),
            })
            .collect(),
    ))
}
