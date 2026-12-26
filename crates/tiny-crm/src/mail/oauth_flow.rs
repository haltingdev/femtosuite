//! "Connect with Google/Microsoft" on a mailbox: the authorization-code
//! flow with PKCE. The `state` is random, single-use, expires after 10
//! minutes and is bound to the admin who started it (CSRF): a callback
//! carried out by anyone else is refused.

use std::time::{Duration, Instant};

use sqlx::SqlitePool;
use tiny_crm_api::Mailbox;

use super::secrets::{open_opt, seal_opt};
use super::MailSettings;

const STATE_TTL: Duration = Duration::from_secs(600);

/// A flow waiting for its callback.
#[derive(Debug, Clone)]
pub struct Pending {
    pub mailbox_id: i64,
    verifier: String,
    /// `Caller::label()` of the admin who started it.
    caller: String,
    created: Instant,
}

#[derive(Debug, PartialEq, Eq)]
pub enum OAuthError {
    NotOAuth,
    NoClient,
    /// Unknown, expired, reused or someone else's state.
    BadState,
    /// The provider refused or returned no refresh token.
    Provider(String),
    Secret(String),
}

impl OAuthError {
    pub fn code(&self) -> &'static str {
        match self {
            OAuthError::NotOAuth => "mailbox-not-oauth",
            OAuthError::NoClient => "mailbox-oauth-client-required",
            OAuthError::BadState => "mailbox-oauth-state-invalid",
            OAuthError::Provider(_) => "mailbox-oauth-failed",
            OAuthError::Secret(_) => "mailbox-secret-key-missing",
        }
    }
}

/// Begin a flow: returns the provider URL to redirect the browser to.
pub fn start(settings: &MailSettings, mailbox: &Mailbox, caller: &str) -> Result<String, OAuthError> {
    let provider = settings.provider(&mailbox.auth_kind, &mailbox.oauth_tenant).ok_or(OAuthError::NotOAuth)?;
    if mailbox.oauth_client_id.trim().is_empty() || !mailbox.has_oauth_client_secret {
        return Err(OAuthError::NoClient);
    }
    let (verifier, challenge) = tiny_mail_core::oauth::pkce_pair();
    let state = tiny_mail_core::oauth::random_state();
    {
        let mut pending = settings.oauth_pending.lock().unwrap();
        pending.retain(|_, p| p.created.elapsed() < STATE_TTL);
        pending.insert(state.clone(), Pending { mailbox_id: mailbox.id, verifier, caller: caller.to_string(), created: Instant::now() });
    }
    let hint = if mailbox.imap_user.trim().is_empty() { &mailbox.address } else { &mailbox.imap_user };
    Ok(provider.authorize_url(&mailbox.oauth_client_id, &settings.oauth_redirect_uri(), &state, &challenge, hint))
}

/// Finish a flow: exchange the code, store the refresh token (sealed)
/// and the signed-in account. Returns the mailbox id.
pub async fn finish(pool: &SqlitePool, settings: &MailSettings, state: &str, code: &str, caller: &str) -> Result<i64, OAuthError> {
    let pending = settings.oauth_pending.lock().unwrap().remove(state).ok_or(OAuthError::BadState)?;
    if pending.created.elapsed() >= STATE_TTL || pending.caller != caller {
        return Err(OAuthError::BadState);
    }
    let mailbox = crate::db::get_mailbox(pool, pending.mailbox_id).await.map_err(|_| OAuthError::BadState)?;
    let provider = settings.provider(&mailbox.auth_kind, &mailbox.oauth_tenant).ok_or(OAuthError::NotOAuth)?;
    let key = settings.secret_key.as_ref();
    let sealed_secret: String = sqlx::query_scalar("SELECT oauth_client_secret_enc FROM mailboxes WHERE id = ?")
        .bind(mailbox.id)
        .fetch_one(pool)
        .await
        .map_err(|e| OAuthError::Provider(e.to_string()))?;
    let client_secret = open_opt(key, mailbox.id, "oauth_client_secret", &sealed_secret).map_err(|e| OAuthError::Secret(e.to_string()))?;
    let tokens = tiny_mail_core::oauth::exchange_code(
        &settings.http,
        &provider,
        &mailbox.oauth_client_id,
        &client_secret,
        code,
        &settings.oauth_redirect_uri(),
        &pending.verifier,
    )
    .await
    .map_err(|e| OAuthError::Provider(e.to_string()))?;
    let refresh = tokens
        .refresh_token
        .clone()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| OAuthError::Provider("no refresh token returned (offline access not granted)".into()))?;
    let account = tokens.id_token.as_deref().and_then(tiny_mail_core::oauth::id_token_email).unwrap_or_default();
    let sealed = seal_opt(key, mailbox.id, "oauth_refresh_token", &refresh).map_err(|e| OAuthError::Secret(e.to_string()))?;
    sqlx::query(
        "UPDATE mailboxes SET oauth_refresh_token_enc = ?, oauth_account = ?, needs_reconnect = 0, last_error = ''
         WHERE id = ?",
    )
    .bind(sealed)
    .bind(&account)
    .bind(mailbox.id)
    .execute(pool)
    .await
    .map_err(|e| OAuthError::Provider(e.to_string()))?;
    let lifetime = Duration::from_secs(tokens.expires_in.unwrap_or(3600).clamp(60, 24 * 3600) as u64);
    settings.access_tokens.lock().unwrap().insert(mailbox.id, (tokens.access_token, Instant::now() + lifetime));
    tracing::info!(target: "audit", log = "audit", event = "mailbox.oauth_connected", mailbox_id = mailbox.id, account = %account, caller);
    Ok(mailbox.id)
}
