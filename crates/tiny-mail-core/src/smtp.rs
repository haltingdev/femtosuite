//! SMTP sending, shared by tiny-auth (sign-in mails) and tiny-crm
//! (ticket replies). Moved here from tiny-auth's mailer (ADR 27 keeps
//! its TLS rules): `starttls` (587), `tls` (implicit, 465) or `none`
//! (plaintext, only sensible for a relay on the same host or compose
//! network).

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::MailError;

/// SMTP transport security.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    /// Plaintext — stack-local relays only.
    None,
    /// Upgrade with STARTTLS (required, not opportunistic).
    StartTls,
    /// TLS from the first byte (SMTPS).
    Implicit,
}

impl SmtpTls {
    /// Parse a TLS setting (`TINY_SMTP_TLS`, a mailbox's `smtp_tls`);
    /// `None` (unset/empty) means "pick by host": `none` for a
    /// stack-local host, else `starttls`.
    pub fn parse(value: Option<&str>, host: &str) -> Result<Self, String> {
        match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            None | Some("") => Ok(if is_stack_local(host) { Self::None } else { Self::StartTls }),
            Some("none") => Ok(Self::None),
            Some("starttls") => Ok(Self::StartTls),
            Some("tls") => Ok(Self::Implicit),
            Some(other) => Err(format!("TINY_SMTP_TLS={other}: use starttls, tls or none")),
        }
    }

    /// The stored/enum value (`none`, `starttls`, `tls`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::StartTls => "starttls",
            Self::Implicit => "tls",
        }
    }

    /// The usual port for this mode.
    pub fn default_port(self) -> u16 {
        match self {
            Self::None => 1025,
            Self::StartTls => 587,
            Self::Implicit => 465,
        }
    }
}

/// A host on this machine or the compose network: `localhost`, a
/// loopback IP, or a dotless service name (`greenmail`, `mailpit`).
/// Plaintext mail connections are only ever allowed to such hosts.
pub fn is_stack_local(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return false;
    }
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
        || (!host.contains('.') && !host.contains(':'))
}

/// How to log in to an SMTP server.
#[derive(Clone, PartialEq, Eq)]
pub enum SmtpAuth {
    None,
    Password {
        user: String,
        password: String,
    },
    /// SASL XOAUTH2 with a short-lived access token (Google, Microsoft).
    XOAuth2 {
        user: String,
        access_token: String,
    },
}

impl std::fmt::Debug for SmtpAuth {
    // Never print secrets, not even in debug logs.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::Password { user, .. } => write!(f, "Password({user}, ***)"),
            Self::XOAuth2 { user, .. } => write!(f, "XOAuth2({user}, ***)"),
        }
    }
}

/// Where and how to send.
#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub tls: SmtpTls,
    pub auth: SmtpAuth,
}

/// Build a lettre transport for `config`.
pub fn transport(config: &SmtpConfig) -> Result<AsyncSmtpTransport<Tokio1Executor>, MailError> {
    transport_to(config, None)
}

/// [`transport`] that connects to the first of `addrs` instead of
/// resolving `config.host`: the caller resolved and checked them, and
/// resolving again could give others. The certificate is still checked
/// against the host name. (lettre takes one server, so the other
/// addresses of a name are not tried.)
pub fn transport_to(config: &SmtpConfig, addrs: Option<&[std::net::SocketAddr]>) -> Result<AsyncSmtpTransport<Tokio1Executor>, MailError> {
    let host = config.host.as_str();
    let server = match addrs {
        Some([first, ..]) => first.ip().to_string(),
        Some([]) => return Err(MailError::Connect(format!("smtp: no address for {host}"))),
        None => host.to_string(),
    };
    let tls_for_host = || TlsParameters::new(host.to_string()).map_err(|e| MailError::Connect(format!("smtp tls setup for {host}: {e}")));
    let builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(server);
    let builder = match config.tls {
        SmtpTls::None => builder,
        SmtpTls::StartTls => builder.tls(Tls::Required(tls_for_host()?)),
        SmtpTls::Implicit => builder.tls(Tls::Wrapper(tls_for_host()?)),
    };
    let mut builder = builder.port(config.port).timeout(Some(std::time::Duration::from_secs(30)));
    match &config.auth {
        SmtpAuth::None => {}
        SmtpAuth::Password { user, password } => {
            builder = builder.credentials(Credentials::new(user.clone(), password.clone()));
        }
        SmtpAuth::XOAuth2 { user, access_token } => {
            builder = builder.credentials(Credentials::new(user.clone(), access_token.clone())).authentication(vec![Mechanism::Xoauth2]);
        }
    }
    Ok(builder.build())
}

/// A file sent along with a mail (an invoice PDF, ADR 43).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MailAttachment {
    pub filename: String,
    /// A MIME type such as `application/pdf`.
    pub content_type: String,
    pub data: Vec<u8>,
}

/// A plain-text mail to send, with the threading headers a ticket
/// reply needs, and optional attachments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutgoingMail {
    /// `Name <addr>` or a bare address.
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub body: String,
    /// Without angle brackets; `None` lets lettre generate one.
    pub message_id: Option<String>,
    /// Without angle brackets.
    pub in_reply_to: Option<String>,
    /// Without angle brackets, oldest first.
    pub references: Vec<String>,
    /// With any, the mail is `multipart/mixed`: the text, then the files.
    /// A `text/calendar` file with a `method` is an invitation (RFC 6047),
    /// so it is also there as another form of the text, which is where
    /// mail programs look for the event to show its buttons.
    pub attachments: Vec<MailAttachment>,
}

impl OutgoingMail {
    /// The lettre message for this mail.
    pub fn to_message(&self) -> Result<Message, MailError> {
        let parse =
            |a: &str| -> Result<Mailbox, MailError> { a.parse().map_err(|e| MailError::Invalid(format!("bad address {a:?}: {e}"))) };
        let mut b = Message::builder().from(parse(&self.from)?).subject(self.subject.clone()).header(ContentType::TEXT_PLAIN);
        for to in &self.to {
            b = b.to(parse(to)?);
        }
        for cc in &self.cc {
            b = b.cc(parse(cc)?);
        }
        if self.to.is_empty() {
            return Err(MailError::Invalid("mail has no recipient".to_string()));
        }
        b = b.message_id(self.message_id.as_ref().map(|id| format!("<{id}>")));
        if let Some(irt) = &self.in_reply_to {
            b = b.in_reply_to(format!("<{irt}>"));
        }
        if !self.references.is_empty() {
            let refs: Vec<String> = self.references.iter().map(|r| format!("<{r}>")).collect();
            b = b.references(refs.join(" "));
        }
        if self.attachments.is_empty() {
            return b.body(self.body.clone()).map_err(|e| MailError::Invalid(format!("build mail: {e}")));
        }
        let content_type = |a: &MailAttachment| {
            ContentType::parse(&a.content_type)
                .map_err(|e| MailError::Invalid(format!("attachment {:?}: content type {:?}: {e}", a.filename, a.content_type)))
        };
        let text = SinglePart::plain(self.body.clone());
        let mut parts = match self.attachments.iter().find(|a| is_invitation(&a.content_type)) {
            Some(a) => {
                let event = SinglePart::builder().header(content_type(a)?).body(a.data.clone());
                MultiPart::mixed().multipart(MultiPart::alternative().singlepart(text).singlepart(event))
            }
            None => MultiPart::mixed().singlepart(text),
        };
        for a in &self.attachments {
            parts = parts.singlepart(Attachment::new(a.filename.clone()).body(a.data.clone(), content_type(a)?));
        }
        b.multipart(parts).map_err(|e| MailError::Invalid(format!("build mail: {e}")))
    }

    /// The RFC 5322 bytes (for appending to a Sent folder).
    pub fn to_bytes(&self) -> Result<Vec<u8>, MailError> {
        Ok(self.to_message()?.formatted())
    }
}

fn is_invitation(content_type: &str) -> bool {
    let lower = content_type.to_ascii_lowercase();
    lower.split(';').next().is_some_and(|t| t.trim() == "text/calendar") && lower.contains("method=")
}

/// Send one mail over SMTP.
pub async fn send(config: &SmtpConfig, mail: &OutgoingMail) -> Result<(), MailError> {
    send_to(config, None, mail).await
}

/// [`send`] over a connection to `addrs` (see [`transport_to`]).
pub async fn send_to(config: &SmtpConfig, addrs: Option<&[std::net::SocketAddr]>, mail: &OutgoingMail) -> Result<(), MailError> {
    let msg = mail.to_message()?;
    transport_to(config, addrs)?.send(msg).await.map(|_| ()).map_err(smtp_error)
}

/// Connect, EHLO and authenticate without sending anything.
pub async fn check(config: &SmtpConfig) -> Result<(), MailError> {
    check_to(config, None).await
}

/// [`check`] over a connection to `addrs` (see [`transport_to`]).
pub async fn check_to(config: &SmtpConfig, addrs: Option<&[std::net::SocketAddr]>) -> Result<(), MailError> {
    match transport_to(config, addrs)?.test_connection().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(MailError::Connect("smtp server did not accept the connection".into())),
        Err(e) => Err(smtp_error(e)),
    }
}

fn smtp_error(e: lettre::transport::smtp::Error) -> MailError {
    let text = e.to_string();
    // 535 = authentication failed; lettre reports it as a permanent error.
    if text.contains("535") || text.to_ascii_lowercase().contains("authentication") {
        MailError::Auth(format!("smtp: {text}"))
    } else if e.is_permanent() {
        MailError::Rejected(format!("smtp: {text}"))
    } else {
        MailError::Connect(format!("smtp: {text}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smtp_tls_defaults_by_host() {
        for local in ["localhost", "127.0.0.1", "::1", "mailpit", "greenmail"] {
            assert_eq!(SmtpTls::parse(None, local), Ok(SmtpTls::None), "{local}");
        }
        assert_eq!(SmtpTls::parse(None, "smtp.example.com"), Ok(SmtpTls::StartTls));
        assert_eq!(SmtpTls::parse(Some("tls"), "mailpit"), Ok(SmtpTls::Implicit));
        assert_eq!(SmtpTls::parse(Some("NONE"), "smtp.example.com"), Ok(SmtpTls::None));
        assert!(SmtpTls::parse(Some("ssl"), "x").is_err());
        assert_eq!(SmtpTls::StartTls.default_port(), 587);
        assert_eq!(SmtpTls::Implicit.default_port(), 465);
        assert!(!is_stack_local(""));
        assert!(!is_stack_local("imap.example.com"));
    }

    #[test]
    fn tls_transports_build() {
        for tls in [SmtpTls::StartTls, SmtpTls::Implicit] {
            let cfg = SmtpConfig {
                host: "smtp.example.com".into(),
                port: tls.default_port(),
                tls,
                auth: SmtpAuth::XOAuth2 { user: "a@b.de".into(), access_token: "t".into() },
            };
            transport(&cfg).expect("tls transport builds");
        }
    }

    #[test]
    fn debug_never_prints_secrets() {
        let auth = SmtpAuth::Password { user: "u".into(), password: "hunter2".into() };
        assert!(!format!("{auth:?}").contains("hunter2"));
        let auth = SmtpAuth::XOAuth2 { user: "u".into(), access_token: "ya29.secret".into() };
        assert!(!format!("{auth:?}").contains("ya29"));
    }

    #[test]
    fn attachments_make_a_mixed_mail() {
        let mail = OutgoingMail {
            from: "Billing <billing@example.com>".into(),
            to: vec!["ann@example.org".into()],
            subject: "Invoice RE-2026-0001".into(),
            body: "Please find the invoice attached.".into(),
            attachments: vec![MailAttachment {
                filename: "RE-2026-0001.pdf".into(),
                content_type: "application/pdf".into(),
                data: b"%PDF-1.7 test".to_vec(),
            }],
            ..Default::default()
        };
        let raw = String::from_utf8(mail.to_bytes().unwrap()).unwrap();
        assert!(raw.contains("multipart/mixed"), "{raw}");
        assert!(raw.contains("filename=\"RE-2026-0001.pdf\"") && raw.contains("Content-Type: application/pdf"), "{raw}");
        assert!(raw.contains("Please find the invoice attached."), "{raw}");
        let bad = OutgoingMail { attachments: vec![MailAttachment { content_type: "not a type".into(), ..Default::default() }], ..mail };
        assert!(matches!(bad.to_message(), Err(MailError::Invalid(_))));
    }

    #[test]
    fn an_invitation_is_another_form_of_the_text_and_a_file() {
        let mail = OutgoingMail {
            from: "office@example.com".into(),
            to: vec!["ann@example.org".into()],
            subject: "Invitation".into(),
            body: "Monday at nine".into(),
            attachments: vec![MailAttachment {
                filename: "invite.ics".into(),
                content_type: "text/calendar; method=REQUEST; charset=utf-8".into(),
                data: b"BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nEND:VCALENDAR\r\n".to_vec(),
            }],
            ..Default::default()
        };
        let raw = mail.to_bytes().unwrap();
        let text = String::from_utf8(raw.clone()).unwrap();
        assert!(text.contains("multipart/mixed") && text.contains("multipart/alternative"), "{text}");
        assert_eq!(text.matches("method=REQUEST").count(), 2, "{text}");
        assert_eq!(text.matches("invite.ics").count(), 1, "{text}");
        let read = crate::parse(&raw).unwrap();
        assert_eq!(read.text, "Monday at nine");
        assert!(read.calendar.unwrap().contains("METHOD:REQUEST"));
    }

    #[test]
    fn reply_carries_threading_headers() {
        let mail = OutgoingMail {
            from: "Support <support@example.com>".into(),
            to: vec!["ann@example.org".into()],
            subject: "Re: Broken [#7]".into(),
            body: "Hello".into(),
            message_id: Some("tiny.7.1@example.com".into()),
            in_reply_to: Some("abc@mail.example.org".into()),
            references: vec!["first@x".into(), "abc@mail.example.org".into()],
            ..Default::default()
        };
        let raw = String::from_utf8(mail.to_bytes().unwrap()).unwrap();
        assert!(raw.contains("Message-ID: <tiny.7.1@example.com>"), "{raw}");
        assert!(raw.contains("In-Reply-To: <abc@mail.example.org>"), "{raw}");
        assert!(raw.contains("References: <first@x> <abc@mail.example.org>"), "{raw}");
        assert!(raw.contains("Subject: Re: Broken [#7]"), "{raw}");
    }
}
