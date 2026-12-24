//! The mail operations tiny-crm needs, behind a trait so tests and the
//! dev setup can swap the network for an in-memory fake
//! ([`FakeBackend`]): no test needs a mail server.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::imap::{ImapAuth, ImapConfig};
use crate::smtp::{OutgoingMail, SmtpAuth, SmtpConfig};
use crate::{BoxFut, MailError};

/// A selected folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderState {
    pub uid_validity: u32,
    pub exists: u32,
}

/// A message on the server, before fetching it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteMessage {
    pub uid: u32,
    pub size: u32,
}

/// A logged-in IMAP session.
pub trait ImapSession: Send {
    fn select<'a>(&'a mut self, folder: &'a str) -> BoxFut<'a, FolderState>;
    /// Messages with a UID above `after_uid`, ascending.
    fn list_after<'a>(&'a mut self, after_uid: u32) -> BoxFut<'a, Vec<RemoteMessage>>;
    /// The raw message, without setting `\Seen`.
    fn fetch<'a>(&'a mut self, uid: u32) -> BoxFut<'a, Vec<u8>>;
    fn mark_seen<'a>(&'a mut self, uid: u32) -> BoxFut<'a, ()>;
    /// Move to `folder` (created if missing).
    fn move_to<'a>(&'a mut self, uid: u32, folder: &'a str) -> BoxFut<'a, ()>;
    /// Append a message (flagged `\Seen`), e.g. a reply to `Sent`.
    fn append<'a>(&'a mut self, folder: &'a str, raw: &'a [u8]) -> BoxFut<'a, ()>;
    fn logout<'a>(&'a mut self) -> BoxFut<'a, ()>;
}

/// IMAP in, SMTP out.
pub trait MailBackend: Send + Sync {
    fn open_imap<'a>(&'a self, config: &'a ImapConfig) -> BoxFut<'a, Box<dyn ImapSession>>;
    fn send<'a>(&'a self, config: &'a SmtpConfig, mail: &'a OutgoingMail) -> BoxFut<'a, ()>;
    /// Connect, EHLO and authenticate without sending.
    fn check_smtp<'a>(&'a self, config: &'a SmtpConfig) -> BoxFut<'a, ()>;
}

/// Resolves a host for a connection (host, port → addresses) or
/// refuses it. The connection then goes to these addresses and the
/// name is not resolved a second time; the host name stays the name
/// for TLS.
pub type Resolver = Arc<dyn Fn(String, u16) -> BoxFut<'static, Vec<std::net::SocketAddr>> + Send + Sync>;

/// The real network: async-imap and lettre.
#[derive(Clone, Default)]
pub struct RealBackend {
    /// `None`: the system resolver, any address.
    resolver: Option<Resolver>,
}

impl RealBackend {
    /// Connect only where `resolver` says: tiny-crm passes one that
    /// refuses addresses inside the server's own network, because a
    /// mailbox's hosts are entered by people.
    pub fn with_resolver(resolver: Resolver) -> Self {
        Self { resolver: Some(resolver) }
    }

    async fn resolve(&self, host: &str, port: u16) -> Result<Option<Vec<std::net::SocketAddr>>, MailError> {
        match &self.resolver {
            Some(resolve) => Ok(Some(resolve(host.to_string(), port).await?)),
            None => Ok(None),
        }
    }
}

impl std::fmt::Debug for RealBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RealBackend").field("resolver", &self.resolver.is_some()).finish()
    }
}

impl MailBackend for RealBackend {
    fn open_imap<'a>(&'a self, config: &'a ImapConfig) -> BoxFut<'a, Box<dyn ImapSession>> {
        Box::pin(async move {
            let addrs = self.resolve(&config.host, config.port).await?;
            let s = crate::imap::connect_to(config, addrs.as_deref()).await?;
            Ok(Box::new(s) as Box<dyn ImapSession>)
        })
    }

    fn send<'a>(&'a self, config: &'a SmtpConfig, mail: &'a OutgoingMail) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let addrs = self.resolve(&config.host, config.port).await?;
            crate::smtp::send_to(config, addrs.as_deref(), mail).await
        })
    }

    fn check_smtp<'a>(&'a self, config: &'a SmtpConfig) -> BoxFut<'a, ()> {
        Box::pin(async move {
            let addrs = self.resolve(&config.host, config.port).await?;
            crate::smtp::check_to(config, addrs.as_deref()).await
        })
    }
}

/// One fake account: folders of (uid → (raw, seen)).
#[derive(Debug, Default)]
struct FakeAccount {
    password: String,
    uid_validity: u32,
    next_uid: u32,
    folders: BTreeMap<String, BTreeMap<u32, (Vec<u8>, bool)>>,
}

#[derive(Debug, Default)]
struct FakeState {
    accounts: BTreeMap<String, FakeAccount>,
    sent: Vec<(SmtpConfig, OutgoingMail)>,
    /// Errors to return from the next sends, in order.
    send_failures: Vec<MailError>,
    logins: usize,
}

/// An in-memory IMAP/SMTP server for tests. Clones share state.
#[derive(Clone, Default)]
pub struct FakeBackend {
    state: Arc<Mutex<FakeState>>,
}

impl FakeBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an account (login `user` / `password`, or any XOAUTH2 token
    /// equal to `password`).
    pub fn add_account(&self, user: &str, password: &str) {
        let mut s = self.state.lock().unwrap();
        let acc = s.accounts.entry(user.to_string()).or_default();
        acc.password = password.to_string();
        acc.uid_validity = 1;
        acc.next_uid = 1;
        acc.folders.entry("INBOX".to_string()).or_default();
    }

    /// Deliver a raw mail into a folder; returns its UID.
    pub fn deliver(&self, user: &str, folder: &str, raw: &[u8]) -> u32 {
        let mut s = self.state.lock().unwrap();
        let acc = s.accounts.get_mut(user).expect("fake account");
        let uid = acc.next_uid;
        acc.next_uid += 1;
        acc.folders.entry(folder.to_string()).or_default().insert(uid, (raw.to_vec(), false));
        uid
    }

    /// Change UIDVALIDITY (as a server rebuilding its index would) and
    /// renumber all messages.
    pub fn reset_uid_validity(&self, user: &str) {
        let mut s = self.state.lock().unwrap();
        let acc = s.accounts.get_mut(user).expect("fake account");
        acc.uid_validity += 1;
        let mut next = 1;
        for folder in acc.folders.values_mut() {
            let old = std::mem::take(folder);
            for (_, m) in old {
                folder.insert(next, m);
                next += 1;
            }
        }
        acc.next_uid = next;
    }

    /// (uid, seen) of the messages in a folder.
    pub fn folder(&self, user: &str, folder: &str) -> Vec<(u32, bool)> {
        let s = self.state.lock().unwrap();
        s.accounts
            .get(user)
            .and_then(|a| a.folders.get(folder))
            .map(|f| f.iter().map(|(uid, (_, seen))| (*uid, *seen)).collect())
            .unwrap_or_default()
    }

    /// Raw messages in a folder.
    pub fn folder_raw(&self, user: &str, folder: &str) -> Vec<Vec<u8>> {
        let s = self.state.lock().unwrap();
        s.accounts
            .get(user)
            .and_then(|a| a.folders.get(folder))
            .map(|f| f.values().map(|(raw, _)| raw.clone()).collect())
            .unwrap_or_default()
    }

    /// Mails sent so far.
    pub fn sent(&self) -> Vec<(SmtpConfig, OutgoingMail)> {
        self.state.lock().unwrap().sent.clone()
    }

    /// Make the next `send`s fail with these errors.
    pub fn fail_next_sends(&self, errors: Vec<MailError>) {
        self.state.lock().unwrap().send_failures = errors;
    }

    pub fn logins(&self) -> usize {
        self.state.lock().unwrap().logins
    }

    fn check_login(&self, user: &str, secret: &str) -> Result<(), MailError> {
        let mut s = self.state.lock().unwrap();
        s.logins += 1;
        match s.accounts.get(user) {
            Some(acc) if acc.password == secret => Ok(()),
            _ => Err(MailError::Auth("fake: invalid credentials".into())),
        }
    }
}

struct FakeSession {
    backend: FakeBackend,
    user: String,
    selected: String,
}

impl FakeSession {
    fn with<T>(&self, f: impl FnOnce(&mut FakeAccount) -> T) -> T {
        let mut s = self.backend.state.lock().unwrap();
        f(s.accounts.get_mut(&self.user).expect("fake account"))
    }
}

fn ready<'a, T: Send + 'a>(v: Result<T, MailError>) -> BoxFut<'a, T> {
    Box::pin(async move { v })
}

impl ImapSession for FakeSession {
    fn select<'a>(&'a mut self, folder: &'a str) -> BoxFut<'a, FolderState> {
        self.selected = folder.to_string();
        let r = self.with(|a| match a.folders.get(folder) {
            Some(f) => Ok(FolderState { uid_validity: a.uid_validity, exists: f.len() as u32 }),
            None => Err(MailError::Protocol(format!("fake: no folder {folder}"))),
        });
        ready(r)
    }

    fn list_after<'a>(&'a mut self, after_uid: u32) -> BoxFut<'a, Vec<RemoteMessage>> {
        let sel = self.selected.clone();
        let r = self.with(|a| {
            Ok(a.folders
                .get(&sel)
                .map(|f| {
                    f.range(after_uid.saturating_add(1)..)
                        .map(|(uid, (raw, _))| RemoteMessage { uid: *uid, size: raw.len() as u32 })
                        .collect()
                })
                .unwrap_or_default())
        });
        ready(r)
    }

    fn fetch<'a>(&'a mut self, uid: u32) -> BoxFut<'a, Vec<u8>> {
        let sel = self.selected.clone();
        let r = self.with(|a| {
            a.folders
                .get(&sel)
                .and_then(|f| f.get(&uid))
                .map(|(raw, _)| raw.clone())
                .ok_or_else(|| MailError::Protocol(format!("fake: no uid {uid}")))
        });
        ready(r)
    }

    fn mark_seen<'a>(&'a mut self, uid: u32) -> BoxFut<'a, ()> {
        let sel = self.selected.clone();
        self.with(|a| {
            if let Some((_, seen)) = a.folders.get_mut(&sel).and_then(|f| f.get_mut(&uid)) {
                *seen = true;
            }
        });
        ready(Ok(()))
    }

    fn move_to<'a>(&'a mut self, uid: u32, folder: &'a str) -> BoxFut<'a, ()> {
        let sel = self.selected.clone();
        let r = self.with(|a| {
            let msg =
                a.folders.get_mut(&sel).and_then(|f| f.remove(&uid)).ok_or_else(|| MailError::Protocol(format!("fake: no uid {uid}")))?;
            let new_uid = a.next_uid;
            a.next_uid += 1;
            a.folders.entry(folder.to_string()).or_default().insert(new_uid, msg);
            Ok(())
        });
        ready(r)
    }

    fn append<'a>(&'a mut self, folder: &'a str, raw: &'a [u8]) -> BoxFut<'a, ()> {
        self.with(|a| {
            let uid = a.next_uid;
            a.next_uid += 1;
            a.folders.entry(folder.to_string()).or_default().insert(uid, (raw.to_vec(), true));
        });
        ready(Ok(()))
    }

    fn logout<'a>(&'a mut self) -> BoxFut<'a, ()> {
        ready(Ok(()))
    }
}

impl MailBackend for FakeBackend {
    fn open_imap<'a>(&'a self, config: &'a ImapConfig) -> BoxFut<'a, Box<dyn ImapSession>> {
        let (user, secret) = match &config.auth {
            ImapAuth::Password { user, password } => (user.clone(), password.clone()),
            ImapAuth::XOAuth2 { user, access_token } => (user.clone(), access_token.clone()),
        };
        let r = self
            .check_login(&user, &secret)
            .map(|_| Box::new(FakeSession { backend: self.clone(), user, selected: String::new() }) as Box<dyn ImapSession>);
        ready(r)
    }

    fn send<'a>(&'a self, config: &'a SmtpConfig, mail: &'a OutgoingMail) -> BoxFut<'a, ()> {
        let r = (|| {
            self.check_smtp_login(config)?;
            mail.to_message()?; // the same validation as real sending
            let mut s = self.state.lock().unwrap();
            if !s.send_failures.is_empty() {
                return Err(s.send_failures.remove(0));
            }
            s.sent.push((config.clone(), mail.clone()));
            Ok(())
        })();
        ready(r)
    }

    fn check_smtp<'a>(&'a self, config: &'a SmtpConfig) -> BoxFut<'a, ()> {
        ready(self.check_smtp_login(config))
    }
}

impl FakeBackend {
    fn check_smtp_login(&self, config: &SmtpConfig) -> Result<(), MailError> {
        match &config.auth {
            SmtpAuth::None => Ok(()),
            SmtpAuth::Password { user, password } => self.check_login(user, password),
            SmtpAuth::XOAuth2 { user, access_token } => self.check_login(user, access_token),
        }
    }
}
