//! Turning a stored mailbox into IMAP and SMTP logins: open the sealed
//! secrets, and for OAuth mailboxes get (and cache) a fresh access
//! token from the refresh token.

use std::time::{Duration, Instant};

use sqlx::SqlitePool;
use tiny_crm_api::Mailbox;
use tiny_mail_core::{ImapAuth, ImapConfig, ImapTls, MailError, SmtpAuth, SmtpConfig, SmtpTls};

use super::secrets::{open_opt, SecretError};
use super::MailSettings;

/// IMAP and SMTP settings with credentials, ready to connect.
pub struct Login {
    pub imap: ImapConfig,
    pub smtp: SmtpConfig,
}

#[derive(Debug)]
pub enum LoginError {
    Secret(SecretError),
    /// An OAuth mailbox that was never connected (or was disconnected).
    NotConnected,
    Mail(MailError),
    Db(sqlx::Error),
}

impl LoginError {
    /// Whether an admin has to act (new password, reconnect).
    pub fn needs_admin(&self) -> bool {
        match self {
            LoginError::Mail(e) => e.is_auth(),
            LoginError::Secret(_) | LoginError::NotConnected => true,
            LoginError::Db(_) => false,
        }
    }
}

impl std::fmt::Display for LoginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoginError::Secret(e) => write!(f, "{e}"),
            LoginError::NotConnected => f.write_str("the OAuth account is not connected"),
            LoginError::Mail(e) => write!(f, "{e}"),
            LoginError::Db(e) => write!(f, "database: {e}"),
        }
    }
}

impl From<SecretError> for LoginError {
    fn from(e: SecretError) -> Self {
        LoginError::Secret(e)
    }
}

impl From<sqlx::Error> for LoginError {
    fn from(e: sqlx::Error) -> Self {
        LoginError::Db(e)
    }
}

#[derive(sqlx::FromRow)]
struct SealedSecrets {
    imap_password_enc: String,
    smtp_password_enc: String,
    oauth_client_secret_enc: String,
    oauth_refresh_token_enc: String,
}

/// The logins for `mailbox`.
pub async fn login_for(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox) -> Result<Login, LoginError> {
    let sealed: SealedSecrets = sqlx::query_as(
        "SELECT imap_password_enc, smtp_password_enc, oauth_client_secret_enc, oauth_refresh_token_enc
         FROM mailboxes WHERE id = ?",
    )
    .bind(mailbox.id)
    .fetch_one(pool)
    .await?;
    let key = settings.secret_key.as_ref();
    let id = mailbox.id;
    let imap_user = mailbox.imap_user.trim().to_string();
    let smtp_user = if mailbox.smtp_user.trim().is_empty() { imap_user.clone() } else { mailbox.smtp_user.trim().to_string() };

    let (imap_auth, smtp_auth) = if mailbox.auth_kind == "password" {
        let imap_password = open_opt(key, id, "imap_password", &sealed.imap_password_enc)?;
        let smtp_password = match open_opt(key, id, "smtp_password", &sealed.smtp_password_enc)? {
            p if p.is_empty() => imap_password.clone(),
            p => p,
        };
        let smtp_auth = if smtp_user.is_empty() && smtp_password.is_empty() {
            SmtpAuth::None
        } else {
            SmtpAuth::Password { user: smtp_user, password: smtp_password }
        };
        (ImapAuth::Password { user: imap_user, password: imap_password }, smtp_auth)
    } else {
        let token = access_token(pool, settings, mailbox, &sealed).await?;
        // The IMAP user defaults to the signed-in account; a shared
        // mailbox is reached by naming it as the IMAP user.
        let user = if imap_user.is_empty() { mailbox.oauth_account.clone() } else { imap_user };
        let smtp_user = if mailbox.smtp_user.trim().is_empty() { user.clone() } else { smtp_user };
        (ImapAuth::XOAuth2 { user, access_token: token.clone() }, SmtpAuth::XOAuth2 { user: smtp_user, access_token: token })
    };
    let imap_tls = ImapTls::parse(&mailbox.imap_tls).unwrap_or(ImapTls::Implicit);
    let smtp_tls = SmtpTls::parse(Some(&mailbox.smtp_tls), &mailbox.smtp_host).unwrap_or(SmtpTls::StartTls);
    Ok(Login {
        imap: ImapConfig { host: mailbox.imap_host.clone(), port: mailbox.imap_port as u16, tls: imap_tls, auth: imap_auth },
        smtp: SmtpConfig { host: mailbox.smtp_host.clone(), port: mailbox.smtp_port as u16, tls: smtp_tls, auth: smtp_auth },
    })
}

async fn access_token(pool: &SqlitePool, settings: &MailSettings, mailbox: &Mailbox, sealed: &SealedSecrets) -> Result<String, LoginError> {
    // A removed connection also ends the access token kept in memory.
    if sealed.oauth_refresh_token_enc.is_empty() {
        settings.access_tokens.lock().unwrap().remove(&mailbox.id);
        return Err(LoginError::NotConnected);
    }
    if let Some((token, expires)) = settings.access_tokens.lock().unwrap().get(&mailbox.id) {
        if *expires > Instant::now() + Duration::from_secs(60) {
            return Ok(token.clone());
        }
    }
    let key = settings.secret_key.as_ref();
    let refresh_token = open_opt(key, mailbox.id, "oauth_refresh_token", &sealed.oauth_refresh_token_enc)?;
    if refresh_token.is_empty() {
        return Err(LoginError::NotConnected);
    }
    let client_secret = open_opt(key, mailbox.id, "oauth_client_secret", &sealed.oauth_client_secret_enc)?;
    let provider = settings.provider(&mailbox.auth_kind, &mailbox.oauth_tenant).ok_or(LoginError::NotConnected)?;
    let tokens = tiny_mail_core::oauth::refresh(&settings.http, &provider, &mailbox.oauth_client_id, &client_secret, &refresh_token)
        .await
        .map_err(LoginError::Mail)?;
    if let Some(rotated) = tokens.refresh_token.as_deref().filter(|t| !t.is_empty() && *t != refresh_token) {
        let sealed = super::secrets::seal_opt(key, mailbox.id, "oauth_refresh_token", rotated)?;
        sqlx::query("UPDATE mailboxes SET oauth_refresh_token_enc = ? WHERE id = ?").bind(sealed).bind(mailbox.id).execute(pool).await?;
    }
    let lifetime = Duration::from_secs(tokens.expires_in.unwrap_or(3600).clamp(60, 24 * 3600) as u64);
    settings.access_tokens.lock().unwrap().insert(mailbox.id, (tokens.access_token.clone(), Instant::now() + lifetime));
    Ok(tokens.access_token)
}

/// Record that a login was refused: polling and sending pause.
pub async fn mark_needs_reconnect(pool: &SqlitePool, settings: &MailSettings, mailbox_id: i64, error: &str) {
    settings.access_tokens.lock().unwrap().remove(&mailbox_id);
    let _ = sqlx::query("UPDATE mailboxes SET needs_reconnect = 1, last_error = ? WHERE id = ?")
        .bind(error)
        .bind(mailbox_id)
        .execute(pool)
        .await;
    tracing::warn!(target: "audit", log = "audit", event = "mailbox.login_failed", mailbox_id, error);
}
