//! Receipts by mail (ADR 104): one mailbox is read, and each usable file
//! in a mail becomes a receipt in the inbox.
//!
//! Anyone can write to it. So a file is only what its content says, the
//! sender is shown as unchecked, there is a limit per day, and nothing is
//! checked, or sent to a model, without a person.
//!
//! A mail is remembered as read only after its receipts are stored, and
//! one that was cut off goes on where it stopped: none is lost, none is
//! taken in twice. Mails stay in the mailbox, marked as read.

use std::sync::Arc;
use std::time::Duration;

use sqlx::SqlitePool;
use tiny_books_api::*;
use tiny_core::error::{AppError, AppResult};
use tiny_core::net::InternalHosts;
use tiny_mail_core::files::{files, MailFile};
use tiny_mail_core::{ImapAuth, ImapConfig, ImapSession, ImapTls, MailBackend, MailError};

use crate::access::Person;
use crate::einvoice::{self, Found};
use crate::service::{self, coded, conflict};
use crate::AppState;

const SLOT: &str = "mailbox:password";
const MAX_FIELD: usize = 300;

/// Larger mails stay where they are. A file is a third larger in a mail.
const MAX_MAIL_BYTES: u32 = 35_000_000;
const MAILS_PER_ROUND: usize = 50;
/// Files of one mail that become receipts.
const FILES_PER_MAIL: usize = 20;
/// Per day (UTC); the rest waits in the mailbox until the next.
pub const RECEIPTS_PER_DAY: i64 = 200;
const MAILS_PER_DAY: i64 = 1_000;
const BYTES_PER_DAY: i64 = 1_000_000_000;
/// After this many failures the files that can't be taken in are left out.
const TRIES: i64 = 3;
/// Logos and signatures are smaller than any photo of a receipt.
const MIN_PICTURE_SIDE: u32 = 400;
/// Senders and subjects of mails without a receipt are kept this long.
const REMEMBER_DAYS: i64 = 90;

/// The real network. The host is entered by a person, so unless `hosts`
/// allows it, only addresses outside the server's own network are used.
pub fn backend(hosts: InternalHosts) -> Arc<dyn MailBackend> {
    Arc::new(tiny_mail_core::RealBackend::with_resolver(Arc::new(move |host: String, port: u16| {
        Box::pin(async move { tiny_core::net::resolve_checked(&host, port, hosts).await.map_err(|e| MailError::Connect(e.to_string())) })
    })))
}

/// The mailbox as stored.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Mailbox {
    pub enabled: bool,
    pub address: String,
    pub host: String,
    pub port: u16,
    pub tls: String,
    pub username: String,
    password_sealed: String,
    pub folder: String,
    uidvalidity: i64,
    last_uid: i64,
    renumbered_to: i64,
    /// Why nothing comes in; empty: all is well.
    pub problem: String,
    pub polled_at: Option<String>,
    since: String,
}

impl Mailbox {
    fn login(&self, state: &AppState) -> Option<ImapConfig> {
        let password = state.reading.secret.as_ref()?.open(SLOT, &self.password_sealed)?;
        let auth = ImapAuth::Password { user: self.username.clone(), password };
        Some(ImapConfig { host: self.host.clone(), port: self.port, tls: ImapTls::parse(&self.tls)?, auth })
    }
}

pub async fn mailbox(pool: &SqlitePool) -> Result<Option<Mailbox>, sqlx::Error> {
    let sql = "SELECT enabled, address, host, port, tls, username, password_sealed, folder, uidvalidity, last_uid, renumbered_to, problem,
         polled_at, since FROM mailbox";
    sqlx::query_as(sql).fetch_optional(pool).await
}

/// Fails when a stored password can't be opened, like
/// [`crate::reading::startup_check`].
pub async fn startup_check(state: &AppState) -> Result<(), String> {
    match mailbox(&state.pool).await.map_err(|e| e.to_string())? {
        Some(m) if m.login(state).is_none() => {
            Err("the password of the mailbox for receipts can't be decrypted (is TINY_BOOKS_SECRET_KEY missing or changed?)".into())
        }
        _ => Ok(()),
    }
}

// ---- Setup ----

/// What the settings page sends.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(default)]
pub struct MailboxInput {
    pub address: String,
    pub host: String,
    /// Empty: the usual one.
    pub port: String,
    pub tls: String,
    /// Empty: the address.
    pub username: String,
    /// Empty: the stored one stays.
    pub password: String,
    /// Empty: the inbox.
    pub folder: String,
}

fn sha256_hex(content: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(content).iter().map(|b| format!("{b:02x}")).collect()
}

fn code_of(e: &MailError) -> &'static str {
    if e.is_auth() {
        "mail-problem-login"
    } else {
        "mail-problem-connection"
    }
}

/// Save it after signing in once. Only mail that comes from now on is read.
pub async fn save(state: &AppState, who: &Person, input: &MailboxInput) -> AppResult<()> {
    who.require_manage()?;
    let hosts = state.reading.hosts;
    let secret = state.reading.secret.as_ref().ok_or_else(|| coded("mail-no-secret"))?;
    let or = |text: &str, other: &str| if text.trim().is_empty() { other.to_string() } else { text.trim().to_string() };
    let address =
        tiny_mail_core::parse::parse_display_addr(&input.address).map(|a| a.email).ok_or_else(|| coded("mail-address-invalid"))?;
    let host = input.host.trim().to_ascii_lowercase();
    let (username, folder) = (or(&input.username, &address), or(&input.folder, "INBOX"));
    let sound = |t: &str| !t.is_empty() && t.len() <= MAX_FIELD && !t.chars().any(char::is_control);
    if ![address.as_str(), &host, &username, &folder].into_iter().all(sound) || host.contains(['/', ':', '@', ' ']) {
        return Err(coded("mail-field-invalid"));
    }
    if input.password.len() > MAX_FIELD || input.password.chars().any(char::is_control) {
        return Err(coded("mail-field-invalid"));
    }
    let tls = ImapTls::parse(&input.tls).filter(|t| hosts.allowed() || *t != ImapTls::None).ok_or_else(|| coded("mail-field-invalid"))?;
    let port = match input.port.trim() {
        "" => tls.default_port(),
        p => p.parse().ok().filter(|p| *p > 0).ok_or_else(|| coded("mail-port-invalid"))?,
    };
    tiny_core::net::check_at_save(&host, hosts).await.map_err(|_| coded("mail-host-internal"))?;

    let old = mailbox(&state.pool).await?;
    // The stored password goes only where it was meant to go.
    let same = |m: &Mailbox| m.host == host && m.username == username && m.port == port && m.tls == tls.as_str();
    let password_sealed = match &old {
        _ if !input.password.is_empty() => secret.seal(SLOT, &input.password),
        Some(m) if same(m) => m.password_sealed.clone(),
        _ => return Err(coded("mail-password-required")),
    };
    let new = Mailbox {
        enabled: true,
        address,
        host: host.clone(),
        port,
        tls: tls.as_str().into(),
        username: username.clone(),
        password_sealed,
        folder,
        uidvalidity: 0,
        last_uid: 0,
        renumbered_to: 0,
        problem: String::new(),
        polled_at: None,
        since: String::new(),
    };
    let login = new.login(state).ok_or_else(|| coded("mail-password-required"))?;
    let (validity, newest) = look(state, &login, &new.folder).await.map_err(|e| {
        tracing::warn!("the mailbox for receipts: {e}");
        coded(match &e {
            MailError::Protocol(_) | MailError::Rejected(_) => "mail-problem-folder",
            e => code_of(e),
        })
    })?;

    // The same mailbox goes on where it was; another starts now.
    let goes_on = old.filter(|m| m.host == new.host && m.username == new.username && m.folder == new.folder);
    match goes_on {
        Some(_) => {
            sqlx::query("UPDATE mailbox SET enabled = 1, address = ?, port = ?, tls = ?, password_sealed = ?, problem = '', saved_by = ?")
                .bind(&new.address)
                .bind(new.port)
                .bind(&new.tls)
                .bind(&new.password_sealed)
                .bind(&who.label)
                .execute(&state.pool)
                .await?;
        }
        None => {
            sqlx::query(
                "INSERT OR REPLACE INTO mailbox (id, address, host, port, tls, username, password_sealed, folder, uidvalidity, last_uid, saved_by)
                 VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&new.address)
            .bind(&new.host)
            .bind(new.port)
            .bind(&new.tls)
            .bind(&new.username)
            .bind(&new.password_sealed)
            .bind(&new.folder)
            .bind(validity)
            .bind(newest)
            .bind(&who.label)
            .execute(&state.pool)
            .await?;
        }
    }
    tracing::info!(target: "audit", log = "audit", event = "mailbox.set_up", %host, by = %who.label);
    Ok(())
}

/// Sign in and find out where the folder ends.
async fn look(state: &AppState, login: &ImapConfig, folder: &str) -> Result<(i64, i64), MailError> {
    let mut session = state.mail.open_imap(login).await?;
    let found = async {
        let at = session.select(folder).await?;
        let newest = session.list_after(0).await?.last().map_or(0, |m| m.uid);
        Ok((i64::from(at.uid_validity), i64::from(newest)))
    }
    .await;
    let _ = session.logout().await;
    found
}

/// Pause it or go on. What comes in meanwhile is read afterwards.
pub async fn switch(state: &AppState, who: &Person, on: bool) -> AppResult<()> {
    who.require_manage()?;
    sqlx::query("UPDATE mailbox SET enabled = ?").bind(on).execute(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "mailbox.switched", on, by = %who.label);
    Ok(())
}

/// Forget the mailbox and its password. The receipts stay.
pub async fn remove(state: &AppState, who: &Person) -> AppResult<()> {
    who.require_manage()?;
    sqlx::query("DELETE FROM mailbox").execute(&state.pool).await?;
    tracing::info!(target: "audit", log = "audit", event = "mailbox.removed", by = %who.label);
    Ok(())
}

// ---- What came in ----

/// A mail as the settings page lists it.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Seen {
    pub at: String,
    pub sender: String,
    pub subject: String,
    pub outcome: String,
    pub receipts: i64,
}

pub async fn latest(pool: &SqlitePool) -> Result<Vec<Seen>, sqlx::Error> {
    let sql = "SELECT at, sender, subject, outcome, (SELECT COUNT(*) FROM receipts r WHERE r.mail_id = m.id) AS receipts
         FROM mails m WHERE sender <> '' ORDER BY id DESC LIMIT 20";
    sqlx::query_as(sql).fetch_all(pool).await
}

/// The subject of the mail a receipt came with.
pub async fn subject_of(pool: &SqlitePool, receipt: i64) -> Result<String, sqlx::Error> {
    let sql = "SELECT m.subject FROM mails m JOIN receipts r ON r.mail_id = m.id WHERE r.id = ?";
    Ok(sqlx::query_scalar(sql).bind(receipt).fetch_optional(pool).await?.unwrap_or_default())
}

// ---- Fetching ----

/// What one round brought.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Round {
    pub receipts: usize,
    pub mails: usize,
    /// More is waiting.
    pub more: bool,
}

/// Why a round ended early, as the code of a message.
type Stopped = &'static str;

/// Read what is new.
pub async fn fetch(state: &AppState) -> AppResult<Round> {
    let lease = tiny_core::lease::acquire(&state.pool, "books.mailbox").await?.ok_or_else(|| conflict("mail-busy"))?;
    let done = fetch_leased(state).await;
    lease.release().await;
    done
}

async fn fetch_leased(state: &AppState) -> AppResult<Round> {
    let Some(m) = mailbox(&state.pool).await?.filter(|m| m.enabled) else {
        return Err(conflict("mail-off"));
    };
    // Trying a refused password over and over locks accounts.
    if m.problem == "mail-problem-login" {
        return Err(conflict("mail-problem-login"));
    }
    let mut round = Round::default();
    let problem = match at_limit(&state.pool).await? {
        true => "mail-limit",
        false => read_new(state, &m, &mut round).await?.err().unwrap_or_default(),
    };
    // Not a setup that was saved while this was on its way.
    sqlx::query("UPDATE mailbox SET problem = ?, polled_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE password_sealed = ?")
        .bind(problem)
        .bind(&m.password_sealed)
        .execute(&state.pool)
        .await?;
    if round.mails > 0 {
        tracing::info!(target: "mail", log = "mail", event = "mailbox.fetched", mails = round.mails, receipts = round.receipts, problem);
    }
    if problem.is_empty() || round.receipts > 0 {
        Ok(round)
    } else {
        Err(conflict(problem))
    }
}

/// The inner result says why it ended early.
async fn read_new(state: &AppState, m: &Mailbox, round: &mut Round) -> AppResult<Result<(), Stopped>> {
    let failed = |e: MailError| {
        tracing::warn!("the mailbox for receipts: {e}");
        code_of(&e)
    };
    let Some(login) = m.login(state) else { return Ok(Err("mail-problem-login")) };
    let mut session = match state.mail.open_imap(&login).await {
        Ok(session) => session,
        Err(e) => return Ok(Err(failed(e))),
    };
    let done = read_session(state, m, session.as_mut(), round).await;
    let _ = session.logout().await;
    match done {
        Ok(()) => Ok(Ok(())),
        Err(Stop::Mail(e)) => Ok(Err(failed(e))),
        Err(Stop::Code(code)) => Ok(Err(code)),
        Err(Stop::Other(e)) => Err(e),
    }
}

enum Stop {
    Mail(MailError),
    Code(Stopped),
    Other(AppError),
}

impl From<MailError> for Stop {
    fn from(e: MailError) -> Self {
        Self::Mail(e)
    }
}

impl From<AppError> for Stop {
    fn from(e: AppError) -> Self {
        Self::Other(e)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(e: sqlx::Error) -> Self {
        Self::Other(e.into())
    }
}

async fn read_session(state: &AppState, m: &Mailbox, session: &mut dyn ImapSession, round: &mut Round) -> Result<(), Stop> {
    let folder = session.select(&m.folder).await?;
    let (mut last_uid, mut renumbered_to) = (m.last_uid, m.renumbered_to);
    let mut list = Vec::new();
    if i64::from(folder.uid_validity) != m.uidvalidity {
        list = session.list_after(0).await?;
        (last_uid, renumbered_to) = (0, list.last().map_or(0, |m| i64::from(m.uid)));
        sqlx::query("UPDATE mailbox SET uidvalidity = ?, last_uid = 0, renumbered_to = ?")
            .bind(i64::from(folder.uid_validity))
            .bind(renumbered_to)
            .execute(&state.pool)
            .await?;
    } else {
        list.extend(session.list_after(u32::try_from(last_uid).unwrap_or(0)).await?);
    }
    list.retain(|msg| i64::from(msg.uid) > last_uid);
    round.more = list.len() > MAILS_PER_ROUND;
    list.truncate(MAILS_PER_ROUND);
    for msg in list {
        if at_limit(&state.pool).await? {
            round.more = false;
            return Err(Stop::Code("mail-limit"));
        }
        if msg.size > MAX_MAIL_BYTES {
            tracing::warn!(target: "mail", log = "mail", event = "mail.skipped_too_large", uid = msg.uid, size = msg.size);
            let key = format!("uid:{}:{}", folder.uid_validity, msg.uid);
            sqlx::query("INSERT OR IGNORE INTO mails (key, sender, subject, outcome) VALUES (?, '?', '', 'failed')")
                .bind(key)
                .execute(&state.pool)
                .await?;
        } else {
            let raw = session.fetch(msg.uid).await?;
            let since = (i64::from(msg.uid) <= renumbered_to).then_some(m.since.as_str());
            if let Some(receipts) = take_in(state, raw, since).await? {
                round.receipts += receipts;
                round.mails += 1;
                // Only a convenience for whoever opens the mailbox.
                if let Err(e) = session.mark_seen(msg.uid).await {
                    tracing::warn!("marking a mail as read: {e}");
                }
            }
        }
        sqlx::query("UPDATE mailbox SET last_uid = MAX(last_uid, ?)").bind(i64::from(msg.uid)).execute(&state.pool).await?;
    }
    Ok(())
}

async fn at_limit(pool: &SqlitePool) -> Result<bool, sqlx::Error> {
    let day = "strftime('%Y-%m-%dT00:00:00.000Z', 'now')";
    let sql = format!(
        "SELECT (SELECT COUNT(*) FROM mails WHERE at >= {day}), COUNT(*), COALESCE(SUM(file_size), 0)
         FROM receipts WHERE source = 'mail' AND created_at >= {day}"
    );
    let (mails, receipts, bytes): (i64, i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql)).fetch_one(pool).await?;
    Ok(mails >= MAILS_PER_DAY || receipts >= RECEIPTS_PER_DAY || bytes >= BYTES_PER_DAY)
}

/// One mail: how many receipts it became, or `None` when it was known or
/// is from before `since`.
async fn take_in(state: &AppState, raw: Vec<u8>, since: Option<&str>) -> Result<Option<usize>, Stop> {
    let parsed = tiny_mail_core::parse(&raw).unwrap_or_default();
    let sent = parsed.sent_at.and_then(|s| jiff::Timestamp::from_second(s).ok());
    if let (Some(sent), Some(since)) = (sent, since.and_then(|s| s.parse::<jiff::Timestamp>().ok())) {
        if sent < since {
            return Ok(None);
        }
    }
    let line = |text: &str, max: usize| -> String {
        let plain: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
    };
    // Not its Message-ID: some senders use the same one again, and then an
    // invoice would be lost.
    let key = sha256_hex(&raw);
    let sender = line(parsed.from.as_ref().map_or("?", |a| a.email.as_str()), 200);
    sqlx::query("INSERT OR IGNORE INTO mails (key, sender, subject) VALUES (?, ?, ?)")
        .bind(&key)
        .bind(&sender)
        .bind(line(&parsed.subject, 200))
        .execute(&state.pool)
        .await?;
    let (id, outcome): (i64, String) =
        sqlx::query_as("SELECT id, outcome FROM mails WHERE key = ?").bind(&key).fetch_one(&state.pool).await?;
    if outcome != "open" {
        return Ok(None);
    }
    let who = Person::by_mail(sender, state.stack_secret.clone());
    let (mut taken, mut failed) = (0, false);
    for f in usable(files(&raw)).await {
        // Stored before the process ended in the middle of this mail.
        let known = "SELECT EXISTS (SELECT 1 FROM receipts WHERE mail_id = ? AND sha256 = ?)";
        if sqlx::query_scalar(known).bind(id).bind(sha256_hex(&f.content)).fetch_one(&state.pool).await? {
            taken += 1;
            continue;
        }
        match service::hand_in_from(state, &who, &f.name, f.content, Some(id)).await {
            Ok(_) => taken += 1,
            // Not this mail's fault: it waits.
            Err(e @ AppError::Unavailable(_)) => {
                tracing::warn!("a receipt by mail: {e}");
                return Err(Stop::Code("mail-problem-files"));
            }
            Err(AppError::BadRequestCode { code, .. }) if code == "files-full" => return Err(Stop::Code("mail-problem-full")),
            Err(e) => {
                let sql = "UPDATE mails SET attempts = attempts + 1 WHERE id = ? RETURNING attempts";
                let attempts: i64 = sqlx::query_scalar(sql).bind(id).fetch_one(&state.pool).await?;
                tracing::warn!(target: "mail", log = "mail", event = "mail.failed", mail_id = id, attempts, error = %e);
                if attempts < TRIES {
                    return Err(Stop::Code("mail-problem-mail"));
                }
                // Given up, but not the other files.
                failed = true;
            }
        }
    }
    let outcome = match (failed, taken) {
        (true, _) => "failed",
        (false, 0) => "empty",
        _ => "taken",
    };
    finish(state, id, outcome).await?;
    Ok(Some(taken))
}

async fn finish(state: &AppState, id: i64, outcome: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE mails SET outcome = ? WHERE id = ?").bind(outcome).bind(id).execute(&state.pool).await?;
    Ok(())
}

/// The files that can be receipts: PDFs, e-invoices, and pictures that
/// aren't a logo. Next to a PDF, a picture in the text isn't one either.
async fn usable(files: Vec<MailFile>) -> Vec<MailFile> {
    let has_pdf = files.iter().any(|f| service::receipt_type(&f.content) == Some("application/pdf"));
    let mut found = Vec::new();
    for mut f in files {
        if f.content.len() > MAX_FILE_BYTES || found.len() >= FILES_PER_MAIL {
            continue;
        }
        let (usable, ending) = match service::receipt_type(&f.content) {
            Some("application/pdf") => (true, "pdf"),
            // Other XML, such as a report about mail delivery, isn't one.
            Some(t @ "application/xml") => (matches!(einvoice::read(t, f.content.clone()).await, Found::Invoice(_)), "xml"),
            Some(t) => (!(f.inline && has_pdf) && is_photo(&f.content), if t == "image/png" { "png" } else { "jpg" }),
            None => (false, ""),
        };
        if !usable {
            continue;
        }
        if f.name.is_empty() {
            f.name = format!("mail.{ending}");
        }
        found.push(f);
    }
    found
}

fn is_photo(content: &[u8]) -> bool {
    let size = image::ImageReader::new(std::io::Cursor::new(content)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    size.is_some_and(|(width, height)| width.min(height) >= MIN_PICTURE_SIDE)
}

/// Who wrote mails that brought no receipt is forgotten after a while.
/// That they were read isn't.
async fn forget_old(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE mails SET sender = '', subject = '' WHERE sender <> '' AND at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)
         AND NOT EXISTS (SELECT 1 FROM receipts r WHERE r.mail_id = mails.id)",
    )
    .bind(format!("-{REMEMBER_DAYS} days"))
    .execute(pool)
    .await?;
    Ok(())
}

/// Read the mailbox every `TINY_MAIL_POLL_SECS` (60).
pub fn spawn_poller(state: AppState) -> tokio::task::JoinHandle<()> {
    let every = tiny_core::config::parse_or("TINY_MAIL_POLL_SECS", 60_u64).max(5);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(every));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            // While the org doesn't use the app, mail waits (ADR 97).
            if !tiny_core::features::job_may_run("books").await {
                continue;
            }
            // In a task of its own: a panic over one mail ends this round only.
            let state = state.clone();
            let round = tokio::spawn(async move {
                forget_old(&state.pool).await?;
                if !mailbox(&state.pool).await?.is_some_and(|m| m.enabled && m.problem != "mail-problem-login") {
                    return Ok(());
                }
                while fetch(&state).await?.more {}
                Ok::<(), AppError>(())
            });
            match round.await {
                Ok(Ok(()) | Err(AppError::ConflictCode { .. })) => {}
                Ok(Err(e)) => tracing::error!("reading the mailbox for receipts: {e}"),
                Err(e) => tracing::error!("reading the mailbox for receipts: {e}"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(width, height).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn logos_and_other_files_are_no_receipts() {
        let file = |name: &str, content: Vec<u8>, inline| MailFile { name: name.into(), content, inline };
        let photo = || picture(900, 1200);
        let names = async |files: Vec<MailFile>| usable(files).await.into_iter().map(|f| f.name).collect::<Vec<_>>();
        let mail = vec![
            file("logo.png", picture(800, 120), true),
            file("", photo(), true),
            file("terms.docx", b"PK\x03\x04".to_vec(), false),
            file("report.xml", b"<?xml version=\"1.0\"?><feedback/>".to_vec(), false),
        ];
        assert_eq!(names(mail.clone()).await, ["mail.png"], "a phone's photo in the text counts");
        let pdf = file("invoice.pdf", b"%PDF-1.7".to_vec(), false);
        let with_pdf: Vec<_> = mail.into_iter().chain([pdf, file("till.png", photo(), false)]).collect();
        assert_eq!(names(with_pdf).await, ["invoice.pdf", "till.png"], "next to a PDF it is decoration");
    }
}
