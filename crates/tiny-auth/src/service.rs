//! Business flows shared by the HTTP API and the web UI.

use crate::db;
use crate::mailer::SentMail;
use crate::tokens::{random_code, random_token, sha256_hex};
use crate::{AppError, AppState};
use tiny_auth_api::{
    Group, GroupDetail, GroupInput, RedeemInput, RedeemResult, SessionInfo, User, UserSummary, ROLES, ROLE_ADMIN, ROLE_MEMBER,
};
use tiny_core::web::{html_escape, urlencode};

/// Wrong code guesses a single magic token tolerates before its code
/// stops working (the link keeps working).
pub const MAX_ATTEMPTS_PER_TOKEN: i64 = 5;
/// Wrong code guesses per email within [`CODE_FAILURE_WINDOW`] before
/// code sign-in for that email is refused.
pub const MAX_CODE_FAILURES: i64 = 10;
pub const CODE_FAILURE_WINDOW: &str = "-60 minutes";
/// Link/code requests per email and client address within
/// [`LINK_REQUEST_WINDOW`]; more are dropped silently (same response,
/// no mail). Per client, so nobody uses up someone else's (ADR 68).
pub const MAX_LINK_REQUESTS: i64 = 5;
/// The same for one email whoever asks: the bound on how many mails a
/// person can be sent.
pub const MAX_LINK_REQUESTS_PER_EMAIL: i64 = 20;
pub const LINK_REQUEST_WINDOW: &str = "-15 minutes";
/// Sign-in link requests per client address within
/// [`LINK_REQUEST_WINDOW`], whatever email they ask for (ADR 59).
/// Higher than the limit per email: an office behind one address
/// shares it.
pub const MAX_LINK_REQUESTS_PER_CLIENT: i64 = 20;
/// Client addresses counted at a time; past that the rest share one
/// counter, so the table stays bounded.
pub const MAX_THROTTLED_CLIENTS: i64 = 10_000;
/// The counter those share. Not an address, so no client can pick it.
const OVERFLOW_CLIENT: &str = "overflow";

/// Count a sign-in link request against the client address it came
/// from, before anything is known about the email it asks for: the
/// answer is the same for an address with an account and one without,
/// so saying "too many" gives nothing away. Kept apart from the wrong
/// code counter (`code_failures`): asking for links never blocks
/// someone's code or link from working.
pub async fn allow_link_request(state: &AppState, client: &str) -> Result<(), AppError> {
    let allowed = db::count_link_request(
        &state.pool,
        client,
        LINK_REQUEST_WINDOW,
        MAX_LINK_REQUESTS_PER_CLIENT,
        MAX_THROTTLED_CLIENTS,
        OVERFLOW_CLIENT,
    )
    .await?;
    if !allowed {
        tracing::warn!(target: "audit", log = "audit", event = "link_request.throttled", client);
        return Err(coded(LINK_REQUESTS_THROTTLED, &[]));
    }
    Ok(())
}

/// The code of [`allow_link_request`]'s refusal (the API answers 429).
pub const LINK_REQUESTS_THROTTLED: &str = "link-requests-throttled";

/// The roles `inviter` may grant with an invitation: their own and
/// those below it ([`ROLES`] lists the most rights first), so nobody
/// hands out more than they hold. Only admins invite today, and they
/// may grant every role; the rule is here so it stays true if inviting
/// is ever opened to others.
pub fn grantable_roles(inviter: &User) -> &'static [&'static str] {
    match ROLES.iter().position(|r| *r == inviter.role) {
        Some(own) => &ROLES[own..],
        None => &[],
    }
}

/// Invite `email` to create an account with `role` (ADR 59). The
/// caller has checked that `inviter` may invite at all.
pub async fn invite(
    state: &AppState,
    inviter: &User,
    email: &str,
    name: &str,
    role: &str,
    locale: tiny_core::i18n::Locale,
) -> Result<Option<SentMail>, AppError> {
    if !ROLES.contains(&role) {
        return Err(coded("role-invalid", &[("allowed", ROLES.join(", "))]));
    }
    if !grantable_roles(inviter).contains(&role) {
        return Err(AppError::Forbidden(format!("inviting with role {role} needs that role or a higher one")));
    }
    let email_norm = email.trim().to_lowercase();
    match db::get_user_by_email(&state.pool, &email_norm).await {
        Ok(_) => return Err(coded("invite-user-exists", &[])),
        Err(sqlx::Error::RowNotFound) => {}
        Err(e) => return Err(e.into()),
    }
    let mail = issue_link(state, &email_norm, LinkRequest { purpose: "invite", name, role, ..LinkRequest::sign_in(None, locale) }).await?;
    tracing::info!(target: "audit", log = "audit", event = "user.invited", user = %email_norm, role, by = %inviter.email);
    Ok(mail)
}

/// Sanitize a post-login redirect target: same-origin relative paths
/// and URLs whose origin (scheme, host, port) exactly matches tiny-auth
/// or a suite app's public URL are allowed; anything else is rejected.
pub fn sanitize_next(state: &AppState, next: Option<&str>) -> Result<String, AppError> {
    use tiny_core::security::{http_origin, is_safe_relative_path};
    let Some(next) = next.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok("/".to_string());
    };
    if is_safe_relative_path(next) {
        return Ok(next.to_string());
    }
    let invalid = || coded("redirect-invalid", &[]);
    let origin = http_origin(next).ok_or_else(invalid)?;
    let mut allowed = vec![state.config.public_url.clone()];
    allowed.extend(tiny_core::config::suite_apps().iter().map(|a| a.public_url.clone()));
    if allowed.iter().filter_map(|u| http_origin(u)).any(|o| o == origin) {
        return Ok(next.to_string());
    }
    Err(invalid())
}

/// Render the mail subject + body in the given locale (i18n plan
/// step 6). The body layout is fixed — greeting, intro, the link on
/// its own line, the code line, the expiry line — so the dev-mode
/// extraction in `web.rs` (link = line starting with "http", code =
/// the 6-digit token) works in every locale. `purpose` selects the
/// subject and whether the expiry reads in minutes (sign-in) or
/// hours (invite).
pub(crate) fn render_mail(
    tr: &tiny_core::i18n::Tr,
    purpose: &str,
    name: &str,
    link: &str,
    code: &str,
    token_ttl_minutes: i64,
    invite_ttl_hours: i64,
) -> (String, String) {
    let subject = tr.t(if purpose == "invite" { "mail-invite-subject" } else { "mail-signin-subject" });
    let expiry = if purpose == "invite" {
        tr.t_var("mail-expiry-hours", "count", invite_ttl_hours)
    } else {
        tr.t_var("mail-expiry-minutes", "count", token_ttl_minutes)
    };
    let greeting = tr.t_var("mail-greeting", "name", if name.is_empty() { String::new() } else { format!(" {name}") });
    let body = format!(
        "{greeting}\n\n{}\n{link}\n\n{}\n\n{}\n",
        tr.t("mail-signin-intro"),
        tr.t_var("mail-code-line", "code", code),
        tr.t_var("mail-expiry-line", "expiry", expiry),
    );
    (subject, body)
}

/// What a magic link is asked for.
struct LinkRequest<'a> {
    /// The client address the request came from; empty for links the
    /// app sends by itself or for an admin.
    client: &'a str,
    next: Option<&'a str>,
    purpose: &'a str,
    name: &'a str,
    /// Fallback locale for the mail (i18n plan step 6). For sign-in
    /// mails the recipient's stored preference wins when set; for
    /// invites this is the language the inviting admin picked.
    locale: tiny_core::i18n::Locale,
    /// The role an invitation grants; sign-in links don't look at it.
    role: &'a str,
}

impl<'a> LinkRequest<'a> {
    fn sign_in(next: Option<&'a str>, locale: tiny_core::i18n::Locale) -> Self {
        LinkRequest { client: "", next, purpose: "login", name: "", locale, role: ROLE_MEMBER }
    }
}

/// Request a magic link + code. Returns the sent mail (dev mode shows it on
/// the page). For `login` purpose, mail is only sent when the user exists —
/// callers must still respond identically either way (anti-enumeration).
pub async fn request_link(
    state: &AppState,
    email: &str,
    next: Option<&str>,
    purpose: &str,
    name: &str,
    locale: tiny_core::i18n::Locale,
) -> Result<Option<SentMail>, AppError> {
    issue_link(state, email, LinkRequest { purpose, name, ..LinkRequest::sign_in(next, locale) }).await
}

/// [`request_link`] for a sign-in link somebody asked for from the
/// address `client` (the sign-in page and the API).
pub async fn request_sign_in_link(
    state: &AppState,
    client: &str,
    email: &str,
    next: Option<&str>,
    locale: tiny_core::i18n::Locale,
) -> Result<Option<SentMail>, AppError> {
    issue_link(state, email, LinkRequest { client, ..LinkRequest::sign_in(next, locale) }).await
}

async fn issue_link(state: &AppState, email: &str, request: LinkRequest<'_>) -> Result<Option<SentMail>, AppError> {
    let LinkRequest { client, next, purpose, name, mut locale, role } = request;
    let next = sanitize_next(state, next)?;
    let email_norm = email.trim().to_lowercase();
    if purpose == "login" {
        match db::get_user_by_email(&state.pool, &email_norm).await {
            Ok(user) => {
                // The mail goes out in the recipient's own language
                // when they have one (i18n plan step 6).
                if let Some(l) = user.locale.as_deref().and_then(tiny_core::i18n::Locale::supported) {
                    locale = l;
                }
            }
            Err(sqlx::Error::RowNotFound) => return Ok(None),
            Err(e) => return Err(e.into()),
        }
    }
    // Rate limit per email: further requests are dropped with the same
    // response (anti-enumeration), so nobody can mail-bomb a user or
    // mint codes to guess faster. Counted per client first, so somebody
    // else's requests don't use up the person's own (ADR 68). Counted
    // and stored in one transaction, so requests that arrive together
    // can't each pass the limit or leave a code of their own.
    // A new link replaces older unused ones: only one code is ever
    // guessable per email. Links another client asked for keep working,
    // only their codes stop: a stranger asking for a link must not
    // cancel the one a person is about to click.
    let token = random_token();
    let code = random_code();
    // Invites get a longer lifetime than sign-in links: the invitee
    // may not read their mail within minutes (ADR 24).
    let ttl = if purpose == "invite" {
        format!("+{} hours", state.config.invite_ttl_hours)
    } else {
        format!("+{} minutes", state.config.token_ttl_minutes)
    };
    let issued = db::issue_magic_token(
        &state.pool,
        db::NewMagicToken {
            token_hash: &sha256_hex(&token),
            code_hash: &sha256_hex(&code),
            email: &email_norm,
            purpose,
            name,
            next_url: &next,
            ttl_modifier: &ttl,
            role,
            client,
            window_modifier: LINK_REQUEST_WINDOW,
            max_by_client: MAX_LINK_REQUESTS,
            max_in_all: MAX_LINK_REQUESTS_PER_EMAIL,
            max_attempts: MAX_ATTEMPTS_PER_TOKEN,
        },
    )
    .await?;
    if !issued {
        tracing::warn!("link request rate limit hit for {email_norm}; no mail sent");
        return Ok(None);
    }
    let link = format!("{}/redeem?token={}&next={}", state.config.public_url, token, urlencode(&next));
    let (subject, body) = render_mail(
        &crate::i18n::tr_for(locale),
        purpose,
        name,
        &link,
        &code,
        state.config.token_ttl_minutes,
        state.config.invite_ttl_hours,
    );
    if purpose == "login" && state.mailer.is_configured() {
        // Real SMTP: send in the background so a known email doesn't
        // take measurably longer to answer than an unknown one
        // (timing-based account enumeration). Failures are logged.
        let mailer = state.mailer.clone();
        let (to, subj, text) = (email_norm.clone(), subject.clone(), body.clone());
        tokio::spawn(async move {
            // A shutdown waits a moment for this mail (tiny_core::serve).
            let _busy = tiny_core::serve::busy();
            if let Err(e) = mailer.send(&to, &subj, &text).await {
                tracing::error!("could not deliver mail to {to}: {e}");
            }
        });
        return Ok(Some(SentMail { to: email_norm, subject, body }));
    }
    let mail = match state.mailer.send(&email_norm, &subject, &body).await {
        Ok(mail) => mail,
        Err(e) => {
            // Anti-enumeration (ADR 17/21): a delivery failure must not
            // change the response for known vs unknown emails — log
            // loudly and respond as if no mail was sent.
            tracing::error!("could not deliver mail to {email_norm}: {e}");
            return Ok(None);
        }
    };
    if state.mailer.is_dev() {
        // Dev mode (ADR 19): publish the fresh link + code to the dev
        // toolbar so it shows on every page. Email is user input —
        // escape it; the link is built from hex token + urlencoded
        // next, the code is 6 digits.
        state.dev_toolbar.set_extra_html(format!(
            "latest: <a href=\"{link}\">sign-in link</a> for {} · code <code>{code}</code>",
            html_escape(&email_norm)
        ));
    }
    Ok(Some(mail))
}

/// Redeem a magic token (URL token or email+code) for a session token.
pub async fn redeem(state: &AppState, input: &RedeemInput) -> Result<RedeemResult, AppError> {
    let magic = if let Some(token) = input.token.as_ref().filter(|t| !t.trim().is_empty()) {
        let magic = db::find_token_by_hash(&state.pool, &sha256_hex(token.trim())).await?.ok_or_else(|| unauthorized("link-invalid"))?;
        if !db::mark_token_used(&state.pool, magic.id).await? {
            // A concurrent redeem won the race for this token.
            return Err(unauthorized("link-invalid"));
        }
        magic
    } else if let (Some(email), Some(code)) =
        (input.email.as_ref().filter(|e| !e.trim().is_empty()), input.code.as_ref().filter(|c| !c.trim().is_empty()))
    {
        let email = email.trim().to_lowercase();
        // Brute-force limits: a 6-digit code space is small. Checked and
        // counted in one transaction, so a burst of guesses gets no more
        // tries than the same guesses one after another.
        let checked =
            db::redeem_code(&state.pool, &email, &sha256_hex(code.trim()), CODE_FAILURE_WINDOW, MAX_CODE_FAILURES, MAX_ATTEMPTS_PER_TOKEN)
                .await?;
        match checked {
            db::CodeCheck::Redeemed(magic) => *magic,
            db::CodeCheck::Wrong { failures } => {
                // The code itself stays out of the log.
                tracing::warn!(target: "audit", log = "audit", event = "sign_in.code_wrong", user = %email, failures);
                return Err(unauthorized("link-invalid"));
            }
            db::CodeCheck::Locked => {
                tracing::warn!(target: "audit", log = "audit", event = "sign_in.code_locked", user = %email);
                return Err(unauthorized("code-attempts-exceeded"));
            }
        }
    } else {
        return Err(coded("redeem-input-required", &[]));
    };

    let user = match db::get_user_by_email(&state.pool, &magic.email).await {
        Ok(u) => u,
        Err(sqlx::Error::RowNotFound) if magic.purpose == "invite" => {
            // The role the inviter chose (ADR 59); the users table
            // refuses anything that isn't a role.
            let user = db::create_user(&state.pool, &magic.email, &magic.name, &magic.role).await?;
            tracing::info!(target: "audit", log = "audit", event = "user.created", user = %user.email, role = %user.role);
            user
        }
        Err(sqlx::Error::RowNotFound) => return Err(unauthorized("account-missing")),
        Err(e) => return Err(e.into()),
    };

    let token = random_token();
    let ttl = format!("+{} days", state.config.session_ttl_days);
    db::create_session(&state.pool, &sha256_hex(&token), user.id, &ttl).await?;

    let next = if magic.next_url.is_empty() { "/".to_string() } else { magic.next_url };
    // The redeemed link is consumed — clear it from the dev toolbar.
    state.dev_toolbar.set_extra_html("");
    Ok(RedeemResult { token, user, next })
}

/// Resolve a session token to its user; None when invalid/expired.
pub async fn validate_session(state: &AppState, token: &str) -> Option<SessionInfo> {
    let (mut user, expires_at) = db::get_session_user(&state.pool, &sha256_hex(token)).await.ok().flatten()?;
    // Groups and capabilities travel with the session (plan
    // permissions.md); apps cache the answer for 60 s.
    db::load_access(&state.pool, &mut user).await.ok()?;
    Some(SessionInfo { user, expires_at })
}

pub async fn logout(state: &AppState, token: &str) -> Result<(), AppError> {
    db::delete_session(&state.pool, &sha256_hex(token)).await?;
    Ok(())
}

// ---- User lifecycle (ADR 24) ----

/// Save display preferences (i18n plan step 3). Empty input clears the
/// preference; a set locale must be a supported language and a set
/// time zone a known IANA name. Returns the normalized values stored.
/// Save only the display language (the language switch, ADR 30).
/// `None` or an empty tag clears it. Unsupported tags are rejected
/// with the `locale-invalid` code.
pub async fn update_locale(state: &AppState, user_id: i64, locale: Option<&str>) -> Result<Option<String>, AppError> {
    let locale = match locale.map(str::trim).filter(|t| !t.is_empty()) {
        None => None,
        Some(tag) => match tiny_core::i18n::Locale::supported(tag) {
            Some(l) => Some(l.tag().to_string()),
            None => return Err(AppError::bad_request_code("locale-invalid", crate::i18n::tr_en().t_var("locale-invalid", "value", tag))),
        },
    };
    db::update_locale(&state.pool, user_id, locale.as_deref()).await?;
    tracing::info!(target: "audit", log = "audit", event = "user.preferences_changed", user_id, locale = ?locale);
    Ok(locale)
}

pub async fn update_preferences(
    state: &AppState,
    user_id: i64,
    locale: &str,
    time_zone: &str,
    meeting_url: Option<&str>,
) -> Result<(Option<String>, Option<String>), AppError> {
    // `None`: the form had no such field (integration off), keep it.
    let meeting_url = meeting_url.map(tiny_auth_api::check_meeting_url).transpose().map_err(crate::i18n::validation_err)?;
    let locale = match locale.trim() {
        "" => None,
        tag => match tiny_core::i18n::Locale::supported(tag) {
            Some(l) => Some(l.tag().to_string()),
            None => return Err(coded("locale-invalid", &[("value", tag.to_string())])),
        },
    };
    let time_zone = match time_zone.trim() {
        "" => None,
        name => match tiny_core::fmt::parse_time_zone(name) {
            Some(_) => Some(name.to_string()),
            None => return Err(coded("time-zone-invalid", &[("value", name.to_string())])),
        },
    };
    db::update_preferences(&state.pool, user_id, locale.as_deref(), time_zone.as_deref()).await?;
    if let Some(url) = &meeting_url {
        db::update_meeting_url(&state.pool, user_id, url.as_deref()).await?;
    }
    // The link itself stays out of the log: it can carry a passcode.
    tracing::info!(target: "audit", log = "audit", event = "user.preferences_changed", user_id, locale = ?locale, time_zone = ?time_zone, meeting_url_set = ?meeting_url.as_ref().map(|u| u.is_some()));
    Ok((locale, time_zone))
}

/// Refuse changes that would leave the stack without an admin.
async fn guard_last_admin(state: &AppState, target: &tiny_auth_api::User) -> Result<(), AppError> {
    if target.is_admin() && db::count_admins(&state.pool).await? <= 1 {
        return Err(coded("last-admin", &[]));
    }
    Ok(())
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("user not found".to_string()),
        other => other.into(),
    }
}

/// Change a user's role. Demoting the last admin is refused.
pub async fn set_role(state: &AppState, user_id: i64, role: &str) -> Result<tiny_auth_api::User, AppError> {
    let target = db::get_user(&state.pool, user_id).await.map_err(not_found)?;
    if target.role != role {
        if role != ROLE_ADMIN {
            guard_last_admin(state, &target).await?;
        }
        db::set_user_role(&state.pool, user_id, role).await?;
        tracing::info!(target: "audit", log = "audit", event = "user.role_changed", user = %target.email, role);
    }
    Ok(db::get_user(&state.pool, user_id).await?)
}

/// Remove a user and end their sessions. Removing the last admin is
/// refused. Apps that cached the session may still accept it for up
/// to the client's positive cache TTL (60 s).
pub async fn remove_user(state: &AppState, user_id: i64) -> Result<(), AppError> {
    let target = db::get_user(&state.pool, user_id).await.map_err(not_found)?;
    guard_last_admin(state, &target).await?;
    db::delete_user(&state.pool, user_id).await?;
    tracing::info!(target: "audit", log = "audit", event = "user.removed", user = %target.email);
    Ok(())
}

/// End all of a user's sessions and remove their devices ("sign out
/// everywhere"): it is what an admin reaches for when a laptop is lost.
pub async fn revoke_sessions(state: &AppState, user_id: i64) -> Result<u64, AppError> {
    let target = db::get_user(&state.pool, user_id).await.map_err(not_found)?;
    let (n, devices) = db::delete_access_for_user(&state.pool, user_id).await?;
    tracing::info!(target: "audit", log = "audit", event = "user.sessions_revoked", user = %target.email, sessions = n, devices);
    Ok(n)
}

/// Create the initial admin from `TINY_ADMIN_EMAIL` when the user table is
/// empty, and send them a magic link. No-op once any user exists.
pub async fn bootstrap_admin(state: &AppState) -> Result<(), AppError> {
    if db::count_users(&state.pool).await? > 0 {
        return Ok(());
    }
    let Some(email) = state.config.admin_email.clone() else {
        tracing::warn!(
            "user table is empty and TINY_ADMIN_EMAIL is not set; \
             set it and restart to bootstrap the initial admin"
        );
        return Ok(());
    };
    db::create_user(&state.pool, &email, "Admin", ROLE_ADMIN).await?;
    let mail = request_link(state, &email, None, "login", "Admin", tiny_core::i18n::default_locale()).await?;
    match mail {
        Some(mail) if state.mailer.is_dev() => {
            // Dev mode only: the mail is the way to sign in locally.
            tracing::info!("bootstrapped admin {} — sign-in mail: {}", email, mail.body);
        }
        Some(_) => {
            // Real mail: never log the link or code — they are credentials.
            tracing::info!("bootstrapped admin {email} — sign-in link sent by mail");
        }
        None => {
            // The admin was just created, so None means delivery
            // failed (mail disabled) — say so loudly.
            tracing::error!(
                "bootstrapped admin {email} but could NOT deliver the sign-in link: \
                 mail delivery is not configured (set TINY_SMTP_HOST or TINY_DEV=1)"
            );
        }
    }
    Ok(())
}

/// Send a notice to every admin, each in their language. An error only
/// when it reached nobody, so the asking app tries again.
pub async fn notify_admins(state: &AppState, notice: &tiny_auth_api::AdminNotice) -> Result<usize, AppError> {
    let org_locale = crate::org::settings(&state.pool).await?.default_locale;
    let admins = db::list_users(&state.pool).await?.into_iter().filter(|u| u.is_admin());
    let (mut sent, mut failed) = (0, 0);
    for admin in admins {
        let Some(text) = notice.text_for(admin.locale.as_deref().unwrap_or(&org_locale)) else { continue };
        match state.mailer.send(&admin.email, &text.subject, &text.body).await {
            Ok(_) => sent += 1,
            Err(e) => {
                failed += 1;
                tracing::warn!(user_id = admin.id, "sending a notice to an admin failed: {e}");
            }
        }
    }
    tracing::info!(target: "audit", log = "audit", event = "admin.notice_sent", sent, failed);
    if sent == 0 {
        return Err(AppError::Unavailable("the notice reached no admin".to_string()));
    }
    Ok(sent)
}

/// A person with their groups and capabilities, as in a session.
pub async fn person(state: &AppState, id: i64) -> Result<User, AppError> {
    let mut user = db::get_user(&state.pool, id).await.map_err(|e| match e {
        sqlx::Error::RowNotFound => AppError::NotFound("user not found".to_string()),
        e => e.into(),
    })?;
    db::load_access(&state.pool, &mut user).await?;
    Ok(user)
}

/// Mail a notice to one person, in their language (ADR 82, 90). What it
/// says is not logged.
pub async fn notify_user(state: &AppState, input: &tiny_auth_api::UserNotice) -> Result<(), AppError> {
    let user = person(state, input.user_id).await?;
    if input.members_only && user.is_guest() {
        return Err(AppError::NotFound("no such member".to_string()));
    }
    let org_locale = crate::org::settings(&state.pool).await?.default_locale;
    let text = input.notice.text_for(user.locale.as_deref().unwrap_or(&org_locale)).ok_or_else(|| AppError::bad_request("no text"))?;
    if let Err(e) = state.mailer.send(&user.email, &text.subject, &text.body).await {
        tracing::warn!(user_id = user.id, "sending a notice failed: {e}");
        return Err(AppError::Unavailable("the notice wasn't sent".to_string()));
    }
    tracing::info!(target: "audit", log = "audit", event = "user.notice_sent", user_id = user.id);
    Ok(())
}

/// Test helper: build a state with a dev-mode (logging) mailer.
#[cfg(test)]
pub fn test_state(pool: sqlx::SqlitePool) -> AppState {
    AppState {
        pool,
        mailer: crate::mailer::Mailer::dev(),
        config: crate::AuthConfig {
            admin_email: Some("admin@example.com".to_string()),
            public_url: "http://127.0.0.1:3003".to_string(),
            cookie_secure: false,
            cookie_domain: None,
            session_ttl_days: 30,
            token_ttl_minutes: 15,
            invite_ttl_hours: 72,
            stack_secret: None,
            stack_secret_previous: None,
        },
        dev_toolbar: tiny_ui::DevToolbar::disabled(),
    }
}

// ---- Groups and capabilities (plan permissions.md) ----

fn group_not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("group not found".to_string()),
        other => other.into(),
    }
}

/// A 400 with a message code (the ftl key) and its variables; the
/// English text goes to API clients, web pages render the code.
pub(crate) fn coded(code: &'static str, args: &[(&str, String)]) -> AppError {
    let args: Vec<(String, String)> = args.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    let message = crate::i18n::tr_en().t_code(code, &args);
    AppError::bad_request_coded(code, args, message)
}

/// A 401 with a message code, like [`coded`].
fn unauthorized(code: &'static str) -> AppError {
    AppError::unauthorized_coded(code, Vec::new(), crate::i18n::tr_en().t(code))
}

async fn checked_group_name(state: &AppState, input: &GroupInput, except: Option<i64>) -> Result<String, AppError> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let name = input.name.trim().to_string();
    if db::group_name_taken(&state.pool, &name, except).await? {
        return Err(coded("group-name-taken", &[("name", name)]));
    }
    Ok(name)
}

pub async fn create_group(state: &AppState, input: &GroupInput, by: &str) -> Result<Group, AppError> {
    let name = checked_group_name(state, input, None).await?;
    let group = db::create_group(&state.pool, &name).await?;
    tracing::info!(target: "audit", log = "audit", event = "group.created", group_id = group.id, name = %group.name, by);
    Ok(group)
}

pub async fn rename_group(state: &AppState, id: i64, input: &GroupInput, by: &str) -> Result<Group, AppError> {
    db::get_group(&state.pool, id).await.map_err(group_not_found)?;
    let name = checked_group_name(state, input, Some(id)).await?;
    let group = db::rename_group(&state.pool, id, &name).await?;
    tracing::info!(target: "audit", log = "audit", event = "group.renamed", group_id = id, name = %group.name, by);
    Ok(group)
}

/// Delete a group. Records the apps restricted to it lose it from
/// their lists; one left with no group is visible to admins only.
pub async fn delete_group(state: &AppState, id: i64, by: &str) -> Result<(), AppError> {
    let group = db::get_group(&state.pool, id).await.map_err(group_not_found)?;
    db::delete_group(&state.pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "group.deleted", group_id = id, name = %group.name, by);
    Ok(())
}

pub async fn group_detail(state: &AppState, id: i64) -> Result<GroupDetail, AppError> {
    let group = db::get_group(&state.pool, id).await.map_err(group_not_found)?;
    let ids = db::group_member_ids(&state.pool, id).await?;
    let members = db::list_users(&state.pool)
        .await?
        .into_iter()
        .filter(|u| ids.contains(&u.id))
        .map(|u| UserSummary { guest: u.is_guest(), id: u.id, email: u.email, name: u.name })
        .collect();
    let capabilities = db::group_capabilities(&state.pool, id).await?;
    Ok(GroupDetail { group, members, capabilities })
}

/// Replace a group's members; audits who joined and who left.
pub async fn set_group_members(state: &AppState, id: i64, user_ids: &[i64], by: &str) -> Result<GroupDetail, AppError> {
    db::get_group(&state.pool, id).await.map_err(group_not_found)?;
    let users = db::list_users(&state.pool).await?;
    if let Some(unknown) = user_ids.iter().find(|uid| !users.iter().any(|u| u.id == **uid)) {
        return Err(coded("group-member-unknown", &[("id", unknown.to_string())]));
    }
    let before = db::group_member_ids(&state.pool, id).await?;
    db::set_group_members(&state.pool, id, user_ids).await?;
    let email = |uid: &i64| users.iter().find(|u| u.id == *uid).map(|u| u.email.clone()).unwrap_or_default();
    for uid in user_ids.iter().filter(|u| !before.contains(u)) {
        tracing::info!(target: "audit", log = "audit", event = "group.member_added", group_id = id, user = %email(uid), by);
    }
    for uid in before.iter().filter(|u| !user_ids.contains(u)) {
        tracing::info!(target: "audit", log = "audit", event = "group.member_removed", group_id = id, user = %email(uid), by);
    }
    group_detail(state, id).await
}

/// Replace a group's capabilities; only keys the suite declares.
pub async fn set_group_capabilities(state: &AppState, id: i64, caps: &[String], by: &str) -> Result<GroupDetail, AppError> {
    db::get_group(&state.pool, id).await.map_err(group_not_found)?;
    if let Some(unknown) = caps.iter().find(|c| !tiny_core::access::is_capability(c)) {
        return Err(coded("capability-unknown", &[("key", unknown.clone())]));
    }
    let before = db::group_capabilities(&state.pool, id).await?;
    db::set_group_capabilities(&state.pool, id, caps).await?;
    for cap in caps.iter().filter(|c| !before.contains(c)) {
        tracing::info!(target: "audit", log = "audit", event = "capability.granted", group_id = id, capability = %cap, by);
    }
    for cap in before.iter().filter(|c| !caps.contains(c)) {
        tracing::info!(target: "audit", log = "audit", event = "capability.revoked", group_id = id, capability = %cap, by);
    }
    group_detail(state, id).await
}
