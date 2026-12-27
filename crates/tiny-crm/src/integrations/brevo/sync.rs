//! The sync with Brevo (plan integrations.md, step 4). A job in the app
//! process; each run first reads unsubscribes, then writes.
//!
//! Rules:
//! - An unsubscribe always wins (G8). It is looked for twice: in the
//!   contacts Brevo changed since the last run (all of them once a day,
//!   because Brevo doesn't say whether an unsubscribe counts as a
//!   change), and for each person right before they are written.
//! - Nothing here lifts a block or changes the address of a contact in
//!   Brevo; either would subscribe someone again.
//! - Who no longer agrees, is deleted or has another address comes off
//!   the list. The contact itself stays in Brevo.
//! - Two processes may run this: a run is claimed in the database and
//!   the claim renewed before each write. Every step can be repeated.
//! - Nothing is sent before a person confirmed the setup. Once something
//!   was sent, unsubscribes are read and people taken off the list even
//!   while a changed setup waits for its confirmation.
//! - A problem only a person can solve pauses the sync; anything else is
//!   tried again, later each time.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;

use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tiny_core::integrations::{enabled, BREVO};
use tiny_crm_api::{SetConsent, CONSENT_AGREED, CONSENT_UNSUBSCRIBED};

use super::client::{ApiError, Client, Remote};
use super::{address_key, Brevo, Recipient};
use crate::consent::{self, ConsentError, Origin};
use crate::mail::outbox::Author;
use crate::secrets::SecretError;

const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";
/// Time between two runs.
const INTERVAL_MINUTES: i64 = 10;
/// How long a claim holds without being renewed. Longer than any single
/// call to Brevo can take.
const CLAIM_MINUTES: i64 = 5;
/// People written per run. The rest follows in the next one, right away,
/// so that a long first sync reads unsubscribes in between.
const WRITES_PER_RUN: usize = 500;
/// Minutes to wait after the first, second, ... failed run.
const BACKOFF_MINUTES: [i64; 4] = [1, 5, 15, 60];
/// From this many failed runs on, the setup asks for attention.
pub const FAILURES_FOR_ATTENTION: i64 = 5;
/// Refusals in a row that end a run: then it isn't about one contact.
const REFUSALS_IN_A_ROW: usize = 5;
/// Changes are read from this long before the last run, in case Brevo's
/// clock and ours differ.
const OVERLAP_MINUTES: i64 = 60;

/// What a run did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// Unsubscribes taken over from Brevo (addresses).
    pub unsubscribed: usize,
    pub written: usize,
    pub removed: usize,
    /// Brevo refused them.
    pub refused: usize,
    /// More people wait for the next run.
    pub more: bool,
}

/// Why a run ended early.
#[derive(Debug)]
enum Stop {
    /// The setup changed, or another process took over.
    Superseded,
    Db(sqlx::Error),
    Api(ApiError),
    Secret(SecretError),
    ListGone,
    AttributeGone(String),
    TooManyRefusals(String),
}

impl From<sqlx::Error> for Stop {
    fn from(e: sqlx::Error) -> Self {
        Stop::Db(e)
    }
}

impl From<ApiError> for Stop {
    fn from(e: ApiError) -> Self {
        Stop::Api(e)
    }
}

impl Stop {
    /// `(code, detail, needs a person)`. The codes are the message keys
    /// `brevo-problem-*`.
    fn problem(&self) -> (&'static str, String, bool) {
        match self {
            Stop::Superseded => ("", String::new(), false),
            Stop::Db(e) => ("database", e.to_string(), false),
            Stop::Api(e) => match e {
                ApiError::BadKey => ("key", String::new(), true),
                ApiError::IpBlocked(ip) => ("ip", ip.map(|i| i.to_string()).unwrap_or_default(), true),
                ApiError::NoPermission => ("permission", String::new(), true),
                ApiError::NotActivated => ("activation", String::new(), true),
                ApiError::RateLimited(_) => ("rate", String::new(), false),
                ApiError::Unreachable => ("unreachable", String::new(), false),
                ApiError::NotFound => ("unexpected", "404".into(), false),
                ApiError::Refused(status, _) | ApiError::Unexpected(status) => ("unexpected", status.to_string(), false),
            },
            Stop::Secret(SecretError::NoKey) => ("secret-key", String::new(), true),
            Stop::Secret(SecretError::Undecryptable) => ("undecryptable", String::new(), true),
            Stop::ListGone => ("list-gone", String::new(), true),
            Stop::AttributeGone(name) => ("attribute-gone", name.clone(), true),
            Stop::TooManyRefusals(message) => ("refusals", message.clone(), false),
        }
    }
}

#[derive(sqlx::FromRow)]
struct Claimed {
    list_id: Option<i64>,
    revision: i64,
    confirmed: bool,
    read_since: Option<String>,
    full_read_due: bool,
    failures: i64,
}

/// One run in progress.
struct Run<'a> {
    pool: &'a SqlitePool,
    client: Client<'a>,
    token: String,
    state: Claimed,
    report: Report,
}

/// Make the next run start now, also after a pause, and try refused
/// contacts again.
pub async fn request_run(pool: &SqlitePool, module: &Brevo) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("UPDATE brevo_connection SET next_run_at = NULL, paused = 0").execute(&mut *tx).await?;
    sqlx::query("UPDATE brevo_contacts SET retry_at = NULL").execute(&mut *tx).await?;
    tx.commit().await?;
    module.wake.notify_one();
    Ok(())
}

/// Do a run if one is due. `None`: nothing to do (off, not set up,
/// paused, not due yet, or another process is at it).
pub async fn run_due(pool: &SqlitePool, module: &Brevo) -> Result<Option<Report>, sqlx::Error> {
    if !enabled(BREVO) {
        return Ok(None);
    }
    let token = tiny_core::web::random_token();
    let claimed: Option<Claimed> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE brevo_connection
         SET run_token = ?, run_until = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+{CLAIM_MINUTES} minutes')
         WHERE api_key_enc <> '' AND paused = 0
           AND (next_run_at IS NULL OR next_run_at <= {NOW})
           AND (run_until IS NULL OR run_until <= {NOW})
           AND (confirmed_at IS NOT NULL OR EXISTS (SELECT 1 FROM brevo_contacts))
         RETURNING list_id, revision, confirmed_at IS NOT NULL AS confirmed, read_since, failures,
             full_read_at IS NULL OR full_read_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 day') AS full_read_due"
    )))
    .bind(&token)
    .fetch_optional(pool)
    .await?;
    let Some(state) = claimed else { return Ok(None) };
    let failures = state.failures;
    let key = super::api_key(pool, module.secret_key.as_ref()).await?;
    let mut report = Report::default();
    let result = match key {
        Err(e) => Err(Stop::Secret(e)),
        Ok(key) => {
            let client = Client::new(&module.url, &key).spaced(module.spacing);
            let mut run = Run { pool, client, token: token.clone(), state, report: Report::default() };
            let r = run.all().await;
            report = run.report;
            r
        }
    };
    finish(pool, &token, failures, &report, result).await?;
    Ok(Some(report))
}

/// Let go of the claim and note how it went. Does nothing when the claim
/// is no longer ours.
async fn finish(pool: &SqlitePool, token: &str, failures: i64, report: &Report, result: Result<(), Stop>) -> Result<(), sqlx::Error> {
    let (wait_minutes, wait_seconds, problem) = match &result {
        Err(Stop::Superseded) => return Ok(()),
        Ok(()) if report.more => (0, 0, None),
        Ok(()) => (INTERVAL_MINUTES, 0, None),
        Err(stop) => {
            let backoff = BACKOFF_MINUTES[(failures as usize).min(BACKOFF_MINUTES.len() - 1)];
            // After a 429 Brevo says how many seconds to wait.
            let seconds = match stop {
                Stop::Api(ApiError::RateLimited(Some(s))) => (*s).min(3600) as i64,
                _ => 0,
            };
            (backoff, seconds, Some(stop.problem()))
        }
    };
    let next = format!("strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+{wait_minutes} minutes', '+{wait_seconds} seconds')");
    let changed = match &problem {
        None => {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE brevo_connection SET run_token = NULL, run_until = NULL, last_run_at = {NOW}, next_run_at = {next},
                     failures = 0, problem = '', problem_detail = ''
                 WHERE run_token = ?"
            )))
            .bind(token)
            .execute(pool)
            .await?
        }
        Some((code, detail, paused)) => {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE brevo_connection SET run_token = NULL, run_until = NULL, next_run_at = {next},
                     failures = failures + 1, problem = ?, problem_detail = ?, paused = ?
                 WHERE run_token = ?"
            )))
            .bind(*code)
            .bind(detail.chars().take(300).collect::<String>())
            .bind(*paused)
            .bind(token)
            .execute(pool)
            .await?
        }
    };
    if changed.rows_affected() == 0 {
        return Ok(());
    }
    if let (Some((problem, _, paused)), Err(stop)) = (&problem, &result) {
        tracing::warn!(target: "audit", log = "audit", event = "brevo.sync_failed", problem, paused, error = ?stop);
    }
    if report.unsubscribed + report.written + report.removed + report.refused > 0 {
        tracing::info!(target: "audit", log = "audit", event = "brevo.synced", unsubscribed = report.unsubscribed, written = report.written,
            removed = report.removed, refused = report.refused);
    }
    Ok(())
}

/// A row of `brevo_contacts`.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Sent {
    email_key: String,
    brevo_id: Option<i64>,
    list_id: i64,
    fingerprint: String,
    attributes: String,
    failed_fingerprint: String,
    /// Refused, and it is too early to try again.
    waiting: bool,
}

fn fingerprint(r: &Recipient) -> String {
    let data = serde_json::to_string(&(&r.email, &r.attributes)).expect("strings serialize");
    Sha256::digest(data.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

impl Run<'_> {
    /// Keep the claim. Fails once the setup changed or the claim was lost.
    async fn renew(&self) -> Result<(), Stop> {
        let kept = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE brevo_connection SET run_until = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+{CLAIM_MINUTES} minutes')
             WHERE run_token = ? AND revision = ? AND api_key_enc <> ''"
        )))
        .bind(&self.token)
        .bind(self.state.revision)
        .execute(self.pool)
        .await?;
        // Switched off meanwhile: stop as well. The claim runs out.
        let on = enabled(BREVO);
        if kept.rows_affected() == 1 && on {
            Ok(())
        } else {
            Err(Stop::Superseded)
        }
    }

    async fn all(&mut self) -> Result<(), Stop> {
        if let (true, Some(list)) = (self.state.confirmed, self.state.list_id) {
            if !self.client.list_exists(list).await? {
                return Err(Stop::ListGone);
            }
        }
        self.read().await?;
        let fields = super::mapping(self.pool).await?;
        let recipients = super::selection(self.pool, &fields).await?.recipients;
        self.remove(&recipients).await?;
        if let (true, Some(list)) = (self.state.confirmed, self.state.list_id) {
            self.write(list, &fields, &recipients).await?;
        }
        Ok(())
    }

    /// Every list the CRM put someone on, and the current one.
    async fn our_lists(&self) -> Result<HashSet<i64>, sqlx::Error> {
        let mut lists: HashSet<i64> =
            sqlx::query_scalar("SELECT DISTINCT list_id FROM brevo_contacts").fetch_all(self.pool).await?.into_iter().collect();
        lists.extend(self.state.list_id);
        Ok(lists)
    }

    // ---- Reading ----

    async fn read(&mut self) -> Result<(), Stop> {
        let started = jiff::Timestamp::now();
        let since = match (&self.state.read_since, self.state.full_read_due) {
            (Some(s), false) => s.parse::<jiff::Timestamp>().ok().map(|t| t - jiff::SignedDuration::from_mins(OVERLAP_MINUTES)),
            _ => None,
        };
        let lists = self.our_lists().await?;
        let crm: HashMap<String, String> =
            sqlx::query_as::<_, (String, String)>("SELECT email, marketing_consent FROM contacts WHERE trim(email) <> ''")
                .fetch_all(self.pool)
                .await?
                .into_iter()
                .map(|(email, status)| (address_key(&email), status))
                .collect();
        let mut blocks: HashSet<String> =
            sqlx::query_scalar("SELECT email_key FROM brevo_blocks").fetch_all(self.pool).await?.into_iter().collect();
        let mut still_blocked = HashSet::new();
        let mut offset = 0;
        loop {
            self.renew().await?;
            let page = self.client.contacts(since, offset).await?;
            let got = page.contacts.len();
            for remote in page.contacts {
                let Some(key) = remote.email.as_deref().map(address_key).filter(|k| !k.is_empty()) else { continue };
                // Everyone else in that account is none of our business.
                let Some(status) = crm.get(&key) else { continue };
                if remote.blocked(&lists) {
                    if blocks.insert(key.clone()) {
                        self.take_over_block(&key).await?;
                    }
                    still_blocked.insert(key);
                    continue;
                }
                if blocks.remove(&key) {
                    sqlx::query("DELETE FROM brevo_blocks WHERE email_key = ?").bind(&key).execute(self.pool).await?;
                }
                // Unsubscribed in the CRM but on the list, whoever put
                // them there: remember them, `remove` takes them off.
                if let Some(list) = self.state.list_id.filter(|l| self.state.confirmed && remote.list_ids.contains(l)) {
                    if status == CONSENT_UNSUBSCRIBED {
                        self.remember(&key, list, Some(remote.id)).await?;
                    }
                }
            }
            offset += got;
            if got == 0 || offset >= page.count {
                break;
            }
        }
        if since.is_none() {
            // Blocks Brevo no longer has: the contact was deleted there.
            for key in blocks.difference(&still_blocked) {
                sqlx::query("DELETE FROM brevo_blocks WHERE email_key = ?").bind(key).execute(self.pool).await?;
            }
        }
        // Blocks of people who left the CRM: should the address come back,
        // the block has to count again.
        sqlx::query(
            "DELETE FROM brevo_blocks WHERE NOT EXISTS (SELECT 1 FROM contacts c WHERE lower(trim(c.email)) = brevo_blocks.email_key)",
        )
        .execute(self.pool)
        .await?;
        sqlx::query(
            "UPDATE brevo_connection SET read_since = ?1, full_read_at = CASE WHEN ?2 THEN ?1 ELSE full_read_at END WHERE run_token = ?3",
        )
        .bind(started.strftime("%Y-%m-%dT%H:%M:%S.%3fZ").to_string())
        .bind(since.is_none())
        .bind(&self.token)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// Record a block in Brevo as an unsubscribe, once.
    async fn take_over_block(&mut self, key: &str) -> Result<(), Stop> {
        let mut tx = tiny_core::db::begin_write(self.pool).await?;
        let new = sqlx::query("INSERT INTO brevo_blocks (email_key) VALUES (?) ON CONFLICT DO NOTHING")
            .bind(key)
            .execute(&mut *tx)
            .await?
            .rows_affected()
            == 1;
        let contact: Option<i64> =
            sqlx::query_scalar("SELECT id FROM contacts WHERE lower(trim(email)) = ? AND marketing_consent <> ? ORDER BY id LIMIT 1")
                .bind(key)
                .bind(CONSENT_UNSUBSCRIBED)
                .fetch_optional(&mut *tx)
                .await?;
        let mut contacts = 0;
        if let (true, Some(id)) = (new, contact) {
            let change = SetConsent { status: CONSENT_UNSUBSCRIBED.to_string(), happened_on: None, source: "Brevo".to_string() };
            contacts = match consent::set_in(&mut tx, id, &change, &Author::named("Brevo"), Origin::Integration(BREVO)).await {
                Ok(n) => n,
                Err(ConsentError::Db(e)) => return Err(e.into()),
                Err(ConsentError::Invalid(e)) => unreachable!("an unsubscribe is always valid: {}", e.code),
            };
        }
        tx.commit().await?;
        if let (true, Some(contact_id)) = (contacts > 0, contact) {
            tracing::info!(target: "audit", log = "audit", event = "contact.consent_changed", contact_id, status = CONSENT_UNSUBSCRIBED, contacts, by = "brevo");
            self.report.unsubscribed += 1;
        }
        Ok(())
    }

    // ---- Writing ----

    /// Note, before calling Brevo, that this address may be on the list.
    async fn remember(&self, key: &str, list: i64, brevo_id: Option<i64>) -> Result<(), sqlx::Error> {
        sqlx::query("INSERT INTO brevo_contacts (email_key, list_id, brevo_id) VALUES (?, ?, ?) ON CONFLICT DO NOTHING")
            .bind(key)
            .bind(list)
            .bind(brevo_id)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    async fn rows(&self) -> Result<Vec<Sent>, sqlx::Error> {
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT email_key, brevo_id, list_id, fingerprint, attributes, failed_fingerprint,
                 retry_at IS NOT NULL AND retry_at > {NOW} AS waiting
             FROM brevo_contacts ORDER BY email_key"
        )))
        .fetch_all(self.pool)
        .await
    }

    async fn refuse(&mut self, key: &str, fingerprint: &str, message: &str, in_a_row: &mut usize) -> Result<(), Stop> {
        self.report.refused += 1;
        *in_a_row += 1;
        if *in_a_row >= REFUSALS_IN_A_ROW {
            return Err(Stop::TooManyRefusals(message.to_string()));
        }
        sqlx::query(
            "UPDATE brevo_contacts SET error = ?, failed_fingerprint = ?, retry_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '+1 day')
             WHERE email_key = ?",
        )
        .bind(message)
        .bind(fingerprint)
        .bind(key)
        .execute(self.pool)
        .await?;
        Ok(())
    }

    /// Take everyone off the list who should no longer be on it.
    async fn remove(&mut self, recipients: &[Recipient]) -> Result<(), Stop> {
        let wanted: HashSet<String> = recipients.iter().map(|r| address_key(&r.email)).collect();
        let mut in_a_row = 0;
        for row in self.rows().await? {
            if wanted.contains(&row.email_key) || (row.waiting && row.failed_fingerprint == "remove") {
                continue;
            }
            self.renew().await?;
            let remote = match row.brevo_id {
                Some(id) => self.client.contact_by_id(id).await?,
                None => self.client.contact_by_email(&row.email_key).await?,
            };
            let lists: BTreeSet<i64> = [Some(row.list_id), self.state.list_id].into_iter().flatten().collect();
            match self.take_off(remote, &lists).await {
                Ok(()) => {
                    sqlx::query("DELETE FROM brevo_contacts WHERE email_key = ?").bind(&row.email_key).execute(self.pool).await?;
                    self.report.removed += 1;
                    in_a_row = 0;
                }
                Err(ApiError::Refused(_, message)) => self.refuse(&row.email_key, "remove", &message, &mut in_a_row).await?,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }

    async fn take_off(&self, remote: Option<Remote>, lists: &BTreeSet<i64>) -> Result<(), ApiError> {
        let Some(remote) = remote else { return Ok(()) };
        let on: Vec<i64> = lists.iter().copied().filter(|l| remote.list_ids.contains(l)).collect();
        if on.is_empty() {
            return Ok(());
        }
        match self.client.update(remote.id, &BTreeMap::new(), &[], &on).await {
            Err(ApiError::NotFound) => Ok(()),
            r => r,
        }
    }

    async fn write(&mut self, list: i64, fields: &super::Mapping, recipients: &[Recipient]) -> Result<(), Stop> {
        let rows: HashMap<String, Sent> = self.rows().await?.into_iter().map(|r| (r.email_key.clone(), r)).collect();
        let mut due = Vec::new();
        for r in recipients {
            let (key, print) = (address_key(&r.email), fingerprint(r));
            let row = rows.get(&key);
            let current = row.is_some_and(|s| s.fingerprint == print && s.list_id == list);
            let waiting = row.is_some_and(|s| s.waiting && s.failed_fingerprint == print);
            if !current && !waiting {
                due.push((r, key, print, row));
            }
        }
        if due.is_empty() {
            return Ok(());
        }
        // Brevo ignores or refuses attributes it doesn't have.
        let known = self.client.text_attributes().await?;
        if let Some(gone) = fields.values().find(|a| !known.contains(a)) {
            return Err(Stop::AttributeGone(gone.clone()));
        }
        if due.len() > WRITES_PER_RUN {
            due.truncate(WRITES_PER_RUN);
            self.report.more = true;
        }
        let mut in_a_row = 0;
        for (r, key, print, row) in due {
            self.renew().await?;
            // The selection is from the start of the run; a consent can
            // have been withdrawn since.
            let agreed: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE lower(trim(email)) = ? AND marketing_consent = ?)")
                    .bind(&key)
                    .bind(CONSENT_AGREED)
                    .fetch_one(self.pool)
                    .await?;
            if !agreed {
                continue;
            }
            match self.write_one(list, r, &key, &print, row).await {
                Ok(()) => in_a_row = 0,
                Err(Stop::Api(ApiError::Refused(_, message))) => self.refuse(&key, &print, &message, &mut in_a_row).await?,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    async fn write_one(&mut self, list: i64, r: &Recipient, key: &str, print: &str, row: Option<&Sent>) -> Result<(), Stop> {
        let remote = self.client.contact_by_email(key).await?;
        let mut lists = HashSet::from([list]);
        lists.extend(row.map(|s| s.list_id));
        if remote.as_ref().is_some_and(|c| c.blocked(&lists)) {
            return self.take_over_block(key).await;
        }
        self.remember(key, list, None).await?;
        let mut attributes = r.attributes.clone();
        // A value the CRM sent earlier and no longer has is emptied. What
        // it never sent is left as it is in Brevo.
        for old in row.iter().flat_map(|s| s.attributes.split(',')).filter(|a| !a.is_empty()) {
            attributes.entry(old.to_string()).or_default();
        }
        let old_list = row.map(|s| s.list_id).filter(|l| *l != list);
        let id = match remote {
            Some(c) => {
                let unlink: Vec<i64> = old_list.into_iter().filter(|l| c.list_ids.contains(l)).collect();
                self.client.update(c.id, &attributes, &[list], &unlink).await?;
                c.id
            }
            None => self.client.create(key, &attributes, list).await?,
        };
        // Someone changed the address in Brevo: the contact written
        // earlier is another one now and still on the list.
        if let Some(before) = row.and_then(|s| s.brevo_id).filter(|b| *b != id) {
            let stale = self.client.contact_by_id(before).await?;
            self.take_off(stale, &lists.iter().copied().collect()).await?;
        }
        // Only while the run is ours: otherwise the next one repeats it.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE brevo_contacts SET brevo_id = ?, list_id = ?, fingerprint = ?, attributes = ?, sent_at = {NOW},
                 error = '', failed_fingerprint = '', retry_at = NULL
             WHERE email_key = ? AND EXISTS (SELECT 1 FROM brevo_connection WHERE run_token = ?)"
        )))
        .bind(id)
        .bind(list)
        .bind(print)
        .bind(r.attributes.keys().cloned().collect::<Vec<_>>().join(","))
        .bind(key)
        .bind(&self.token)
        .execute(self.pool)
        .await?;
        self.report.written += 1;
        Ok(())
    }
}

/// Run the sync in the background: a look every minute whether a run is
/// due, and at once when asked to.
pub fn spawn_worker(pool: SqlitePool, module: Brevo) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if !tiny_core::features::job_may_run("crm").await {
                tokio::time::sleep(Duration::from_secs(60)).await;
                continue;
            }
            // In a task of its own: a panic must not end the worker.
            let (p, s) = (pool.clone(), module.clone());
            let more = match tokio::spawn(async move { run_due(&p, &s).await }).await {
                Ok(Ok(report)) => report.is_some_and(|r| r.more),
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, "Brevo sync round failed");
                    false
                }
                Err(e) => {
                    tracing::error!(error = %e, "Brevo sync round panicked");
                    false
                }
            };
            let wait = if more { Duration::from_secs(1) } else { Duration::from_secs(60) };
            tokio::select! {
                _ = module.wake.notified() => {}
                _ = tokio::time::sleep(wait) => {}
            }
        }
    })
}

// ---- Status ----

/// How the sync stands, for the setup page and tiny-auth's overview.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Status {
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub failures: i64,
    pub problem: String,
    pub problem_detail: String,
    pub paused: bool,
    pub running: bool,
    /// Addresses on the list, put there by the CRM.
    pub on_list: i64,
}

impl Status {
    pub fn needs_attention(&self) -> bool {
        self.paused || self.failures >= FAILURES_FOR_ATTENTION
    }
}

pub async fn status(pool: &SqlitePool) -> Result<Option<Status>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT last_run_at, next_run_at, failures, problem, problem_detail, paused,
             run_until IS NOT NULL AND run_until > {NOW} AS running,
             (SELECT COUNT(*) FROM brevo_contacts WHERE fingerprint <> '') AS on_list
         FROM brevo_connection WHERE api_key_enc <> ''"
    )))
    .fetch_optional(pool)
    .await
}

/// `(address, Brevo's reason)` of those Brevo refused.
pub async fn refused(pool: &SqlitePool) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT email_key, error FROM brevo_contacts WHERE error <> '' ORDER BY email_key").fetch_all(pool).await
}
