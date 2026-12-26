//! IMAP fetching with `async-imap` on tokio + rustls.
//!
//! TLS is `tls` (implicit, 993) or `starttls` (143, upgrade required);
//! plaintext (`none`) is refused unless the host is stack-local
//! (localhost, loopback, a dotless compose service name) — the same
//! rule as SMTP (ADR 27), so a local test server works and nothing
//! crosses the internet in the clear.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_imap::{Client, Session};
use futures_util::TryStreamExt;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use crate::backend::{FolderState, ImapSession, RemoteMessage};
use crate::{smtp::is_stack_local, BoxFut, MailError};

/// IMAP transport security.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImapTls {
    Implicit,
    StartTls,
    /// Plaintext: stack-local hosts only.
    None,
}

impl ImapTls {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "tls" => Some(Self::Implicit),
            "starttls" => Some(Self::StartTls),
            "none" => Some(Self::None),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implicit => "tls",
            Self::StartTls => "starttls",
            Self::None => "none",
        }
    }

    pub fn default_port(self) -> u16 {
        match self {
            Self::Implicit => 993,
            Self::StartTls | Self::None => 143,
        }
    }
}

/// How to log in to IMAP.
#[derive(Clone, PartialEq, Eq)]
pub enum ImapAuth {
    Password {
        user: String,
        password: String,
    },
    /// SASL XOAUTH2 (Google, Microsoft).
    XOAuth2 {
        user: String,
        access_token: String,
    },
}

impl std::fmt::Debug for ImapAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Password { user, .. } => write!(f, "Password({user}, ***)"),
            Self::XOAuth2 { user, .. } => write!(f, "XOAuth2({user}, ***)"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ImapConfig {
    pub host: String,
    pub port: u16,
    pub tls: ImapTls,
    pub auth: ImapAuth,
}

/// Whether `tls` is allowed for `host` (plaintext only stack-locally).
pub fn tls_allowed(tls: ImapTls, host: &str) -> bool {
    tls != ImapTls::None || is_stack_local(host)
}

/// Connecting, the TLS handshake, the greeting and the login, each.
const TIMEOUT: Duration = Duration::from_secs(30);
/// A command that carries no mail (SELECT, listing UIDs, STORE, MOVE).
/// A server that is alive answers within seconds; one that stopped
/// answering must not hold a mailbox's poll (and its lease) for good.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(60);
/// Fetching or appending one message: up to 25 MB, also on a slow line.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(300);

/// `op`, or a connection error once `limit` has passed: a timeout ends
/// a poll like a lost connection does, and the next poll tries again.
async fn timed<T>(limit: Duration, what: &str, op: impl std::future::Future<Output = Result<T, MailError>>) -> Result<T, MailError> {
    match tokio::time::timeout(limit, op).await {
        Ok(result) => result,
        Err(_) => Err(MailError::Connect(format!("imap: {what} timed out after {} s", limit.as_secs()))),
    }
}

/// One stream type for plain and TLS connections.
#[derive(Debug)]
pub enum Conn {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Conn {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Conn {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_flush(cx),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Conn::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

fn tls_connector() -> Result<tokio_rustls::TlsConnector, MailError> {
    use rustls_platform_verifier::ConfigVerifierExt;
    let config = tokio_rustls::rustls::ClientConfig::with_platform_verifier().map_err(|e| MailError::Connect(format!("tls setup: {e}")))?;
    Ok(tokio_rustls::TlsConnector::from(Arc::new(config)))
}

async fn tls_wrap(tcp: TcpStream, host: &str) -> Result<Conn, MailError> {
    let name = tokio_rustls::rustls::pki_types::ServerName::try_from(host.to_string())
        .map_err(|e| MailError::Connect(format!("bad host name {host}: {e}")))?;
    let tls = tokio::time::timeout(TIMEOUT, tls_connector()?.connect(name, tcp))
        .await
        .map_err(|_| MailError::Connect(format!("imap tls handshake with {host} timed out")))?
        .map_err(|e| MailError::Connect(format!("imap tls with {host}: {e}")))?;
    Ok(Conn::Tls(Box::new(tls)))
}

fn io_err(e: impl std::fmt::Display) -> MailError {
    MailError::Connect(format!("imap: {e}"))
}

fn proto_err(e: async_imap::error::Error) -> MailError {
    match e {
        async_imap::error::Error::Io(e) => MailError::Connect(format!("imap: {e}")),
        async_imap::error::Error::ConnectionLost => MailError::Connect("imap: connection lost".into()),
        other => MailError::Protocol(format!("imap: {other}")),
    }
}

/// Connect and log in.
pub async fn connect(config: &ImapConfig) -> Result<RealSession, MailError> {
    connect_to(config, None).await
}

/// [`connect`] to the given addresses (tried in order) instead of
/// resolving `config.host`, which stays the name for TLS: the caller
/// resolved and checked them, and resolving again could give others.
pub async fn connect_to(config: &ImapConfig, addrs: Option<&[std::net::SocketAddr]>) -> Result<RealSession, MailError> {
    if !tls_allowed(config.tls, &config.host) {
        return Err(MailError::Invalid(format!("plaintext IMAP is only allowed to a local host, not {}", config.host)));
    }
    let tcp = tokio::time::timeout(TIMEOUT, async {
        match addrs {
            Some(addrs) => TcpStream::connect(addrs).await,
            None => TcpStream::connect((config.host.as_str(), config.port)).await,
        }
    })
    .await
    .map_err(|_| MailError::Connect(format!("imap connect to {}:{} timed out", config.host, config.port)))?
    .map_err(|e| MailError::Connect(format!("imap connect to {}:{}: {e}", config.host, config.port)))?;

    let conn = match config.tls {
        ImapTls::Implicit => tls_wrap(tcp, &config.host).await?,
        ImapTls::None => Conn::Plain(tcp),
        ImapTls::StartTls => {
            let mut client = Client::new(Conn::Plain(tcp));
            read_greeting(&mut client).await?;
            timed(TIMEOUT, "STARTTLS", async {
                client
                    .run_command_and_check_ok("STARTTLS", None)
                    .await
                    .map_err(|e| MailError::Protocol(format!("imap STARTTLS refused: {e}")))
            })
            .await?;
            let Conn::Plain(tcp) = client.into_inner() else { unreachable!() };
            let tls = tls_wrap(tcp, &config.host).await?;
            let client = Client::new(tls);
            return login(client, &config.auth).await;
        }
    };
    let mut client = Client::new(conn);
    read_greeting(&mut client).await?;
    login(client, &config.auth).await
}

async fn read_greeting(client: &mut Client<Conn>) -> Result<(), MailError> {
    tokio::time::timeout(TIMEOUT, client.read_response())
        .await
        .map_err(|_| MailError::Connect("imap greeting timed out".into()))?
        .map_err(io_err)?
        .ok_or_else(|| MailError::Connect("imap server closed the connection".into()))?;
    Ok(())
}

struct XOAuth2<'a> {
    user: &'a str,
    token: &'a str,
}

impl async_imap::Authenticator for XOAuth2<'_> {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        format!("user={}\x01auth=Bearer {}\x01\x01", self.user, self.token)
    }
}

async fn login(client: Client<Conn>, auth: &ImapAuth) -> Result<RealSession, MailError> {
    let result = match auth {
        ImapAuth::Password { user, password } => tokio::time::timeout(TIMEOUT, client.login(user, password)).await,
        ImapAuth::XOAuth2 { user, access_token } => {
            tokio::time::timeout(TIMEOUT, client.authenticate("XOAUTH2", XOAuth2 { user, token: access_token })).await
        }
    };
    match result {
        Err(_) => Err(MailError::Connect("imap login timed out".into())),
        Ok(Ok(session)) => Ok(RealSession { session, command_timeout: COMMAND_TIMEOUT, transfer_timeout: TRANSFER_TIMEOUT }),
        Ok(Err((e, _))) => Err(match e {
            async_imap::error::Error::No(m) | async_imap::error::Error::Bad(m) => MailError::Auth(format!("imap: {m}")),
            async_imap::error::Error::Parse(async_imap::error::ParseError::Authentication(m, _)) => MailError::Auth(format!("imap: {m}")),
            other => proto_err(other),
        }),
    }
}

/// A logged-in IMAP session.
pub struct RealSession {
    session: Session<Conn>,
    /// [`COMMAND_TIMEOUT`] and [`TRANSFER_TIMEOUT`]; fields so that a
    /// test needn't wait a minute.
    command_timeout: Duration,
    transfer_timeout: Duration,
}

impl RealSession {
    fn drain(&mut self) {
        while self.session.unsolicited_responses.try_recv().is_ok() {}
    }
}

impl ImapSession for RealSession {
    fn select<'a>(&'a mut self, folder: &'a str) -> BoxFut<'a, FolderState> {
        Box::pin(async move {
            let mb = timed(self.command_timeout, "SELECT", async { self.session.select(folder).await.map_err(proto_err) }).await?;
            self.drain();
            Ok(FolderState { uid_validity: mb.uid_validity.unwrap_or(0), exists: mb.exists })
        })
    }

    fn list_after<'a>(&'a mut self, after_uid: u32) -> BoxFut<'a, Vec<RemoteMessage>> {
        Box::pin(async move {
            let set = format!("{}:*", after_uid.saturating_add(1));
            let fetches: Vec<_> = timed(self.command_timeout, "listing new mail", async {
                self.session.uid_fetch(&set, "(UID RFC822.SIZE)").await.map_err(proto_err)?.try_collect().await.map_err(proto_err)
            })
            .await?;
            self.drain();
            // "n:*" always matches the last message, even when its UID
            // is below n — filter those out.
            let mut list: Vec<RemoteMessage> = fetches
                .iter()
                .filter_map(|f| Some(RemoteMessage { uid: f.uid?, size: f.size.unwrap_or(0) }))
                .filter(|m| m.uid > after_uid)
                .collect();
            list.sort_by_key(|m| m.uid);
            list.dedup_by_key(|m| m.uid);
            Ok(list)
        })
    }

    fn fetch<'a>(&'a mut self, uid: u32) -> BoxFut<'a, Vec<u8>> {
        Box::pin(async move {
            // BODY.PEEK keeps \Seen untouched (after_import = track).
            let fetches: Vec<_> = timed(self.transfer_timeout, "fetching a message", async {
                self.session
                    .uid_fetch(uid.to_string(), "(UID BODY.PEEK[])")
                    .await
                    .map_err(proto_err)?
                    .try_collect()
                    .await
                    .map_err(proto_err)
            })
            .await?;
            self.drain();
            fetches
                .iter()
                .find(|f| f.uid == Some(uid))
                .and_then(|f| f.body().map(<[u8]>::to_vec))
                .ok_or_else(|| MailError::Protocol(format!("imap: message uid {uid} has no body")))
        })
    }

    fn mark_seen<'a>(&'a mut self, uid: u32) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let _: Vec<_> = timed(self.command_timeout, "STORE", async {
                self.session
                    .uid_store(uid.to_string(), "+FLAGS.SILENT (\\Seen)")
                    .await
                    .map_err(proto_err)?
                    .try_collect()
                    .await
                    .map_err(proto_err)
            })
            .await?;
            self.drain();
            Ok(())
        })
    }

    fn move_to<'a>(&'a mut self, uid: u32, folder: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let session = &mut self.session;
            // One limit for the whole exchange: none of its steps carries mail.
            timed(self.command_timeout, "MOVE", async {
                // The folder may not exist yet; an error here is fine.
                let _ = session.create(folder).await;
                let uid_s = uid.to_string();
                if session.uid_mv(&uid_s, folder).await.is_err() {
                    // No MOVE extension: COPY, flag \Deleted, expunge.
                    session.uid_copy(&uid_s, folder).await.map_err(proto_err)?;
                    let _: Vec<_> = session
                        .uid_store(&uid_s, "+FLAGS.SILENT (\\Deleted)")
                        .await
                        .map_err(proto_err)?
                        .try_collect()
                        .await
                        .map_err(proto_err)?;
                    let _: Vec<_> = session.expunge().await.map_err(proto_err)?.try_collect().await.map_err(proto_err)?;
                }
                Ok(())
            })
            .await?;
            self.drain();
            Ok(())
        })
    }

    fn append<'a>(&'a mut self, folder: &'a str, raw: &'a [u8]) -> BoxFut<'a, ()> {
        Box::pin(async move {
            timed(self.transfer_timeout, "APPEND", async {
                self.session.append(folder, Some("(\\Seen)"), None, raw).await.map_err(proto_err)
            })
            .await?;
            self.drain();
            Ok(())
        })
    }

    fn logout<'a>(&'a mut self) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), self.session.logout()).await;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plaintext_only_to_local_hosts() {
        assert!(tls_allowed(ImapTls::None, "localhost"));
        assert!(tls_allowed(ImapTls::None, "greenmail"));
        assert!(!tls_allowed(ImapTls::None, "imap.example.com"));
        assert!(tls_allowed(ImapTls::Implicit, "imap.example.com"));
    }

    #[tokio::test]
    async fn plaintext_to_a_remote_host_is_refused_before_connecting() {
        let cfg = ImapConfig {
            host: "imap.example.com".into(),
            port: 143,
            tls: ImapTls::None,
            auth: ImapAuth::Password { user: "u".into(), password: "p".into() },
        };
        assert!(matches!(connect(&cfg).await, Err(MailError::Invalid(_))));
    }

    /// The connection goes to the addresses given, not to what the
    /// host name resolves to.
    #[tokio::test]
    async fn connects_to_the_given_addresses_only() {
        use tokio::io::AsyncWriteExt;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(b"* BYE not today\r\n").await.unwrap();
        });
        // `mailhost` resolves nowhere; plaintext is allowed to a dotless name.
        let cfg = ImapConfig {
            host: "mailhost".into(),
            port: 143,
            tls: ImapTls::None,
            auth: ImapAuth::Password { user: "u".into(), password: "p".into() },
        };
        // Reaching the login step proves the TCP connection was made.
        let err = connect_to(&cfg, Some(&[addr])).await.err().expect("the fake server ends the session");
        assert!(!matches!(&err, MailError::Connect(m) if m.contains("imap connect to")), "{err:?}");
        server.await.unwrap();
        let err = connect_to(&cfg, Some(&[])).await.err().expect("no address, no connection");
        assert!(matches!(&err, MailError::Connect(m) if m.contains("imap connect to mailhost:143")), "{err:?}");
    }

    /// A server that accepts the login and then goes silent: the command
    /// fails after its limit instead of waiting for good.
    #[tokio::test]
    async fn a_server_that_stops_answering_times_out() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            socket.write_all(b"* OK ready\r\n").await.unwrap();
            let mut buf = [0u8; 512];
            let n = socket.read(&mut buf).await.unwrap();
            let line = String::from_utf8_lossy(&buf[..n]).to_string();
            let tag = line.split_whitespace().next().unwrap().to_string();
            socket.write_all(format!("{tag} OK logged in\r\n").as_bytes()).await.unwrap();
            // Read what follows, answer nothing.
            while socket.read(&mut buf).await.unwrap_or(0) > 0 {}
        });
        let cfg = ImapConfig {
            host: "127.0.0.1".into(),
            port,
            tls: ImapTls::None,
            auth: ImapAuth::Password { user: "u".into(), password: "p".into() },
        };
        let mut session = connect(&cfg).await.unwrap();
        session.command_timeout = Duration::from_millis(200);
        session.transfer_timeout = Duration::from_millis(200);
        for err in [session.select("INBOX").await.unwrap_err(), session.fetch(1).await.unwrap_err()] {
            assert!(matches!(&err, MailError::Connect(m) if m.contains("timed out")), "{err:?}");
        }
        server.abort();
    }

    #[test]
    fn debug_never_prints_secrets() {
        let a = ImapAuth::Password { user: "u".into(), password: "hunter2".into() };
        assert!(!format!("{a:?}").contains("hunter2"));
    }
}
