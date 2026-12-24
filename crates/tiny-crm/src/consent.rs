//! Marketing consent of contacts (plan integrations.md, step 2; G2, G6,
//! G7, G8). The status sits on the contact; every change is one row in
//! `contact_consent_events` that is never edited.
//!
//! Rules:
//! - Consent is for an email address: a change goes to every contact
//!   with the same address, and a contact that gets an address later
//!   takes over what is recorded there (triggers in migration 0012).
//! - An unsubscribe stays until a person records a new consent with its
//!   source. It never becomes `unknown` again, and neither another app
//!   nor an import can undo it.

use sqlx::{SqliteConnection, SqlitePool};
use tiny_auth_client::Caller;
use tiny_crm_api::{ConsentEvent, SetConsent, ValidationError, CONSENT_AGREED, CONSENT_UNKNOWN, CONSENT_UNSUBSCRIBED};

use crate::mail::outbox::Author;

/// Who or what records the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A person, on the web or over REST.
    Person,
    /// Another app (stack secret).
    App,
    /// The CSV import.
    Import,
    /// An integration, by its id (unsubscribed over there).
    Integration(&'static str),
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Person | Origin::App => "manual",
            Origin::Import => "import",
            Origin::Integration(id) => id,
        }
    }
}

#[derive(Debug)]
pub enum ConsentError {
    Invalid(ValidationError),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for ConsentError {
    fn from(e: sqlx::Error) -> Self {
        ConsentError::Db(e)
    }
}

impl From<ValidationError> for ConsentError {
    fn from(e: ValidationError) -> Self {
        ConsentError::Invalid(e)
    }
}

/// Today in the org's time zone.
pub fn today() -> jiff::civil::Date {
    tiny_core::fmt::tz().to_datetime(jiff::Timestamp::now()).date()
}

/// The input checked and tidied: trimmed source, a real date that is not
/// in the future (`None` when empty).
pub fn checked(input: &SetConsent) -> Result<SetConsent, ValidationError> {
    input.validate()?;
    let happened_on = match input.happened_on.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        None => None,
        Some(d) => {
            let date = (d.len() == 10).then(|| d.parse::<jiff::civil::Date>().ok()).flatten();
            let date = date.ok_or_else(|| ValidationError::new("consent-date-invalid").arg("value", d))?;
            if date > today() {
                return Err(ValidationError::new("consent-date-future"));
            }
            Some(date.to_string())
        }
    };
    Ok(SetConsent { status: input.status.clone(), happened_on, source: input.source.trim().to_string() })
}

/// Record a change for a contact and everyone with the same address.
/// `sqlx::Error::RowNotFound` when the contact doesn't exist. Returns
/// how many contacts it reached.
pub async fn set(pool: &SqlitePool, contact_id: i64, input: &SetConsent, by: &Author, origin: Origin) -> Result<usize, ConsentError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let n = set_in(&mut tx, contact_id, input, by, origin).await?;
    tx.commit().await?;
    Ok(n)
}

/// [`set`] inside the caller's transaction.
pub async fn set_in(
    tx: &mut SqliteConnection,
    contact_id: i64,
    input: &SetConsent,
    by: &Author,
    origin: Origin,
) -> Result<usize, ConsentError> {
    let input = checked(input)?;
    // A write first: it takes the write lock, so the status read next
    // can't change before the new one is stored.
    if sqlx::query("UPDATE contacts SET marketing_consent = marketing_consent WHERE id = ?")
        .bind(contact_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Err(sqlx::Error::RowNotFound.into());
    }
    let reached: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT c.id, c.email, c.marketing_consent FROM contacts c, contacts own
         WHERE own.id = ?1 AND (c.id = own.id OR (trim(own.email) <> '' AND lower(trim(c.email)) = lower(trim(own.email))))
         ORDER BY c.id",
    )
    .bind(contact_id)
    .fetch_all(&mut *tx)
    .await?;
    if input.status == CONSENT_AGREED && reached.iter().any(|(id, email, _)| *id == contact_id && email.trim().is_empty()) {
        return Err(ValidationError::new("consent-email-required").into());
    }
    if reached.iter().any(|(_, _, status)| status == CONSENT_UNSUBSCRIBED) {
        if input.status == CONSENT_UNKNOWN {
            return Err(ValidationError::new("consent-unsubscribe-stays").into());
        }
        if input.status == CONSENT_AGREED && origin != Origin::Person {
            return Err(ValidationError::new("consent-person-required").into());
        }
    }
    let mut changed = 0;
    for (id, email, status) in &reached {
        // Recording the same status again adds newer proof to the
        // contact itself; the others only follow a change.
        if *status == input.status && (*id != contact_id || input.status == CONSENT_UNKNOWN) {
            continue;
        }
        sqlx::query("UPDATE contacts SET marketing_consent = ? WHERE id = ?").bind(&input.status).bind(id).execute(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO contact_consent_events (contact_id, status, happened_on, source, email, actor_user_id, actor_label, origin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(id)
        .bind(&input.status)
        .bind(&input.happened_on)
        .bind(&input.source)
        .bind(email.trim())
        .bind(by.user_id)
        .bind(&by.label)
        .bind(origin.as_str())
        .execute(&mut *tx)
        .await?;
        changed += 1;
    }
    Ok(changed)
}

/// [`set`] for a request, with its audit event. Only a signed-in person
/// counts as one; the stack secret is another app.
pub async fn set_as(pool: &SqlitePool, contact_id: i64, input: &SetConsent, caller: &crate::CallerExt) -> Result<(), ConsentError> {
    let origin = match caller.as_ref().map(|c| &c.0) {
        Some(Caller::User(_) | Caller::AuthDisabled) => Origin::Person,
        _ => Origin::App,
    };
    let contacts = set(pool, contact_id, input, &crate::author(caller), origin).await?;
    if contacts > 0 {
        tracing::info!(target: "audit", log = "audit", event = "contact.consent_changed", contact_id, status = %input.status, contacts,
            by = %crate::caller_label(caller));
    }
    Ok(())
}

/// A contact's changes, newest first.
pub async fn history(pool: &SqlitePool, contact_id: i64) -> Result<Vec<ConsentEvent>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, contact_id, status, happened_on, source, email, actor_user_id, actor_label, origin, created_at
         FROM contact_consent_events WHERE contact_id = ? ORDER BY id DESC",
    )
    .bind(contact_id)
    .fetch_all(pool)
    .await
}
