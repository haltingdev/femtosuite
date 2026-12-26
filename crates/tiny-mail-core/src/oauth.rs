//! OAuth2 for Google Workspace and Microsoft 365 mailboxes: the
//! authorization-code flow with PKCE, token refresh, and the provider
//! presets (endpoints, scopes, IMAP/SMTP hosts).
//!
//! Each org registers its own OAuth app (plan decision 2026-12-19), so
//! client id and secret are inputs here, never constants.

use base64::Engine as _;
use rand::Rng;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::imap::ImapTls;
use crate::smtp::SmtpTls;
use crate::MailError;

/// An OAuth provider with its endpoints and mail server presets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// `oauth_google` / `oauth_microsoft` (the mailbox's `auth_kind`).
    pub kind: &'static str,
    pub authorize_url: String,
    pub token_url: String,
    pub scopes: &'static str,
    pub imap: (&'static str, u16, ImapTls),
    pub smtp: (&'static str, u16, SmtpTls),
}

impl Provider {
    /// Google Workspace / Gmail. `https://mail.google.com/` is the only
    /// scope that covers IMAP and SMTP; `openid email` names the account.
    pub fn google() -> Self {
        Self {
            kind: "oauth_google",
            authorize_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            scopes: "https://mail.google.com/ openid email",
            imap: ("imap.gmail.com", 993, ImapTls::Implicit),
            smtp: ("smtp.gmail.com", 587, SmtpTls::StartTls),
        }
    }

    /// Microsoft 365 (Exchange Online). `tenant` is the directory
    /// (tenant) id of the org's single-tenant app; `organizations` works
    /// for any work account.
    pub fn microsoft(tenant: &str) -> Self {
        let tenant = if tenant.trim().is_empty() { "organizations" } else { tenant.trim() };
        Self {
            kind: "oauth_microsoft",
            authorize_url: format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize"),
            token_url: format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
            scopes: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access openid email",
            imap: ("outlook.office365.com", 993, ImapTls::Implicit),
            smtp: ("smtp.office365.com", 587, SmtpTls::StartTls),
        }
    }

    /// The provider for an `auth_kind`, `None` for `password`.
    pub fn for_kind(kind: &str, tenant: &str) -> Option<Self> {
        match kind {
            "oauth_google" => Some(Self::google()),
            "oauth_microsoft" => Some(Self::microsoft(tenant)),
            _ => None,
        }
    }

    /// The URL the admin's browser is sent to for consent.
    pub fn authorize_url(&self, client_id: &str, redirect_uri: &str, state: &str, code_challenge: &str, login_hint: &str) -> String {
        let mut params = vec![
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("scope", self.scopes),
            ("state", state),
            ("code_challenge", code_challenge),
            ("code_challenge_method", "S256"),
        ];
        if self.kind == "oauth_google" {
            // Offline access + forced consent so Google returns a refresh token.
            params.push(("access_type", "offline"));
            params.push(("prompt", "consent"));
        } else {
            params.push(("prompt", "select_account"));
        }
        if !login_hint.trim().is_empty() {
            params.push(("login_hint", login_hint.trim()));
        }
        let sep = if self.authorize_url.contains('?') { '&' } else { '?' };
        format!("{}{sep}{}", self.authorize_url, form_encode(&params))
    }
}

/// A PKCE verifier and its S256 challenge.
pub fn pkce_pair() -> (String, String) {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut rng = rand::thread_rng();
    let verifier: String = (0..64).map(|_| CHARS[rng.gen_range(0..CHARS.len())] as char).collect();
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// A random `state` value for CSRF protection.
pub fn random_state() -> String {
    let bytes: [u8; 24] = rand::thread_rng().gen();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// The token endpoint's answer.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Tokens {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<i64>,
    #[serde(default)]
    pub id_token: Option<String>,
}

#[derive(Deserialize)]
struct TokenError {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// Exchange an authorization code for tokens.
pub async fn exchange_code(
    http: &reqwest::Client,
    provider: &Provider,
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<Tokens, MailError> {
    token_request(
        http,
        provider,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code_verifier", code_verifier),
        ],
    )
    .await
}

/// Get a fresh access token. Microsoft may rotate the refresh token:
/// store `refresh_token` when it is `Some`.
pub async fn refresh(
    http: &reqwest::Client,
    provider: &Provider,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<Tokens, MailError> {
    token_request(
        http,
        provider,
        &[("grant_type", "refresh_token"), ("refresh_token", refresh_token), ("client_id", client_id), ("client_secret", client_secret)],
    )
    .await
}

async fn token_request(http: &reqwest::Client, provider: &Provider, params: &[(&str, &str)]) -> Result<Tokens, MailError> {
    let resp = http
        .post(&provider.token_url)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(form_encode(params))
        .send()
        .await
        .map_err(|e| MailError::Connect(format!("oauth token endpoint: {e}")))?;
    let status = resp.status();
    let body = resp.text().await.map_err(|e| MailError::Connect(format!("oauth token endpoint: {e}")))?;
    if status.is_success() {
        return serde_json::from_str(&body).map_err(|e| MailError::Protocol(format!("oauth token response: {e}")));
    }
    match serde_json::from_str::<TokenError>(&body) {
        // invalid_grant: revoked consent, changed password, expired token.
        Ok(e) if matches!(e.error.as_str(), "invalid_grant" | "invalid_client" | "unauthorized_client") => {
            Err(MailError::Auth(format!("oauth: {}{}", e.error, e.error_description.map(|d| format!(" ({d})")).unwrap_or_default())))
        }
        Ok(e) => Err(MailError::Protocol(format!("oauth: {}", e.error))),
        Err(_) => Err(MailError::Protocol(format!("oauth token endpoint answered {status}"))),
    }
}

/// The account an ID token names (`email`, else `preferred_username`).
/// The token came straight from the provider over TLS, so its payload
/// is read without verifying the signature.
pub fn id_token_email(id_token: &str) -> Option<String> {
    let payload = id_token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    claims.get("email").or_else(|| claims.get("preferred_username")).and_then(|v| v.as_str()).map(|s| s.to_ascii_lowercase())
}

/// `application/x-www-form-urlencoded` encoding.
pub fn form_encode(params: &[(&str, &str)]) -> String {
    params.iter().map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v))).collect::<Vec<_>>().join("&")
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_of_the_verifier() {
        let (v, c) = pkce_pair();
        assert_eq!(v.len(), 64);
        let expect = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(v.as_bytes()));
        assert_eq!(c, expect);
        assert_ne!(pkce_pair().0, v);
    }

    #[test]
    fn authorize_urls() {
        let g = Provider::google().authorize_url(
            "cid",
            "https://crm.acme.tiny.example/mailboxes/oauth/callback",
            "st",
            "ch",
            "support@acme.com",
        );
        assert!(g.starts_with("https://accounts.google.com/o/oauth2/v2/auth?response_type=code&client_id=cid"));
        assert!(g.contains("redirect_uri=https%3A%2F%2Fcrm.acme.tiny.example%2Fmailboxes%2Foauth%2Fcallback"));
        assert!(g.contains("scope=https%3A%2F%2Fmail.google.com%2F%20openid%20email"));
        assert!(g.contains("code_challenge_method=S256") && g.contains("access_type=offline"));
        assert!(g.contains("login_hint=support%40acme.com"));
        let m = Provider::microsoft("1234-tenant").authorize_url("cid", "r", "st", "ch", "");
        assert!(m.starts_with("https://login.microsoftonline.com/1234-tenant/oauth2/v2.0/authorize?"));
        assert!(m.contains("offline_access") && !m.contains("login_hint"));
        assert_eq!(Provider::microsoft("").token_url, "https://login.microsoftonline.com/organizations/oauth2/v2.0/token");
        assert_eq!(Provider::for_kind("password", ""), None);
    }

    #[test]
    fn id_token_names_the_account() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"email":"Support@Acme.com"}"#);
        assert_eq!(id_token_email(&format!("h.{payload}.s")).as_deref(), Some("support@acme.com"));
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"preferred_username":"help@acme.onmicrosoft.com"}"#);
        assert_eq!(id_token_email(&format!("h.{payload}.s")).as_deref(), Some("help@acme.onmicrosoft.com"));
        assert_eq!(id_token_email("garbage"), None);
    }
}
