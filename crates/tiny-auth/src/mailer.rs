//! Email delivery for magic links, codes and invites.
//!
//! Three explicit modes (ADR 21) — dev behavior is NEVER inferred
//! from missing configuration:
//!
//! - **SMTP** — `TINY_SMTP_HOST` set: real mail via SMTP.
//!   `TINY_SMTP_TLS` picks the transport security (ADR 27):
//!   `starttls` (port 587), `tls` (implicit TLS, port 465) or `none`
//!   (plaintext, port 1025 — only for a relay on the same host or
//!   compose network). Without it, a stack-local host (`localhost`,
//!   an IP loopback, or a dotless compose service name like `mailpit`)
//!   gets `none` and every other host gets `starttls`, so credentials
//!   never cross the internet in the clear by default.
//! - **Dev** — no SMTP *and* `TINY_DEV=1`: mails are logged and
//!   returned to the caller so the web UI / dev toolbar can show
//!   them. Local development needs no mail server, but only when
//!   dev mode was explicitly enabled.
//! - **Disabled** — neither: `send()` fails with a clear error and
//!   callers respond as if no mail was sent (anti-enumeration,
//!   ADR 17) while logging the failure loudly. Startup warns.

pub use tiny_mail_core::SmtpTls;
use tiny_mail_core::{OutgoingMail, SmtpAuth, SmtpConfig};

/// A sent mail, returned so dev-mode UIs can display it.
#[derive(Debug, Clone)]
pub struct SentMail {
    pub to: String,
    pub subject: String,
    pub body: String,
}

#[derive(Clone)]
enum Transport {
    Smtp(SmtpConfig),
    /// Explicit dev mode (TINY_DEV=1, no SMTP): log + return.
    Dev,
    /// No SMTP and no TINY_DEV: sending fails loudly.
    Disabled,
}

#[derive(Clone)]
pub struct Mailer {
    transport: Transport,
    from: String,
}

impl Mailer {
    /// Build a mailer from the environment:
    /// - `TINY_SMTP_HOST` set → real SMTP delivery.
    /// - else `TINY_DEV=1` → dev mode (log + return mails).
    /// - else → disabled (send fails; startup warns).
    pub fn from_env() -> Result<Self, String> {
        let host = tiny_core::config::get("TINY_SMTP_HOST");
        let from = tiny_core::config::env_or("TINY_SMTP_FROM", "tiny-auth@localhost");
        let dev = tiny_core::config::dev_mode();
        let transport = match host {
            Some(host) => {
                let tls = SmtpTls::parse(tiny_core::config::get("TINY_SMTP_TLS").as_deref(), &host)?;
                let port: u16 = match tiny_core::config::get("TINY_SMTP_PORT") {
                    Some(p) => p.parse().map_err(|_| format!("TINY_SMTP_PORT={p} is not a port"))?,
                    None => tls.default_port(),
                };
                // Both, or no login: an empty one counts as unset (ADR 73).
                let creds = match (tiny_core::config::get("TINY_SMTP_USER"), tiny_core::config::get("TINY_SMTP_PASS")) {
                    (Some(user), Some(pass)) => Some((user, pass)),
                    _ => None,
                };
                return Self::smtp(&host, port, tls, creds, &from);
            }
            None if dev => Transport::Dev,
            None => Transport::Disabled,
        };
        Ok(Self { transport, from })
    }

    /// A real SMTP mailer with the given transport security.
    pub fn smtp(host: &str, port: u16, tls: SmtpTls, credentials: Option<(String, String)>, from: &str) -> Result<Self, String> {
        let config = SmtpConfig {
            host: host.to_string(),
            port,
            tls,
            auth: match credentials {
                Some((user, password)) => SmtpAuth::Password { user, password },
                None => SmtpAuth::None,
            },
        };
        // Build once up front so a bad host fails at startup, not on
        // the first sign-in mail.
        tiny_mail_core::smtp::transport(&config).map_err(|e| e.to_string())?;
        Ok(Self { transport: Transport::Smtp(config), from: from.to_string() })
    }

    /// A disabled mailer (tests, custom wiring): send() fails with
    /// the "not configured" error.
    pub fn disabled() -> Self {
        Self { transport: Transport::Disabled, from: "tiny-auth@localhost".to_string() }
    }

    /// An explicit dev-mode mailer (tests, custom wiring): logs and
    /// returns mails without sending.
    pub fn dev() -> Self {
        Self { transport: Transport::Dev, from: "tiny-auth@localhost".to_string() }
    }

    /// Whether real SMTP delivery is configured.
    pub fn is_configured(&self) -> bool {
        matches!(self.transport, Transport::Smtp(_))
    }

    /// Whether the mailer is in explicit dev mode (TINY_DEV=1, no
    /// SMTP) — the only condition under which mails are shown in
    /// the UI / dev toolbar instead of being sent (ADR 21).
    pub fn is_dev(&self) -> bool {
        matches!(self.transport, Transport::Dev)
    }

    /// Send a mail. Dev mode logs and returns it; disabled mode
    /// returns an error describing how to enable delivery.
    pub async fn send(&self, to: &str, subject: &str, body: &str) -> Result<SentMail, String> {
        let mail = SentMail { to: to.to_string(), subject: subject.to_string(), body: body.to_string() };
        match &self.transport {
            Transport::Smtp(config) => {
                let out = OutgoingMail {
                    from: self.from.clone(),
                    to: vec![to.to_string()],
                    subject: subject.to_string(),
                    body: body.to_string(),
                    ..Default::default()
                };
                tiny_mail_core::smtp::send(config, &out).await.map_err(|e| format!("smtp send: {e}"))?;
                tracing::info!("sent mail to {to}: {subject}");
            }
            Transport::Dev => {
                tracing::info!("DEV MAIL to {to} — {subject}\n{body}");
            }
            Transport::Disabled => {
                return Err("mail delivery is not configured: set TINY_SMTP_HOST (real mail) \
                     or TINY_DEV=1 (local dev mode)"
                    .to_string());
            }
        }
        Ok(mail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_mailer_fails_with_a_clear_error() {
        let mailer = Mailer::disabled();
        assert!(!mailer.is_configured());
        assert!(!mailer.is_dev());
        let err = mailer.send("a@b.c", "s", "b").await.expect_err("disabled send fails");
        assert!(err.contains("TINY_SMTP_HOST"));
        assert!(err.contains("TINY_DEV=1"));
    }

    #[tokio::test]
    async fn dev_mailer_logs_and_returns_without_sending() {
        let mailer = Mailer::dev();
        assert!(mailer.is_dev());
        assert!(!mailer.is_configured());
        let mail = mailer.send("a@b.c", "s", "body").await.expect("dev send ok");
        assert_eq!(mail.to, "a@b.c");
        assert_eq!(mail.body, "body");
    }

    #[test]
    fn tls_transports_build() {
        for tls in [SmtpTls::StartTls, SmtpTls::Implicit] {
            let mailer = Mailer::smtp("smtp.example.com", tls.default_port(), tls, None, "a@b.de").expect("tls transport builds");
            assert!(mailer.is_configured());
        }
    }
}
