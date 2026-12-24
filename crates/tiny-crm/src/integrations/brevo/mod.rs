//! Brevo setup (plan integrations.md, step 3): the account key, the list
//! contacts go to, which fields go along, and who would be sent. The
//! sending is in [`sync`].
//!
//! Rules:
//! - The key is stored sealed and never shown again.
//! - Only the email address and the fields an admin chose leave the CRM
//!   (G10). Notes, tickets and deals can't be chosen.
//! - A person confirms the preview (G3). Another account, list or field
//!   takes the confirmation back.

pub mod client;
pub mod sync;
mod web;

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use sqlx::SqlitePool;
use tiny_crm_api::{is_plausible_email, CONSENT_AGREED, CONSENT_UNSUBSCRIBED};

use crate::integrations::{BoxFuture, Health, Integration};
use crate::mail::MailSettings;
use crate::secrets::{self, SecretError, SecretKey};
use client::{Account, List};

/// The module and its configuration.
#[derive(Clone)]
pub struct Brevo {
    /// Brevo's REST API.
    url: String,
    /// Pause before each request of the sync.
    spacing: Duration,
    /// Wakes the sync when the setup is confirmed or a run asked for.
    wake: Arc<tokio::sync::Notify>,
    /// Seals the API key at rest.
    pub secret_key: Option<SecretKey>,
}

impl Brevo {
    /// In dev mode `TINY_BREVO_URL` points it at a stand-in.
    pub fn from_env(mail: &MailSettings) -> Self {
        let url = tiny_core::config::get("TINY_BREVO_URL").filter(|_| mail.dev);
        Self {
            url: url.unwrap_or_else(|| client::API_URL.to_string()),
            spacing: Duration::from_millis(120),
            wake: Arc::default(),
            secret_key: mail.secret_key.clone(),
        }
    }

    /// Against a stand-in, without pauses.
    pub fn for_tests(url: impl Into<String>, mail: &MailSettings) -> Self {
        Self { url: url.into(), spacing: Duration::ZERO, ..Self::from_env(mail) }
    }
}

impl Integration for Brevo {
    fn id(&self) -> &'static str {
        tiny_core::integrations::BREVO
    }

    fn link_keys(&self) -> (&'static str, &'static str) {
        ("brevo-title", "settings-brevo-help")
    }

    fn routes(&self) -> axum::Router<crate::AppState> {
        web::routes(self.clone())
    }

    fn health<'a>(&'a self, pool: &'a SqlitePool) -> BoxFuture<'a, Result<Health, sqlx::Error>> {
        Box::pin(async move {
            if sync::status(pool).await?.is_some_and(|s| s.needs_attention()) {
                return Ok(Health::NeedsAttention);
            }
            let confirmed = connection(pool).await?.is_some_and(|c| c.confirmed_at.is_some());
            Ok(if confirmed { Health::Working } else { Health::Incomplete })
        })
    }

    fn startup_check<'a>(&'a self, pool: &'a SqlitePool) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(startup_secret_guard(pool, self.secret_key.as_ref()))
    }

    fn spawn_worker(&self, pool: SqlitePool) {
        sync::spawn_worker(pool, self.clone());
    }
}

/// Where the key is stored ([`crate::secrets`]).
const KEY_SLOT: &str = "brevo:api_key";

/// The contact fields an admin can map, in the order the form lists
/// them. Also the CHECK in migration 0014.
pub const FIELDS: &[&str] = &["first_name", "last_name", "name", "company", "phone"];

/// Field → Brevo attribute.
pub type Mapping = BTreeMap<String, String>;

/// The stored connection, without its key.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Connection {
    pub account_id: String,
    pub account_name: String,
    pub account_email: String,
    pub list_id: Option<i64>,
    pub list_name: String,
    pub revision: i64,
    pub confirmed_at: Option<String>,
    pub confirmed_by: String,
}

/// The connection, or `None` when there is none.
pub async fn connection(pool: &SqlitePool) -> Result<Option<Connection>, sqlx::Error> {
    sqlx::query_as(
        "SELECT account_id, account_name, account_email, list_id, list_name, revision, confirmed_at, confirmed_by
         FROM brevo_connection WHERE api_key_enc <> ''",
    )
    .fetch_optional(pool)
    .await
}

/// The stored key in clear, for calls to Brevo.
pub async fn api_key(pool: &SqlitePool, key: Option<&SecretKey>) -> Result<Result<String, SecretError>, sqlx::Error> {
    let sealed: Option<String> = sqlx::query_scalar("SELECT api_key_enc FROM brevo_connection").fetch_optional(pool).await?;
    Ok(secrets::open_opt(key, KEY_SLOT, &sealed.unwrap_or_default()))
}

/// Startup check, like the one for mailboxes: a stored key must open.
pub async fn startup_secret_guard(pool: &SqlitePool, key: Option<&SecretKey>) -> Result<(), String> {
    match api_key(pool, key).await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(SecretError::NoKey)) => {
            Err("a Brevo API key is stored but TINY_CRM_SECRET_KEY is not set; set the key it was saved with".to_string())
        }
        Ok(Err(e)) => Err(format!("Brevo API key: {e}")),
        Err(e) => Err(format!("checking the Brevo API key: {e}")),
    }
}

pub async fn mapping(pool: &SqlitePool) -> Result<Mapping, sqlx::Error> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT field, attribute FROM brevo_fields").fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

/// Store a key that Brevo accepted for `account`. Another account than
/// before drops the list, the fields and the confirmation: they belong
/// to the old one.
pub async fn connect(pool: &SqlitePool, sealed_key: &str, account: &Account) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("INSERT INTO brevo_connection (id) VALUES (1) ON CONFLICT(id) DO NOTHING").execute(&mut *tx).await?;
    let before: String = sqlx::query_scalar("SELECT account_id FROM brevo_connection WHERE id = 1").fetch_one(&mut *tx).await?;
    if before != account.id {
        clear(&mut tx).await?;
    }
    restart(&mut tx).await?;
    sqlx::query("UPDATE brevo_connection SET api_key_enc = ?, account_id = ?, account_name = ?, account_email = ? WHERE id = 1")
        .bind(sealed_key)
        .bind(&account.id)
        .bind(&account.name)
        .bind(&account.email)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// Seal a key for [`connect`].
pub fn seal_key(key: Option<&SecretKey>, plain: &str) -> Result<String, SecretError> {
    secrets::seal_opt(key, KEY_SLOT, plain)
}

/// The setup changed: end a run in progress, forget the last problem and
/// let the next run start at once.
async fn restart(tx: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE brevo_connection SET run_token = NULL, run_until = NULL, next_run_at = NULL, failures = 0, problem = '',
             problem_detail = '', paused = 0",
    )
    .execute(tx)
    .await?;
    Ok(())
}

async fn clear(tx: &mut sqlx::SqliteConnection) -> Result<(), sqlx::Error> {
    for table in ["brevo_fields", "brevo_contacts", "brevo_blocks"] {
        sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}"))).execute(&mut *tx).await?;
    }
    restart(tx).await?;
    sqlx::query(
        "UPDATE brevo_connection SET api_key_enc = '', account_id = '', account_name = '', account_email = '',
             list_id = NULL, list_name = '', confirmed_at = NULL, confirmed_by = '', revision = revision + 1,
             read_since = NULL, full_read_at = NULL, last_run_at = NULL",
    )
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Forget the key and the setup. Contacts already in Brevo stay there.
pub async fn disconnect(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    clear(&mut tx).await?;
    tx.commit().await
}

/// Store the list and the fields chosen for `revision`. `false`: the
/// setup has changed since, nothing is stored. A real change takes the
/// confirmation back.
pub async fn choose(pool: &SqlitePool, revision: i64, list: &List, fields: &Mapping) -> Result<bool, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current: Option<Option<i64>> = sqlx::query_scalar("SELECT list_id FROM brevo_connection WHERE api_key_enc <> '' AND revision = ?")
        .bind(revision)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(list_id) = current else {
        return Ok(false);
    };
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT field, attribute FROM brevo_fields").fetch_all(&mut *tx).await?;
    let same = list_id == Some(list.id) && rows.into_iter().collect::<Mapping>() == *fields;
    sqlx::query("UPDATE brevo_connection SET list_name = ?").bind(&list.name).execute(&mut *tx).await?;
    if !same {
        restart(&mut tx).await?;
        // Read everything again: who unsubscribed from the new list
        // earlier isn't among the latest changes.
        sqlx::query("UPDATE brevo_connection SET full_read_at = NULL").execute(&mut *tx).await?;
        sqlx::query("UPDATE brevo_connection SET list_id = ?, confirmed_at = NULL, confirmed_by = '', revision = revision + 1")
            .bind(list.id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM brevo_fields").execute(&mut *tx).await?;
        for (field, attribute) in fields {
            sqlx::query("INSERT INTO brevo_fields (field, attribute) VALUES (?, ?)").bind(field).bind(attribute).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(true)
}

/// A person confirmed the preview of `revision`. `false`: the setup has
/// changed since (or was confirmed already).
pub async fn confirm(pool: &SqlitePool, revision: i64, by: &str) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE brevo_connection SET confirmed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), confirmed_by = ?,
             run_token = NULL, run_until = NULL, next_run_at = NULL
         WHERE api_key_enc <> '' AND list_id IS NOT NULL AND revision = ? AND confirmed_at IS NULL",
    )
    .bind(by)
    .bind(revision)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

// ---- Who would be sent ----

/// Why a contact doesn't go to Brevo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Skip {
    /// Nobody recorded a consent.
    NoConsent,
    Unsubscribed,
    NoEmail,
    InvalidEmail,
    /// An older contact with the same address goes.
    SameAddress,
    /// Agreed (again) in the CRM, but still unsubscribed or blocked in
    /// Brevo. Only someone in Brevo can lift that.
    BlockedInBrevo,
}

impl Skip {
    pub const ALL: &'static [Skip] =
        &[Skip::NoConsent, Skip::Unsubscribed, Skip::NoEmail, Skip::InvalidEmail, Skip::SameAddress, Skip::BlockedInBrevo];

    pub fn as_str(self) -> &'static str {
        match self {
            Skip::NoConsent => "no-consent",
            Skip::Unsubscribed => "unsubscribed",
            Skip::NoEmail => "no-email",
            Skip::InvalidEmail => "invalid-email",
            Skip::SameAddress => "same-address",
            Skip::BlockedInBrevo => "blocked-in-brevo",
        }
    }
}

/// What of a contact may leave the CRM at all.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Candidate {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub company: String,
    pub marketing_consent: String,
}

/// One person as Brevo would get them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    pub contact_id: i64,
    pub email: String,
    /// Attribute → value; empty values are left out.
    pub attributes: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub recipients: Vec<Recipient>,
    pub skipped: Vec<(Skip, Candidate)>,
}

impl Candidate {
    fn value(&self, field: &str) -> String {
        let name = self.name.split_whitespace().collect::<Vec<_>>();
        match field {
            "name" => name.join(" "),
            // The CRM has one name field: its first word, and the rest.
            "first_name" => name.first().map(|s| s.to_string()).unwrap_or_default(),
            "last_name" => name.get(1..).unwrap_or_default().join(" "),
            "company" => self.company.trim().to_string(),
            "phone" => self.phone.trim().to_string(),
            _ => String::new(),
        }
    }
}

/// An address as Brevo's and the CRM's contacts are matched: like
/// `lower(trim(email))` in SQLite.
pub fn address_key(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

/// Sort contacts (oldest first) into who goes and who doesn't, and why.
/// `blocked`: addresses (as [`address_key`]) that are blocked in Brevo.
pub fn select(contacts: Vec<Candidate>, fields: &Mapping, blocked: &HashSet<String>) -> Selection {
    let mut out = Selection::default();
    let mut seen = HashSet::new();
    for c in contacts {
        let email = c.email.trim().to_string();
        let skip = if email.is_empty() {
            Some(Skip::NoEmail)
        } else if c.marketing_consent == CONSENT_UNSUBSCRIBED {
            Some(Skip::Unsubscribed)
        } else if c.marketing_consent != CONSENT_AGREED {
            Some(Skip::NoConsent)
        } else if !is_plausible_email(&email) {
            Some(Skip::InvalidEmail)
        } else if !seen.insert(address_key(&email)) {
            Some(Skip::SameAddress)
        } else if blocked.contains(&address_key(&email)) {
            Some(Skip::BlockedInBrevo)
        } else {
            None
        };
        match skip {
            Some(reason) => out.skipped.push((reason, c)),
            None => {
                let attributes =
                    fields.iter().map(|(field, attribute)| (attribute.clone(), c.value(field))).filter(|(_, v)| !v.is_empty()).collect();
                out.recipients.push(Recipient { contact_id: c.id, email, attributes });
            }
        }
    }
    out
}

/// [`select`] over every contact.
pub async fn selection(pool: &SqlitePool, fields: &Mapping) -> Result<Selection, sqlx::Error> {
    let contacts = sqlx::query_as(
        "SELECT c.id, c.name, c.email, c.phone, COALESCE(co.name, '') AS company, c.marketing_consent
         FROM contacts c LEFT JOIN companies co ON co.id = c.company_id ORDER BY c.id",
    )
    .fetch_all(pool)
    .await?;
    let blocked = sqlx::query_scalar("SELECT email_key FROM brevo_blocks").fetch_all(pool).await?.into_iter().collect();
    Ok(select(contacts, fields, &blocked))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i64, name: &str, email: &str, consent: &str) -> Candidate {
        Candidate {
            id,
            name: name.into(),
            email: email.into(),
            phone: " ".into(),
            company: "Verein".into(),
            marketing_consent: consent.into(),
        }
    }

    #[test]
    fn only_agreed_and_each_address_once() {
        let fields: Mapping = [("first_name", "VORNAME"), ("last_name", "NACHNAME"), ("phone", "TELEFON")]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .into();
        let s = select(
            vec![
                c(1, "Ada  van der Berg", " Ada@x.test ", "agreed"),
                c(2, "Ada again", "ada@X.test", "agreed"),
                c(3, "Bob", "bob@x.test", "unknown"),
                c(4, "Cem", "cem@x.test", "unsubscribed"),
                c(5, "Dana", "", "unknown"),
                c(6, "Eva", "eva at x", "agreed"),
                c(7, "Finn", "finn@x.test", "agreed"),
                c(8, "Gül", "Guel@x.test", "agreed"),
            ],
            &fields,
            &HashSet::from(["guel@x.test".to_string()]),
        );
        assert_eq!(s.recipients.iter().map(|r| r.contact_id).collect::<Vec<_>>(), [1, 7]);
        assert_eq!(s.recipients[0].email, "Ada@x.test");
        // Only mapped fields, and no empty ones: the company isn't
        // mapped, the phone is blank.
        assert_eq!(
            s.recipients[0].attributes,
            [("NACHNAME", "van der Berg"), ("VORNAME", "Ada")].map(|(a, b)| (a.to_string(), b.to_string())).into()
        );
        assert_eq!(s.recipients[1].attributes.len(), 1, "one word is a first name");
        assert_eq!(
            s.skipped.iter().map(|(r, c)| (c.id, *r)).collect::<Vec<_>>(),
            [
                (2, Skip::SameAddress),
                (3, Skip::NoConsent),
                (4, Skip::Unsubscribed),
                (5, Skip::NoEmail),
                (6, Skip::InvalidEmail),
                (8, Skip::BlockedInBrevo)
            ]
        );
    }
}
