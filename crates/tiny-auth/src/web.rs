//! Server-rendered web UI for tiny-auth (Askama), mounted at `/`.
//!
//! Pages: login (email form + code form), redeem (magic-link landing),
//! logout, and a minimal admin page (user list + invites).

use askama::Template;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_auth_api::{RedeemInput, SESSION_COOKIE};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::{resolve_locale, Locale, Tr};
use tiny_core::web::urlencode;

use crate::db;
use crate::devices;
use crate::i18n::tr;
use crate::service;
use crate::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(root))
        .route("/search", get(search_page))
        .route("/login", get(login_page).post(login_submit))
        .route("/redeem", get(redeem_confirm).post(redeem_link))
        .route("/redeem-code", post(redeem_code))
        .route("/logout", post(logout))
        .route("/settings", get(settings_page).post(settings_save))
        .route("/devices/approve", get(device_page).post(device_answer))
        .route("/devices/{id}/remove", post(device_remove))
        .route("/admin", get(admin_page))
        .route("/admin/invite", post(admin_invite))
        .route("/admin/users/{id}/role", post(admin_set_role))
        .route("/admin/users/{id}/revoke", post(admin_revoke))
        .route("/admin/users/{id}/delete", post(admin_remove))
        .route("/admin/groups", get(groups_page).post(group_create))
        .route("/admin/groups/{id}", get(group_page).post(group_save))
        .route("/admin/groups/{id}/rename", post(group_rename))
        .route("/admin/groups/{id}/delete", post(group_delete))
        .route("/admin/organization", get(org_page).post(org_save))
        .route("/admin/organization/logo", post(org_logo_upload))
        .route("/admin/organization/logo/delete", post(org_logo_remove))
        .route("/admin/apps", get(apps_page))
        .route("/admin/apps/{id}", get(app_switch_page).post(app_switch))
        .route("/admin/integrations", get(integrations_page))
        .route("/admin/integrations/{id}", post(integration_save))
}

// ---- Shared helpers ----

struct HtmlTemplate<T>(T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

fn is_htmx(headers: &HeaderMap) -> bool {
    headers.get("hx-request").and_then(|v| v.to_str().ok()).map(|v| v == "true").unwrap_or(false)
}

/// An error as a query parameter for a redirect: its message code, so
/// the next page renders it in the reader's language. Uncoded errors
/// are logged and shown as a generic message.
fn error_param(e: &crate::AppError) -> String {
    match e.code() {
        Some(code) => urlencode(code),
        None => {
            tracing::warn!(error = %e, "uncoded error on a web page");
            "error-unknown".to_string()
        }
    }
}

/// The text for an `?error=<code>` parameter. Only message keys are
/// shown; anything else reads as the generic message.
fn error_text(tr: &Tr, code: &str) -> String {
    if tr.has(code) {
        tr.t(code)
    } else {
        tr.t("error-unknown")
    }
}

fn redirect_response(headers: &HeaderMap, url: &str) -> Response {
    if is_htmx(headers) {
        ([(axum::http::header::HeaderName::from_static("hx-redirect"), url)], "").into_response()
    } else {
        Redirect::to(url).into_response()
    }
}

/// Build the `Set-Cookie` value for a fresh session.
fn session_cookie(state: &AppState, token: &str) -> String {
    let max_age = state.config.session_ttl_days * 24 * 3600;
    let attrs = state.config.cookie_attributes();
    format!("{SESSION_COOKIE}={token}{attrs}; Max-Age={max_age}")
}

fn clear_cookie(state: &AppState) -> String {
    let attrs = state.config.cookie_attributes();
    format!("{SESSION_COOKIE}={attrs}; Max-Age=0")
}

/// The logged-in user for web pages, or None.
async fn current_user(state: &AppState, headers: &HeaderMap) -> Option<tiny_auth_api::User> {
    let token = tiny_core::web::cookie_value(headers, SESSION_COOKIE)?;
    service::validate_session(state, &token).await.map(|i| i.user)
}

// ---- Pages ----

#[derive(Deserialize)]
pub struct LoginQuery {
    next: Option<String>,
    error: Option<String>,
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginTemplate {
    tr: Tr,
    next: String,
    has_error: bool,
    error: String,
    has_notice: bool,
    notice: String,
    dev_mode: bool,
    has_sent: bool,
    sent_link: String,
    sent_code: String,
    /// The address a link was just asked for: the page shows the code
    /// step for it. Empty = the page asks for the address.
    code_email: String,
}

impl LoginTemplate {
    /// `next` is kept when it passes [`service::sanitize_next`] —
    /// relative paths and suite app URLs — so signing in from another
    /// app returns there.
    fn new(state: &AppState, next: Option<String>, error: Option<String>, tr: Tr) -> Self {
        let next = service::sanitize_next(state, next.as_deref()).unwrap_or_else(|_| "/".to_string());
        let error = error.map(|code| error_text(&tr, &code));
        Self {
            tr,
            next,
            has_error: error.is_some(),
            error: error.unwrap_or_default(),
            has_notice: false,
            notice: String::new(),
            dev_mode: false,
            has_sent: false,
            sent_link: String::new(),
            sent_code: String::new(),
            code_email: String::new(),
        }
    }
}

async fn root(headers: HeaderMap, State(state): State<AppState>) -> Response {
    match current_user(&state, &headers).await {
        Some(user) if user.is_admin() => Redirect::to("/admin").into_response(),
        Some(_) => Redirect::to("/settings").into_response(),
        None => Redirect::to("/login").into_response(),
    }
}

async fn login_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<LoginQuery>) -> Response {
    let mut t = LoginTemplate::new(&state, q.next, q.error, tr(&headers));
    t.dev_mode = state.mailer.is_dev();
    HtmlTemplate(t).into_response()
}

#[derive(Deserialize)]
pub struct LoginForm {
    email: String,
    next: Option<String>,
}

async fn login_submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    crate::ClientAddr(client): crate::ClientAddr,
    Form(form): Form<LoginForm>,
) -> Response {
    let tr = tr(&headers);
    let mut t = LoginTemplate::new(&state, form.next.clone(), None, tr.clone());
    t.dev_mode = state.mailer.is_dev();
    // Counted per client address before the email is looked at, so the
    // refusal says nothing about the address asked for (ADR 59).
    let sent = match service::allow_link_request(&state, &client).await {
        Ok(()) => service::request_sign_in_link(&state, &client, &form.email, form.next.as_deref(), resolve_locale(&headers)).await,
        Err(e) => Err(e),
    };
    match sent {
        Ok(Some(mail)) => {
            // Dev mode (no SMTP): show the mail on the page so local
            // development works without a mail server.
            if t.dev_mode {
                t.has_sent = true;
                t.sent_link = extract_link(&mail.body);
                t.sent_code = extract_code(&mail.body);
            } else {
                t.has_notice = true;
                t.notice = tr.t("login-sent-notice");
            }
        }
        Ok(None) => {
            // Unknown email: same response as above (anti-enumeration).
            t.has_notice = true;
            t.notice = tr.t("login-sent-notice");
        }
        Err(e) => {
            t.has_error = true;
            t.error = e.localized(&tr);
        }
    }
    // The code step follows for every address alike, known or not.
    if !t.has_error {
        t.code_email = form.email.trim().to_string();
    }
    HtmlTemplate(t).into_response()
}

#[derive(Deserialize)]
pub struct RedeemQuery {
    token: Option<String>,
    next: Option<String>,
}

#[derive(Template)]
#[template(path = "redeem.html")]
struct RedeemTemplate {
    tr: Tr,
    token: String,
    next: String,
}

/// Magic-link landing page. Opening the link does NOT sign in: mail
/// security scanners fetch links in incoming mail and would burn the
/// single-use token, and a GET that signs in lets anyone sign a victim
/// into the attacker's account with a crafted link. The page posts the
/// token back with one click instead.
async fn redeem_confirm(headers: HeaderMap, Query(q): Query<RedeemQuery>) -> Response {
    let token = q.token.unwrap_or_default();
    if token.trim().is_empty() {
        return Redirect::to("/login?error=link-invalid").into_response();
    }
    HtmlTemplate(RedeemTemplate { tr: tr(&headers), token, next: q.next.unwrap_or_default() }).into_response()
}

async fn redeem_link(State(state): State<AppState>, Form(q): Form<RedeemQuery>) -> Response {
    let input = RedeemInput { token: q.token, email: None, code: None };
    finish_redeem(&state, input, q.next).await
}

#[derive(Deserialize)]
pub struct CodeForm {
    email: String,
    code: String,
    next: Option<String>,
}

async fn redeem_code(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<CodeForm>) -> Response {
    let input = RedeemInput { token: None, email: Some(form.email.clone()), code: Some(form.code) };
    match service::redeem(&state, &input).await {
        Ok(result) => signed_in(&state, &result.token, result.next, form.next),
        Err(e) => {
            // A wrong code stays on the code step, so a typo doesn't cost
            // a new mail. The address isn't put into a URL for that.
            let code = e.code().map_or_else(|| "error-unknown".to_string(), str::to_string);
            let mut t = LoginTemplate::new(&state, form.next, Some(code), tr(&headers));
            t.dev_mode = state.mailer.is_dev();
            t.code_email = form.email.trim().to_string();
            HtmlTemplate(t).into_response()
        }
    }
}

/// Shared redeem completion for the link: set the session cookie and
/// redirect to `next` (validated by the service layer when the link was
/// created).
async fn finish_redeem(state: &AppState, input: RedeemInput, next: Option<String>) -> Response {
    match service::redeem(state, &input).await {
        Ok(result) => signed_in(state, &result.token, result.next, next),
        Err(e) => {
            // Where the person was going comes along to the next link.
            let next = next.filter(|n| !n.is_empty()).map(|n| format!("&next={}", urlencode(&n))).unwrap_or_default();
            Redirect::to(&format!("/login?error={}{next}", error_param(&e))).into_response()
        }
    }
}

/// The response that signs in: the session cookie and the way on. An
/// explicit `next` must pass the same check as the one stored with the
/// link; otherwise the stored one is used.
fn signed_in(state: &AppState, token: &str, stored_next: String, next: Option<String>) -> Response {
    let target = match next.as_deref().map(|n| service::sanitize_next(state, Some(n))) {
        Some(Ok(n)) => n,
        _ => stored_next,
    };
    let mut res = Redirect::to(&target).into_response();
    res.headers_mut().insert(axum::http::header::SET_COOKIE, session_cookie(state, token).parse().unwrap());
    res
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Some(token) = tiny_core::web::cookie_value(&headers, SESSION_COOKIE) {
        let _ = service::logout(&state, &token).await;
    }
    let mut res = Redirect::to("/login").into_response();
    res.headers_mut().insert(axum::http::header::SET_COOKIE, clear_cookie(&state).parse().unwrap());
    res
}

// ---- Admin ----

struct UserView {
    id: i64,
    is_self: bool,
    email: String,
    name: String,
    role: String,
    created_at: String,
    /// Names of the user's groups.
    groups: Vec<String>,
}

#[derive(Template)]
#[template(path = "admin.html")]
struct AdminTemplate {
    tr: Tr,
    email: String,
    users: Vec<UserView>,
    has_notice: bool,
    notice: String,
    has_error: bool,
    error: String,
    has_sent: bool,
    sent_link: String,
    sent_code: String,
    /// Invite-form mail language picker (i18n plan step 6).
    invite_locales: Vec<SettingsLocaleOption>,
    /// The role picker's options (admin, member, guest).
    roles: Vec<String>,
    /// The roles this admin may grant with an invitation (ADR 59).
    invite_roles: Vec<String>,
    /// What a refused invitation had typed; the form is then open.
    invite_open: bool,
    invite_email: String,
    invite_name: String,
    invite_role: String,
}

/// Admin pages require an admin session cookie; everyone else is sent
/// to the login page.
async fn require_admin_web(state: &AppState, headers: &HeaderMap) -> Result<tiny_auth_api::User, Response> {
    match current_user(state, headers).await {
        Some(user) if user.is_admin() => Ok(user),
        _ => Err(Redirect::to("/login").into_response()),
    }
}

#[derive(Deserialize)]
pub struct AdminQuery {
    invited: Option<String>,
    done: Option<String>,
    error: Option<String>,
}

fn admin_template(
    admin: &tiny_auth_api::User,
    users: Vec<UserView>,
    notice: Option<String>,
    error: Option<String>,
    tr: Tr,
    // Default mail language for the invite picker: the admin's own
    // preference when set, else the request locale (step 6).
    invite_locale_default: &str,
) -> AdminTemplate {
    let invite_locales = Locale::ALL
        .iter()
        .map(|l| SettingsLocaleOption {
            value: l.tag().to_string(),
            label: l.name().to_string(),
            selected: l.tag() == invite_locale_default,
        })
        .collect();
    AdminTemplate {
        tr,
        email: admin.email.clone(),
        users,
        has_notice: notice.is_some(),
        notice: notice.unwrap_or_default(),
        has_error: error.is_some(),
        error: error.unwrap_or_default(),
        has_sent: false,
        sent_link: String::new(),
        sent_code: String::new(),
        invite_locales,
        roles: tiny_auth_api::ROLES.iter().map(|r| r.to_string()).collect(),
        invite_roles: service::grantable_roles(admin).iter().map(|r| r.to_string()).collect(),
        invite_open: false,
        invite_email: String::new(),
        invite_name: String::new(),
        invite_role: tiny_auth_api::ROLE_MEMBER.to_string(),
    }
}

/// The admin's preferred mail locale for invites: their stored
/// preference when set, else the request locale (i18n plan step 6).
fn admin_mail_locale(admin: &tiny_auth_api::User, headers: &HeaderMap) -> String {
    admin.locale.as_deref().and_then(Locale::supported).unwrap_or_else(|| resolve_locale(headers)).tag().to_string()
}

async fn load_users(state: &AppState, me: &str, fmt: &Fmt) -> Vec<UserView> {
    let Ok(users) = db::list_users(&state.pool).await else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(users.len());
    for u in users {
        let groups = db::groups_of_user(&state.pool, u.id).await.unwrap_or_default().into_iter().map(|g| g.name).collect();
        out.push(UserView {
            id: u.id,
            is_self: u.email == me,
            email: u.email,
            name: u.name,
            role: u.role,
            created_at: fmt.datetime(&u.created_at),
            groups,
        });
    }
    out
}

async fn admin_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<AdminQuery>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tr = tr(&headers);
    // `invited` carries the email, `done` a message-key suffix — the
    // text is composed here, in the request locale.
    let notice = q.invited.map(|e| tr.t_var("admin-invite-sent", "email", e)).or_else(|| q.done.map(|k| tr.t(&format!("admin-done-{k}"))));
    let error = q.error.map(|code| error_text(&tr, &code));
    let users = load_users(&state, &admin.email, &Fmt::from_headers(&headers)).await;
    let t = admin_template(&admin, users, notice, error, tr, &admin_mail_locale(&admin, &headers));
    HtmlTemplate(t).into_response()
}

#[derive(Deserialize)]
pub struct InviteForm {
    email: String,
    name: Option<String>,
    /// Mail language picked by the admin (i18n plan step 6); empty =
    /// the admin's own preference, then the request default.
    #[serde(default)]
    locale: String,
    /// The role the account gets (ADR 59); empty = member.
    #[serde(default)]
    role: String,
}

async fn admin_invite(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<InviteForm>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let email = form.email.trim().to_lowercase();
    let name = form.name.unwrap_or_default();
    let role = match form.role.trim() {
        "" => tiny_auth_api::ROLE_MEMBER,
        role => role,
    };
    // Invite mails go out in the language the admin picked, default
    // the admin's own preference, then the request default (step 6).
    let mail_locale = Locale::supported(form.locale.trim())
        .or_else(|| admin.locale.as_deref().and_then(Locale::supported))
        .unwrap_or_else(|| resolve_locale(&headers));
    if !tiny_auth_api::is_plausible_email(&email) {
        return invite_refused(&state, &headers, &admin, (&email, &name, role, mail_locale), "invite-email-invalid").await;
    }
    match service::invite(&state, &admin, &email, &name, role, mail_locale).await {
        Ok(Some(mail)) if state.mailer.is_dev() => {
            // Dev mode: render the page with the mail contents inline.
            let tr = tr(&headers);
            let users = load_users(&state, &admin.email, &Fmt::from_headers(&headers)).await;
            let mut t = admin_template(
                &admin,
                users,
                Some(tr.t_var("admin-invite-dev-notice", "email", email.clone())),
                None,
                tr,
                &admin_mail_locale(&admin, &headers),
            );
            t.has_sent = true;
            t.sent_link = extract_link(&mail.body);
            t.sent_code = extract_code(&mail.body);
            HtmlTemplate(t).into_response()
        }
        Ok(_) => redirect_response(&headers, &format!("/admin?invited={}", urlencode(&email))),
        Err(e) => invite_refused(&state, &headers, &admin, (&email, &name, role, mail_locale), &error_param(&e)).await,
    }
}

/// The admin page with the invitation as it was typed (email, name, role,
/// mail language) and why it was refused.
async fn invite_refused(
    state: &AppState,
    headers: &HeaderMap,
    admin: &tiny_auth_api::User,
    (email, name, role, locale): (&str, &str, &str, Locale),
    code: &str,
) -> Response {
    let tr = tr(headers);
    let error = error_text(&tr, code);
    let users = load_users(state, &admin.email, &Fmt::from_headers(headers)).await;
    let mut t = admin_template(admin, users, None, Some(error), tr, locale.tag());
    t.invite_open = true;
    t.invite_email = email.to_string();
    t.invite_name = name.to_string();
    t.invite_role = role.to_string();
    (StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(t)).into_response()
}

#[derive(Deserialize)]
pub struct RoleForm {
    role: String,
}

/// Finish an admin user action: back to the admin page, with the
/// error (e.g. "last admin") shown when it failed. `ok` is a message
/// key suffix (`admin-done-{ok}`), composed in the request locale.
fn admin_action_result<T>(headers: &HeaderMap, result: Result<T, crate::AppError>, ok: &str) -> Response {
    match result {
        Ok(_) => redirect_response(headers, &format!("/admin?done={}", urlencode(ok))),
        Err(e) => redirect_response(headers, &format!("/admin?error={}", error_param(&e))),
    }
}

async fn admin_set_role(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<RoleForm>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let input = tiny_auth_api::UpdateUserInput { role: form.role };
    let result = match input.validate() {
        Ok(()) => service::set_role(&state, id, &input.role).await.map(|_| ()),
        Err(e) => Err(crate::AppError::bad_request(tr(&headers).t_code(e.code, &e.args))),
    };
    admin_action_result(&headers, result, "role-updated")
}

async fn admin_revoke(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let result = service::revoke_sessions(&state, id).await;
    admin_action_result(&headers, result, "signed-out")
}

async fn admin_remove(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let result = service::remove_user(&state, id).await;
    admin_action_result(&headers, result, "removed")
}

// ---- Groups and capabilities (plan permissions.md) ----

struct GroupRow {
    id: i64,
    name: String,
    members: i64,
    capabilities: usize,
}

#[derive(Template)]
#[template(path = "groups.html")]
struct GroupsTemplate {
    tr: Tr,
    groups: Vec<GroupRow>,
    notice: String,
    error: String,
    /// The create form's value after a refused name.
    name: String,
}

struct MemberOption {
    id: i64,
    label: String,
    role: String,
    checked: bool,
}

struct CapabilityOption {
    key: String,
    label: String,
    checked: bool,
}

struct CapabilityApp {
    name: String,
    /// Switched off: what is granted here rests until it is on again.
    off: bool,
    capabilities: Vec<CapabilityOption>,
}

#[derive(Template)]
#[template(path = "group.html")]
struct GroupTemplate {
    tr: Tr,
    id: i64,
    name: String,
    members: Vec<MemberOption>,
    apps: Vec<CapabilityApp>,
    notice: String,
    error: String,
}

#[derive(Deserialize)]
pub struct GroupQuery {
    done: Option<String>,
    error: Option<String>,
}

/// The message for a group name the form refused, in the request
/// language; `None` when it is fine.
async fn group_name_problem(state: &AppState, tr: &Tr, name: &str, except: Option<i64>) -> Option<String> {
    let input = tiny_auth_api::GroupInput { name: name.to_string() };
    if let Err(e) = input.validate() {
        return Some(tr.t_code(e.code, &e.args));
    }
    match db::group_name_taken(&state.pool, name.trim(), except).await {
        Ok(true) => Some(tr.t_var("group-name-taken", "name", name.trim().to_string())),
        Ok(false) => None,
        Err(e) => Some(e.to_string()),
    }
}

async fn render_groups(state: &AppState, tr: Tr, notice: String, error: String, name: String) -> Response {
    let counts = db::group_member_counts(&state.pool).await.unwrap_or_default();
    let mut groups = Vec::new();
    for g in db::list_groups(&state.pool).await.unwrap_or_default() {
        let capabilities = db::group_capabilities(&state.pool, g.id).await.unwrap_or_default().len();
        let members = counts.iter().find(|(id, _)| *id == g.id).map(|(_, n)| *n).unwrap_or(0);
        groups.push(GroupRow { id: g.id, name: g.name, members, capabilities });
    }
    HtmlTemplate(GroupsTemplate { tr, groups, notice, error, name }).into_response()
}

async fn groups_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<GroupQuery>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let notice = q.done.map(|k| tr.t(&format!("groups-done-{k}"))).unwrap_or_default();
    let error = q.error.map(|code| error_text(&tr, &code)).unwrap_or_default();
    render_groups(&state, tr, notice, error, String::new()).await
}

#[derive(Deserialize)]
pub struct GroupNameForm {
    name: String,
}

async fn group_create(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<GroupNameForm>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tr = tr(&headers);
    if let Some(problem) = group_name_problem(&state, &tr, &form.name, None).await {
        return render_groups(&state, tr, String::new(), problem, form.name).await;
    }
    let input = tiny_auth_api::GroupInput { name: form.name };
    match service::create_group(&state, &input, &admin.email).await {
        Ok(g) => redirect_response(&headers, &format!("/admin/groups/{}?done=created", g.id)),
        Err(e) => {
            let msg = e.localized(&tr);
            render_groups(&state, tr, String::new(), msg, input.name).await
        }
    }
}

async fn render_group(state: &AppState, tr: Tr, id: i64, notice: String, error: String) -> Response {
    let Ok(detail) = service::group_detail(state, id).await else {
        return Redirect::to("/admin/groups").into_response();
    };
    let members = db::list_users(&state.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|u| MemberOption {
            id: u.id,
            checked: detail.members.iter().any(|m| m.id == u.id),
            label: if u.name.is_empty() { u.email } else { format!("{} ({})", u.name, u.email) },
            role: u.role,
        })
        .collect();
    let mut apps: Vec<CapabilityApp> = Vec::new();
    for (key, app, _) in tiny_core::access::CAPABILITIES {
        let option = CapabilityOption {
            key: key.to_string(),
            label: tr.t(&tiny_core::access::capability_label_key(key)),
            checked: detail.capabilities.iter().any(|c| c == key),
        };
        let name = tiny_core::config::SUITE_APPS.iter().find(|(id, ..)| id == app).map(|(_, n, ..)| n.to_string()).unwrap_or_default();
        match apps.iter_mut().find(|a| a.name == name) {
            Some(a) => a.capabilities.push(option),
            None => apps.push(CapabilityApp { name, off: !tiny_core::features::on(app), capabilities: vec![option] }),
        }
    }
    HtmlTemplate(GroupTemplate { tr, id, name: detail.group.name, members, apps, notice, error }).into_response()
}

async fn group_page(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Query(q): Query<GroupQuery>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let notice = q.done.map(|k| tr.t(&format!("groups-done-{k}"))).unwrap_or_default();
    let error = q.error.map(|code| error_text(&tr, &code)).unwrap_or_default();
    render_group(&state, tr, id, notice, error).await
}

/// Save members and capabilities: checkboxes `member_<id>` and
/// `cap_<key>`.
async fn group_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<std::collections::HashMap<String, String>>,
) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut members: Vec<i64> = form.keys().filter_map(|k| k.strip_prefix("member_")?.parse().ok()).collect();
    members.sort_unstable();
    let mut caps: Vec<String> = form.keys().filter_map(|k| k.strip_prefix("cap_")).map(str::to_string).collect();
    caps.sort();
    let result = match service::set_group_members(&state, id, &members, &admin.email).await {
        Ok(_) => service::set_group_capabilities(&state, id, &caps, &admin.email).await,
        Err(e) => Err(e),
    };
    match result {
        Ok(_) => redirect_response(&headers, &format!("/admin/groups/{id}?done=saved")),
        Err(e) => {
            let tr = tr(&headers);
            let msg = e.localized(&tr);
            render_group(&state, tr, id, String::new(), msg).await
        }
    }
}

async fn group_rename(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>, Form(form): Form<GroupNameForm>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tr = tr(&headers);
    if let Some(problem) = group_name_problem(&state, &tr, &form.name, Some(id)).await {
        return render_group(&state, tr, id, String::new(), problem).await;
    }
    let input = tiny_auth_api::GroupInput { name: form.name };
    match service::rename_group(&state, id, &input, &admin.email).await {
        Ok(_) => redirect_response(&headers, &format!("/admin/groups/{id}?done=renamed")),
        Err(e) => {
            let msg = e.localized(&tr);
            render_group(&state, tr, id, String::new(), msg).await
        }
    }
}

async fn group_delete(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    match service::delete_group(&state, id, &admin.email).await {
        Ok(()) => redirect_response(&headers, "/admin/groups?done=deleted"),
        Err(e) => redirect_response(&headers, &format!("/admin/groups?error={}", error_param(&e))),
    }
}

/// Extract the magic link from a mail body (dev-mode display).
fn extract_link(body: &str) -> String {
    body.lines().find(|l| l.starts_with("http")).unwrap_or("").to_string()
}

/// Extract the 6-digit code from a mail body (dev-mode display).
/// Locale-independent (i18n plan step 6): the code is the only
/// standalone 6-digit token outside the link line, whatever the mail
/// language says around it.
fn extract_code(body: &str) -> String {
    body.lines()
        .filter(|l| !l.starts_with("http"))
        .find_map(|l| l.split(|c: char| !c.is_ascii_digit()).find(|tok| tok.len() == 6).map(str::to_string))
        .unwrap_or_default()
}

// ---- Settings (i18n plan step 3: user display preferences) ----

struct SettingsLocaleOption {
    value: String,
    label: String,
    selected: bool,
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsTemplate {
    tr: Tr,
    /// A guest was sent here by an app that isn't open to guests.
    no_access: bool,
    role: String,
    groups: Vec<String>,
    locale_options: Vec<SettingsLocaleOption>,
    time_zone: String,
    /// The meeting link field is shown (integration on, not a guest).
    ask_meeting_url: bool,
    meeting_url: String,
    saved: bool,
    has_error: bool,
    error: String,
    /// The shared settings head with the jump links.
    head: String,
    /// The org settings, for admins.
    org: Option<OrgSummary>,
    /// The programs on the person's own devices (ADR 83).
    devices: Vec<DeviceView>,
    /// A device was just removed.
    device_removed: bool,
    /// The app settings pages this person may open.
    apps: Vec<AppSettingsLink>,
    /// The apps to put on a phone (ADR 105); empty for guests.
    phone_apps: Vec<PhoneApp>,
}

/// An app to open on the phone, before it goes on the home screen.
struct PhoneApp {
    name: String,
    icon: String,
    url: String,
}

/// The org settings at a glance (overview, admins).
struct OrgSummary {
    name: String,
    language: String,
    time_zone: String,
    currency: String,
    logo_url: Option<String>,
}

/// One app's settings page in the overview.
struct AppSettingsLink {
    name: String,
    icon: String,
    url: String,
    /// The page opens, but only to read.
    read_only: bool,
}

impl SettingsTemplate {
    fn new(tr: Tr, user: &tiny_auth_api::User, saved: bool) -> Self {
        let current = user.locale.as_deref().unwrap_or("");
        let mut locale_options =
            vec![SettingsLocaleOption { value: String::new(), label: tr.t("settings-language-default"), selected: current.is_empty() }];
        for locale in Locale::ALL {
            locale_options.push(SettingsLocaleOption {
                value: locale.tag().to_string(),
                label: locale.name().to_string(),
                selected: current == locale.tag(),
            });
        }
        Self {
            tr,
            no_access: false,
            role: user.role.clone(),
            groups: Vec::new(),
            locale_options,
            time_zone: user.time_zone.clone().unwrap_or_default(),
            ask_meeting_url: !user.is_guest() && tiny_core::integrations::enabled(tiny_core::integrations::MEETING_LINKS),
            meeting_url: user.meeting_url.clone().unwrap_or_default(),
            saved,
            has_error: false,
            error: String::new(),
            head: String::new(),
            org: None,
            devices: Vec::new(),
            device_removed: false,
            apps: Vec::new(),
            phone_apps: Vec::new(),
        }
    }

    /// The overview parts below the preferences (plan settings.md,
    /// step 5): the org settings for admins, then every app settings
    /// page this person may open, from the registry
    /// (`tiny_core::config::SETTINGS_PAGES`); apps that are down are
    /// left out.
    async fn with_overview(mut self, state: &AppState, user: &tiny_auth_api::User, fmt: &Fmt) -> Self {
        self.devices = devices::list(&state.pool, user.id)
            .await
            .unwrap_or_else(|e| {
                tracing::error!("reading the devices failed: {e}");
                Vec::new()
            })
            .into_iter()
            .map(|d| DeviceView {
                id: d.id,
                purpose: self.tr.t_enum("device-purpose", &d.purpose),
                confirm: self.tr.t_var(&format!("device-remove-confirm-{}", d.purpose), "name", d.name.as_str()),
                created_at: fmt.datetime(&d.created_at),
                last_used_at: d.last_used_at.map_or_else(|| self.tr.t("device-never-used"), |at| fmt.datetime(&at)),
                name: d.name,
            })
            .collect();
        if user.is_admin() {
            if let Ok(s) = crate::org::settings(&state.pool).await {
                self.org = Some(OrgSummary {
                    name: if s.display_name.is_empty() { self.tr.t("settings-org-unnamed") } else { s.display_name },
                    language: Locale::supported(&s.default_locale).map(|l| l.name().to_string()).unwrap_or(s.default_locale),
                    time_zone: s.time_zone,
                    currency: s.default_currency,
                    logo_url: s.logo_path,
                });
            }
        }
        if !user.is_guest() {
            for app in tiny_core::config::visible_apps() {
                if app.id != "auth" && tiny_core::availability::is_available(&app.url).await {
                    self.phone_apps.push(PhoneApp { name: app.name.to_string(), icon: app.icon.to_string(), url: app.public_url.clone() });
                }
                let Some(page) = app.settings_page() else { continue };
                let changes = user.is_admin() || page.capability.is_some_and(|c| user.can(c));
                if !changes && !page.everyone_reads {
                    continue;
                }
                if !tiny_core::availability::is_available(&app.url).await {
                    continue;
                }
                self.apps.push(AppSettingsLink {
                    name: app.name.to_string(),
                    icon: app.icon.to_string(),
                    url: format!("{}{}", app.public_url.trim_end_matches('/'), page.path),
                    read_only: !changes,
                });
            }
        }
        let mut sections = vec![tiny_ui::SettingsSection::new(self.tr.t("settings-section-personal"), "#preferences")];
        if !user.is_guest() || !self.devices.is_empty() {
            sections.push(tiny_ui::SettingsSection::new(self.tr.t("settings-section-devices"), "#devices"));
        }
        if !self.phone_apps.is_empty() {
            sections.push(tiny_ui::SettingsSection::new(self.tr.t("settings-section-phone"), "#phone"));
        }
        if self.org.is_some() {
            sections.push(tiny_ui::SettingsSection::new(self.tr.t("settings-section-organisation"), "#organisation"));
        }
        if !self.apps.is_empty() {
            sections.push(tiny_ui::SettingsSection::new(self.tr.t("settings-section-apps"), "#apps"));
        }
        // The saved notice stays the page's own: it says when apps follow.
        self.head = tiny_ui::settings_head(&self.tr, &sections, false, false);
        self
    }
}

#[derive(Deserialize)]
pub struct SettingsQuery {
    saved: Option<String>,
    no_access: Option<String>,
    device_removed: Option<String>,
    error: Option<String>,
}

/// The settings page: language and time-zone preference, stored on the
/// user and applied by every app's auth middleware (ahead of the
/// language-switch cookie). Requires a session.
async fn settings_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<SettingsQuery>) -> Response {
    let Some(user) = current_user(&state, &headers).await else {
        return Redirect::to("/login?next=%2Fsettings").into_response();
    };
    let tr = tr(&headers);
    let mut t = SettingsTemplate::new(tr, &user, q.saved.is_some()).with_overview(&state, &user, &Fmt::from_headers(&headers)).await;
    t.device_removed = q.device_removed.is_some();
    if let Some(code) = &q.error {
        t.has_error = true;
        t.error = error_text(&t.tr, code);
    }
    t.no_access = q.no_access.is_some() && user.is_guest();
    t.groups = db::groups_of_user(&state.pool, user.id).await.unwrap_or_default().into_iter().map(|g| g.name).collect();
    HtmlTemplate(t).into_response()
}

#[derive(Deserialize)]
pub struct SettingsForm {
    /// "" = no preference (browser/server default).
    #[serde(default)]
    locale: String,
    /// "" = server default; otherwise an IANA name like Europe/Berlin.
    #[serde(default)]
    time_zone: String,
    /// "" = no link; missing = the form didn't ask, keep the stored one.
    meeting_url: Option<String>,
}

async fn settings_save(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<SettingsForm>) -> Response {
    let Some(user) = current_user(&state, &headers).await else {
        return Redirect::to("/login?next=%2Fsettings").into_response();
    };
    let tr = tr(&headers);
    match service::update_preferences(&state, user.id, &form.locale, &form.time_zone, form.meeting_url.as_deref()).await {
        Ok((locale, _)) => {
            // Keep this browser's choice cookie in step with the saved
            // setting: the cookie ranks first (ADR 30), so without this
            // an older switch choice would hide the new setting.
            let locale = locale.as_deref().and_then(tiny_core::i18n::Locale::supported);
            let cookie = tiny_core::i18n::locale_cookie(locale, state.config.cookie_secure);
            let mut res = Redirect::to("/settings?saved=1").into_response();
            if let Ok(v) = cookie.parse() {
                res.headers_mut().insert(axum::http::header::SET_COOKIE, v);
            }
            res
        }
        Err(e) => {
            let msg = e.localized(&tr);
            let mut t = SettingsTemplate::new(tr, &user, false).with_overview(&state, &user, &Fmt::from_headers(&headers)).await;
            t.has_error = true;
            t.error = msg;
            // Keep the entered values so the user can fix them.
            t.time_zone = form.time_zone.clone();
            if let Some(url) = &form.meeting_url {
                t.meeting_url = url.clone();
            }
            for o in &mut t.locale_options {
                o.selected = o.value == form.locale.trim();
            }
            HtmlTemplate(t).into_response()
        }
    }
}

// ---- Devices (ADR 83) ----

/// One of the person's devices in the settings.
struct DeviceView {
    id: i64,
    name: String,
    purpose: String,
    /// What removing it means, asked before.
    confirm: String,
    created_at: String,
    last_used_at: String,
}

#[derive(Template)]
#[template(path = "device.html")]
struct DeviceTemplate {
    tr: Tr,
    /// The program was let in; the page only says so.
    approved: bool,
    /// The request is unknown, expired or answered.
    gone: bool,
    guest: bool,
    error: Option<String>,
    request: String,
    /// What the program calls itself.
    program: String,
    /// The name in the field, which the person can change.
    name: String,
    purpose: String,
    email: String,
}

impl DeviceTemplate {
    async fn new(state: &AppState, headers: &HeaderMap, user: &tiny_auth_api::User, request: String) -> Result<Self, crate::AppError> {
        let tr = tr(headers);
        let waiting = devices::waiting(&state.pool, &request).await?;
        let (program, purpose) = waiting.as_ref().map(|w| (w.name.clone(), w.purpose.clone())).unwrap_or_default();
        Ok(Self {
            purpose: if purpose.is_empty() { String::new() } else { tr.t(&format!("device-allows-{purpose}")) },
            tr,
            approved: false,
            gone: waiting.is_none(),
            guest: user.is_guest(),
            error: None,
            request,
            name: program.clone(),
            program,
            email: user.email.clone(),
        })
    }
}

#[derive(Deserialize)]
pub struct DeviceQuery {
    #[serde(default)]
    request: String,
    done: Option<String>,
}

/// The page a program on a person's device sends them to. Opening it
/// changes nothing; only the button on it does.
async fn device_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<DeviceQuery>) -> Result<Response, crate::AppError> {
    let Some(user) = current_user(&state, &headers).await else {
        let next = format!("/devices/approve?request={}", urlencode(&q.request));
        return Ok(Redirect::to(&format!("/login?next={}", urlencode(&next))).into_response());
    };
    let mut t = DeviceTemplate::new(&state, &headers, &user, q.request).await?;
    t.approved = q.done.is_some();
    Ok(HtmlTemplate(t).into_response())
}

#[derive(Deserialize)]
pub struct DeviceForm {
    request: String,
    #[serde(default)]
    name: String,
    answer: String,
}

async fn device_answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<DeviceForm>,
) -> Result<Response, crate::AppError> {
    let Some(user) = current_user(&state, &headers).await else {
        return Ok(Redirect::to("/login").into_response());
    };
    if form.answer != "allow" {
        devices::deny(&state, &user, &form.request).await?;
        return Ok(Redirect::to("/settings").into_response());
    }
    match devices::approve(&state, &user, &form.request, &form.name).await {
        Ok(()) => Ok(Redirect::to("/devices/approve?done=1").into_response()),
        Err(e) if e.code().is_some() => {
            let mut t = DeviceTemplate::new(&state, &headers, &user, form.request).await?;
            t.error = Some(e.localized(&t.tr));
            t.name = form.name;
            Ok(HtmlTemplate(t).into_response())
        }
        Err(e) => Err(e),
    }
}

async fn device_remove(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let Some(user) = current_user(&state, &headers).await else {
        return Redirect::to("/login?next=%2Fsettings").into_response();
    };
    match devices::remove(&state, &user, id).await {
        Ok(()) => redirect_response(&headers, "/settings?device_removed=1#devices"),
        Err(e) => redirect_response(&headers, &format!("/settings?error={}", error_param(&e))),
    }
}

/// Inject the session user's display preferences as the internal
/// headers every app's locale/timezone resolution reads (i18n plan
/// step 3) — the same job tiny-auth-client's `auth_mw` does for the
/// other apps, so tiny-auth's own pages honor the setting too.
/// Client-sent copies are stripped first: this middleware is the
/// trust boundary. Mounted on the web + shared routes, not the API
/// (machine interfaces stay English).
pub async fn prefs_mw(State(state): State<AppState>, mut req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let path = req.uri().path().to_string();
    if path.starts_with("/static/") || path == "/api/v1/health" {
        return next.run(req).await;
    }
    let mut signed_in = false;
    {
        let headers = req.headers_mut();
        headers.remove(tiny_core::i18n::USER_LOCALE_HEADER);
        headers.remove(tiny_core::fmt::USER_TZ_HEADER);
        if let Some(token) = tiny_core::web::cookie_value(headers, SESSION_COOKIE) {
            if let Some(info) = service::validate_session(&state, &token).await {
                signed_in = true;
                let set = |headers: &mut HeaderMap, name: &'static str, value: &str| {
                    if let Ok(v) = value.parse() {
                        headers.insert(name, v);
                    }
                };
                if let Some(locale) = &info.user.locale {
                    set(headers, tiny_core::i18n::USER_LOCALE_HEADER, locale);
                }
                if let Some(tz) = &info.user.time_zone {
                    set(headers, tiny_core::fmt::USER_TZ_HEADER, tz);
                }
            }
        }
    }
    if signed_in {
        req.extensions_mut().insert(SignedIn);
    }
    next.run(req).await
}

/// Set on a request by [`prefs_mw`] when its session cookie is valid,
/// so [`require_session_mw`] need not ask the database again.
#[derive(Clone, Copy)]
struct SignedIn;

/// Turn away a request without a valid session, the way the pages do:
/// to the sign-in page. For the shared routes that work on a user's
/// behalf (`tiny_ui::suite_signed_in_routes`); the other apps have
/// their whole router behind tiny-auth-client's check. Must run inside
/// [`prefs_mw`], and fails closed without it.
pub async fn require_session_mw(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    if req.extensions().get::<SignedIn>().is_none() {
        return redirect_response(req.headers(), "/login");
    }
    next.run(req).await
}

// ---- Which apps the org uses (ADR 97) ----

/// An app, or below it one of its areas.
struct AppRow {
    id: &'static str,
    name: String,
    area: bool,
    about: String,
    enabled: bool,
    /// It answers its health check.
    running: bool,
    /// Switching it on changes others as well, so that is asked first.
    asks: bool,
    /// What the switch does, for those who can't see it.
    action_named: String,
}

#[derive(Template)]
#[template(path = "apps.html")]
struct AppsTemplate {
    tr: Tr,
    apps: Vec<AppRow>,
    notice: String,
}

/// The page before a switch that takes something away or others along.
#[derive(Template)]
#[template(path = "app_switch.html")]
struct AppSwitchTemplate {
    tr: Tr,
    id: &'static str,
    enable: bool,
    /// The apps that change with it, as the page names them.
    along: String,
    heading: String,
    paragraphs: Vec<String>,
    action: String,
}

async fn apps_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<OrgQuery>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let off = match crate::org::settings(&state.pool).await {
        Ok(s) => s.switched_off,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, tr.t("error-unknown")).into_response(),
    };
    // All at once: one that doesn't answer takes a second.
    let mut checks = tokio::task::JoinSet::new();
    for app in tiny_core::config::suite_apps() {
        checks.spawn(async move { (app.id, tiny_core::availability::is_running(&app.url).await) });
    }
    let running: std::collections::HashMap<&str, bool> = checks.join_all().await.into_iter().collect();
    let is_on = |id: &str| !off.iter().any(|o| o == id);
    let row = |id: &'static str, name: String, area: bool, running: bool| {
        let enabled = is_on(id);
        let action = if enabled { "integrations-switch-off" } else { "integrations-switch-on" };
        AppRow {
            id,
            about: tr.t_enum("app-about", &text_key(id)),
            enabled,
            running,
            asks: !crate::org::related(id, true, &off).is_empty(),
            action_named: tr.t_var(&format!("{action}-named"), "name", name.as_str()),
            name,
            area,
        }
    };
    let mut apps = Vec::new();
    for (id, name, ..) in tiny_core::config::SUITE_APPS.iter().filter(|(id, ..)| tiny_core::features::is_feature(id)) {
        apps.push(row(id, name.to_string(), false, running.get(id).copied().unwrap_or_default()));
        // Of an app that is off nothing is there, whatever its areas say.
        if is_on(id) {
            apps.extend(tiny_core::features::areas_of(id).map(|a| row(a.id, tiny_ui::area_name(&tr, a.id), true, true)));
        }
    }
    let notice = match q.done.as_deref() {
        Some("on") => tr.t("apps-switched-on"),
        Some("off") => tr.t("apps-switched-off"),
        Some("area-on") => tr.t("apps-area-switched-on"),
        Some("area-off") => tr.t("apps-area-switched-off"),
        _ => String::new(),
    };
    HtmlTemplate(AppsTemplate { tr, apps, notice }).into_response()
}

/// How message keys spell the id of an area (`crm.deals`).
fn text_key(id: &str) -> String {
    id.replace('.', "-")
}

async fn app_switch_page(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let area = tiny_core::features::area(&id);
    let app = || tiny_core::config::SUITE_APPS.iter().find(|(a, ..)| *a == id && tiny_core::features::is_feature(a));
    let Some((id, name)) =
        area.map(|a| (a.id, tiny_ui::area_name(&tr, a.id))).or_else(|| app().map(|(id, name, ..)| (*id, name.to_string())))
    else {
        return (StatusCode::NOT_FOUND, tr.t("error-unknown")).into_response();
    };
    let off = match crate::org::settings(&state.pool).await {
        Ok(s) => s.switched_off,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, tr.t("error-unknown")).into_response(),
    };
    let enable = off.iter().any(|o| o == id);
    let along = crate::org::related(id, enable, &off);
    let mut paragraphs = Vec::new();
    if !enable {
        paragraphs.push(tr.t_enum("app-loss", &text_key(id)));
    }
    if !along.is_empty() {
        let args = [("name".to_string(), name.clone()), ("apps".to_string(), crate::org::app_names(&along))];
        paragraphs.push(tr.t_code(if enable { "apps-on-along" } else { "apps-off-along" }, &args));
    }
    if !enable {
        paragraphs.push(tr.t(if area.is_some() { "apps-area-off-stays" } else { "apps-off-stays" }));
    }
    let page = AppSwitchTemplate {
        id,
        enable,
        along: along.join(","),
        heading: tr.t_var(if enable { "apps-on-heading" } else { "apps-off-heading" }, "name", name.as_str()),
        paragraphs,
        action: tr.t(match (enable, along.is_empty()) {
            (true, true) => "integrations-switch-on",
            (true, false) => "apps-switch-on-together",
            (false, true) => "integrations-switch-off",
            (false, false) => "apps-switch-off-together",
        }),
        tr,
    };
    HtmlTemplate(page).into_response()
}

#[derive(Deserialize)]
struct AppSwitchForm {
    enabled: bool,
    /// The apps the page said would change along.
    #[serde(default)]
    along: String,
}

async fn app_switch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<AppSwitchForm>,
) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let along: Vec<&str> = form.along.split(',').collect();
    match crate::org::set_feature(&state, &admin, &id, form.enabled, crate::org::Along::These(&along)).await {
        Ok(_) => {
            let area = if tiny_core::features::area(&id).is_some() { "area-" } else { "" };
            redirect_response(&headers, &format!("/admin/apps?done={area}{}", if form.enabled { "on" } else { "off" }))
        }
        // Someone else changed an app in between: ask again.
        Err(crate::AppError::ConflictCode { .. }) => redirect_response(&headers, &format!("/admin/apps/{}", urlencode(&id))),
        Err(e) => e.into_response(),
    }
}

// ---- Integrations (plan integrations.md, step 1) ----

struct IntegrationRow {
    id: String,
    name: String,
    about: String,
    enabled: bool,
    /// Where it is set up, in the app that uses it; empty when the
    /// switch is all there is, or while it is off.
    setup_url: String,
    /// `setup` or `attention`, as the app reports it; else empty.
    state: String,
}

#[derive(Template)]
#[template(path = "integrations.html")]
struct IntegrationsTemplate {
    tr: Tr,
    integrations: Vec<IntegrationRow>,
    notice: String,
}

async fn integrations_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<OrgQuery>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let on = match crate::org::settings(&state.pool).await {
        Ok(s) => s.integrations,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, tr.t("error-unknown")).into_response(),
    };
    let mut states = std::collections::HashMap::new();
    if let Some(secret) = state.config.stack_secret.as_deref() {
        for (id, ..) in tiny_core::integrations::SETUP_PAGES.iter().filter(|(id, ..)| on.iter().any(|o| o == id)) {
            if let Some(s) = tiny_core::integrations::setup_state(id, secret).await {
                states.insert(*id, s);
            }
        }
    }
    let integrations = tiny_core::integrations::INTEGRATIONS
        .iter()
        // One that lives in an app the org doesn't use has no place here.
        .filter(|id| !tiny_core::integrations::SETUP_PAGES.iter().any(|(i, app, _)| i == *id && !tiny_core::features::on(app)))
        .map(|id| IntegrationRow {
            state: states.remove(id).filter(|s| s == "setup" || s == "attention").unwrap_or_default(),
            id: id.to_string(),
            name: tr.t_enum("integration-name", id),
            about: tr.t_enum("integration-about", id),
            enabled: on.iter().any(|o| o == id),
            setup_url: if on.iter().any(|o| o == id) { tiny_core::integrations::setup_url(id).unwrap_or_default() } else { String::new() },
        })
        .collect();
    let notice = match q.done.as_deref() {
        Some("on") => tr.t("integrations-switched-on"),
        Some("off") => tr.t("integrations-switched-off"),
        _ => String::new(),
    };
    HtmlTemplate(IntegrationsTemplate { tr, integrations, notice }).into_response()
}

#[derive(Deserialize)]
struct IntegrationForm {
    enabled: bool,
}

async fn integration_save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(form): Form<IntegrationForm>,
) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    match crate::org::set_integration(&state, &admin, &id, form.enabled).await {
        Ok(_) => redirect_response(&headers, if form.enabled { "/admin/integrations?done=on" } else { "/admin/integrations?done=off" }),
        Err(e) => e.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::tr_for;
    use crate::service::render_mail;

    const LINK: &str = "http://127.0.0.1:3003/redeem?token=abc123&next=%2F";

    /// i18n plan step 6 guard: the dev-mode extraction must recover
    /// the link + code from a mail body in EVERY locale — the mail
    /// layout contract (link on its own line, code as the only
    /// standalone 6-digit token outside it) is what makes this work.
    #[test]
    fn mail_extraction_round_trips_in_every_locale() {
        for locale in Locale::ALL {
            let tr = tr_for(locale);
            for purpose in ["login", "invite"] {
                let (_subject, body) = render_mail(&tr, purpose, "Anna", LINK, "963524", 15, 72);
                assert_eq!(extract_link(&body), LINK, "{locale:?} {purpose} link");
                assert_eq!(extract_code(&body), "963524", "{locale:?} {purpose} code");
            }
        }
    }

    #[test]
    fn english_mail_body_is_unchanged() {
        let (subject, body) = render_mail(&tr_for(Locale::En), "login", "Anna", LINK, "963524", 15, 72);
        assert_eq!(subject, "Your sign-in link");
        assert_eq!(
            body,
            format!(
                "Hi Anna,\n\nSign in to your workspace:\n{LINK}\n\nOr enter this 6-digit code: 963524\n\nThe link and code expire in 15 minutes and can be used once.\n"
            )
        );
        let (subject, body) = render_mail(&tr_for(Locale::En), "invite", "", LINK, "963524", 15, 72);
        assert_eq!(subject, "You're invited to the team");
        assert!(body.starts_with("Hi,\n"), "empty name greeting: {body:?}");
        assert!(body.contains("expire in 72 hours"), "{body:?}");
    }

    #[test]
    fn german_mail_is_translated() {
        let (subject, body) = render_mail(&tr_for(Locale::De), "login", "Anna", LINK, "963524", 15, 72);
        assert_eq!(subject, "Dein Anmeldelink");
        assert!(body.starts_with("Hallo Anna,\n"), "{body:?}");
        assert!(body.contains("6-stelligen Code ein: 963524"), "{body:?}");
        assert!(body.contains("15 Minuten"), "{body:?}");
        assert_ne!(body, render_mail(&tr_for(Locale::En), "login", "Anna", LINK, "963524", 15, 72).1);
    }

    #[test]
    fn expiry_uses_singular_and_plural() {
        let body = |locale, purpose, minutes, hours| render_mail(&tr_for(locale), purpose, "", LINK, "963524", minutes, hours).1;
        assert!(body(Locale::En, "login", 1, 72).contains("expire in 1 minute and"));
        assert!(body(Locale::En, "invite", 15, 1).contains("expire in 1 hour and"));
        assert!(body(Locale::De, "login", 1, 72).contains("1 Minute gültig"));
        assert!(body(Locale::De, "invite", 15, 1).contains("1 Stunde gültig"));
        assert!(body(Locale::De, "invite", 15, 72).contains("72 Stunden gültig"));
    }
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

// ---- Organisation (plan settings.md, step 2) ----

#[derive(Template)]
#[template(path = "organization.html")]
struct OrgTemplate {
    tr: Tr,
    display_name: String,
    locale_options: Vec<SettingsLocaleOption>,
    time_zone: String,
    default_currency: String,
    /// `/api/v1/org/logo?v=…`, empty without a logo.
    logo_path: String,
    /// Shown while nothing has been saved: the values come from the
    /// server's configuration.
    from_env: bool,
    notice: String,
    error: String,
}

impl OrgTemplate {
    fn new(tr: Tr, s: &tiny_auth_api::OrgSettings, from_env: bool) -> Self {
        let locale_options = Locale::ALL
            .iter()
            .map(|l| SettingsLocaleOption {
                value: l.tag().to_string(),
                label: l.name().to_string(),
                selected: l.tag() == s.default_locale,
            })
            .collect();
        Self {
            tr,
            display_name: s.display_name.clone(),
            locale_options,
            time_zone: s.time_zone.clone(),
            default_currency: s.default_currency.clone(),
            logo_path: s.logo_path.clone().unwrap_or_default(),
            from_env,
            notice: String::new(),
            error: String::new(),
        }
    }
}

async fn org_saved_yet(state: &AppState) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM org_settings").fetch_one(&state.pool).await.unwrap_or(0) > 0
}

async fn render_org(state: &AppState, tr: Tr, notice: String, error: String) -> Response {
    let settings = match crate::org::settings(&state.pool).await {
        Ok(s) => s,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, tr.t("error-unknown")).into_response(),
    };
    let mut t = OrgTemplate::new(tr, &settings, !org_saved_yet(state).await);
    t.notice = notice;
    t.error = error;
    HtmlTemplate(t).into_response()
}

#[derive(Deserialize)]
pub struct OrgQuery {
    done: Option<String>,
}

async fn org_page(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<OrgQuery>) -> Response {
    if let Err(r) = require_admin_web(&state, &headers).await {
        return r;
    }
    let tr = tr(&headers);
    let notice = match q.done.as_deref() {
        Some("saved") => tr.t("org-saved"),
        Some("logo") => tr.t("org-logo-saved"),
        Some("logo-removed") => tr.t("org-logo-removed"),
        _ => String::new(),
    };
    render_org(&state, tr, notice, String::new()).await
}

#[derive(Deserialize)]
pub struct OrgForm {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    default_locale: String,
    #[serde(default)]
    time_zone: String,
    #[serde(default)]
    default_currency: String,
}

async fn org_save(State(state): State<AppState>, headers: HeaderMap, Form(form): Form<OrgForm>) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tr = tr(&headers);
    let input = tiny_auth_api::OrgSettingsInput {
        display_name: form.display_name,
        default_locale: form.default_locale,
        time_zone: form.time_zone,
        // "eur" is meant as EUR.
        default_currency: form.default_currency.trim().to_ascii_uppercase(),
    };
    match crate::org::save(&state, &admin, &input).await {
        Ok(_) => redirect_response(&headers, "/admin/organization?done=saved"),
        Err(e) => {
            // Show what was entered, with the reason it was refused.
            let msg = e.localized(&tr);
            let current = crate::org::settings(&state.pool).await.unwrap_or_else(|_| crate::org::env_defaults());
            let entered = tiny_auth_api::OrgSettings {
                display_name: input.display_name,
                default_locale: input.default_locale,
                time_zone: input.time_zone,
                default_currency: input.default_currency,
                logo_path: current.logo_path,
                integrations: current.integrations,
                switched_off: current.switched_off,
            };
            let mut t = OrgTemplate::new(tr, &entered, false);
            t.error = msg;
            HtmlTemplate(t).into_response()
        }
    }
}

/// The logo form: one file field named `logo`.
async fn org_logo_upload(State(state): State<AppState>, headers: HeaderMap, mut form: axum::extract::Multipart) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    let tr = tr(&headers);
    let mut bytes = Vec::new();
    while let Ok(Some(field)) = form.next_field().await {
        if field.name() == Some("logo") {
            match field.bytes().await {
                Ok(b) => bytes = b.to_vec(),
                Err(_) => return render_org(&state, tr.clone(), String::new(), tr.t("logo-empty")).await,
            }
        }
    }
    match crate::org::set_logo(&state, &admin, &bytes).await {
        Ok(_) => redirect_response(&headers, "/admin/organization?done=logo"),
        Err(e) => {
            let msg = e.localized(&tr);
            render_org(&state, tr, String::new(), msg).await
        }
    }
}

async fn org_logo_remove(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let admin = match require_admin_web(&state, &headers).await {
        Ok(u) => u,
        Err(r) => return r,
    };
    match crate::org::remove_logo(&state, &admin).await {
        Ok(_) => redirect_response(&headers, "/admin/organization?done=logo-removed"),
        Err(e) => {
            let tr = tr(&headers);
            let msg = e.localized(&tr);
            render_org(&state, tr, String::new(), msg).await
        }
    }
}
