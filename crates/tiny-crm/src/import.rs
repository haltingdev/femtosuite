//! Contact import from CSV (backlog "Contact import", before launch).
//!
//! The first rival is "Excel and mail", so the file is whatever Excel,
//! Outlook or Google Contacts export: comma, semicolon or tab separated,
//! UTF-8 (with or without BOM), UTF-16 ("Unicode text") or Windows-1252.
//! The steps:
//!
//! 1. [`decode`] the bytes and [`detect_delimiter`], then [`parse`]
//!    (`tiny_core::csv`, shared with the bank import);
//! 2. [`guess_mapping`] of columns to fields, which the person adjusts;
//! 3. [`plan`]: what each row becomes (new contact, company only, or
//!    skipped and why), matching duplicates by email against the CRM
//!    and earlier rows, and companies by name;
//! 4. [`apply`] the plan in one transaction.
//!
//! Marketing consent (plan integrations.md, G7) is never assumed: a
//! person maps a column to it or says that the whole file agreed, with a
//! source. The one change an import makes to contacts already in the CRM
//! is an unsubscribe; it never undoes one.
//!
//! The web steps re-send the decoded text between pages, so nothing is
//! kept on the server until the import runs. Planning is repeatable:
//! importing the same file twice skips every row the second time.

use std::collections::{HashMap, HashSet};

use sqlx::SqlitePool;
use tiny_crm_api::{normalize_tags, CreateContact, SetConsent, ValidationError, CONSENT_AGREED, CONSENT_UNKNOWN, CONSENT_UNSUBSCRIBED};

pub use tiny_core::csv::{decode, delimiter_from_key, delimiter_key, detect_delimiter, parse, Table, DELIMITERS};

use crate::consent::{self, ConsentError, Origin};
use crate::db::{self, TagScope};
use crate::mail::outbox::Author;

/// Largest file accepted, in bytes (about 20,000 contacts).
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
/// Most data rows in one import.
pub const MAX_ROWS: usize = 10_000;

/// What a column becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Ignore,
    Name,
    FirstName,
    LastName,
    Email,
    Phone,
    Company,
    Notes,
    Tags,
    /// Marketing consent. Never guessed: a person has to choose it.
    Consent,
}

impl Field {
    pub const ALL: [Field; 10] = [
        Field::Ignore,
        Field::Name,
        Field::FirstName,
        Field::LastName,
        Field::Email,
        Field::Phone,
        Field::Company,
        Field::Notes,
        Field::Tags,
        Field::Consent,
    ];

    /// The form value and the suffix of its label key (`import-field-…`).
    pub fn key(self) -> &'static str {
        match self {
            Field::Ignore => "ignore",
            Field::Name => "name",
            Field::FirstName => "first_name",
            Field::LastName => "last_name",
            Field::Email => "email",
            Field::Phone => "phone",
            Field::Company => "company",
            Field::Notes => "notes",
            Field::Tags => "tags",
            Field::Consent => "consent",
        }
    }

    pub fn parse(s: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|f| f.key() == s)
    }
}

/// A first guess from the header names (English and German, and what
/// Outlook and Google Contacts call them). Each field goes to the first
/// column that matches; the rest are ignored.
pub fn guess_mapping(headers: &[String]) -> Vec<Field> {
    let mut taken: Vec<Field> = Vec::new();
    headers
        .iter()
        .map(|h| {
            let f = guess_field(h);
            if f == Field::Ignore || taken.contains(&f) {
                Field::Ignore
            } else {
                taken.push(f);
                f
            }
        })
        .collect()
}

fn guess_field(header: &str) -> Field {
    let h: String = header.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match h.as_str() {
        "name" | "fullname" | "displayname" | "contact" | "contactname" | "kontakt" | "ansprechpartner" | "anzeigename" => Field::Name,
        "firstname" | "givenname" | "vorname" => Field::FirstName,
        "lastname" | "surname" | "familyname" | "nachname" | "familienname" => Field::LastName,
        "notes" | "note" | "notiz" | "notizen" | "bemerkung" | "bemerkungen" | "kommentar" | "comment" | "comments" => Field::Notes,
        "tags" | "tag" | "labels" | "schlagwörter" | "schlagworte" | "categories" | "kategorien" => Field::Tags,
        _ if h.starts_with("email") || h == "mail" || h.starts_with("emailadresse") => Field::Email,
        _ if h.starts_with("phone") || h.starts_with("telefon") || h.starts_with("mobil") || h == "tel" || h == "handy" => Field::Phone,
        _ if h.starts_with("company")
            || h.starts_with("firma")
            || h.contains("organization")
            || h.contains("organisation")
            || h == "unternehmen" =>
        {
            Field::Company
        }
        _ => Field::Ignore,
    }
}

/// Whether a mapping can import: some column gives the name, and no
/// field (but Ignore) comes from two columns.
pub fn check_mapping(mapping: &[Field]) -> Result<(), ValidationError> {
    for f in Field::ALL.into_iter().filter(|f| *f != Field::Ignore) {
        if mapping.iter().filter(|m| **m == f).count() > 1 {
            return Err(ValidationError::new("import-field-twice").arg("field", f.key()));
        }
    }
    let has = |f| mapping.contains(&f);
    if !(has(Field::Name) || has(Field::FirstName) || has(Field::LastName) || has(Field::Company)) {
        return Err(ValidationError::new("import-name-unmapped"));
    }
    Ok(())
}

/// What the person said about marketing consent for the whole file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConsentChoice {
    /// Everyone in the file agreed (instead of a consent column).
    pub all_agreed: bool,
    /// Where they agreed; the proof for every row marked as agreed.
    pub source: String,
    /// The day they agreed, empty = not known.
    pub happened_on: String,
}

impl ConsentChoice {
    fn change(&self, status: &str) -> SetConsent {
        // The date is the day of the consent, not of an unsubscribe.
        let happened_on = (status == CONSENT_AGREED).then(|| self.happened_on.clone());
        SetConsent { status: status.to_string(), happened_on, source: self.source.clone() }
    }

    /// Whether the plan can be written with this choice.
    pub fn check(&self, mapping: &[Field], plan: &Plan) -> Result<(), ValidationError> {
        if self.all_agreed && mapping.contains(&Field::Consent) {
            return Err(ValidationError::new("import-consent-both"));
        }
        let (agreed, unsubscribed) = plan.consents();
        for (n, status) in [(agreed, CONSENT_AGREED), (unsubscribed + plan.unsubscribe.len(), CONSENT_UNSUBSCRIBED)] {
            if n > 0 {
                consent::checked(&self.change(status))?;
            }
        }
        Ok(())
    }
}

/// A cell of the consent column: a status, or `None` when it can't be
/// read. A plain "no" is not an unsubscribe, just no consent.
fn read_consent(cell: &str) -> Option<&'static str> {
    let c: String = cell.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    match c.as_str() {
        "agreed" | "yes" | "y" | "true" | "1" | "x" | "subscribed" | "optin" | "optedin" | "ja" | "j" | "wahr" | "zugestimmt"
        | "eingewilligt" | "angemeldet" | "abonniert" => Some(CONSENT_AGREED),
        "unsubscribed" | "optout" | "optedout" | "blocklisted" | "blacklisted" | "abgemeldet" | "ausgetragen" | "widerrufen"
        | "widersprochen" => Some(CONSENT_UNSUBSCRIBED),
        "" | "unknown" | "no" | "n" | "false" | "0" | "nein" | "falsch" | "unbekannt" => Some(CONSENT_UNKNOWN),
        _ => None,
    }
}

/// Why a row is not imported.
#[derive(Debug, Clone, PartialEq)]
pub enum Skip {
    /// Neither a name nor a company.
    NoName,
    /// A contact field failed validation (bad email, bad tags).
    Invalid(ValidationError),
    /// A contact with this email is already in the CRM.
    Exists { email: String, contact_id: i64, name: String },
    /// An earlier row of the file has this email.
    Repeated { email: String, row: usize },
}

/// What a row becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Contact,
    /// A row with a company but no person: only the company is created
    /// (or found).
    CompanyOnly,
    Skipped(Skip),
}

/// One row as it will be imported.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedRow {
    pub row: usize,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub company: String,
    pub notes: String,
    pub tags: Vec<String>,
    /// Marketing consent of the new contact.
    pub consent: &'static str,
    pub outcome: Outcome,
}

/// The whole import, before anything is written.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub rows: Vec<PlannedRow>,
    /// Companies the import creates, in first-seen order (the rest of
    /// the company names match existing companies).
    pub new_companies: Vec<String>,
    /// Contacts already in the CRM that the file says unsubscribed.
    pub unsubscribe: Vec<i64>,
    /// Values of the consent column that can't be read (the first few
    /// different ones); their rows stay unknown.
    pub unread_consent: Vec<String>,
}

/// Unreadable consent values listed at most.
const UNREAD_LISTED: usize = 5;

impl Plan {
    /// New contacts marked as agreed and as unsubscribed.
    pub fn consents(&self) -> (usize, usize) {
        let count = |status| self.rows.iter().filter(|r| r.outcome == Outcome::Contact && r.consent == status).count();
        (count(CONSENT_AGREED), count(CONSENT_UNSUBSCRIBED))
    }

    pub fn contacts(&self) -> usize {
        self.rows.iter().filter(|r| r.outcome == Outcome::Contact).count()
    }

    pub fn skipped(&self) -> impl Iterator<Item = &PlannedRow> {
        self.rows.iter().filter(|r| matches!(r.outcome, Outcome::Skipped(_)))
    }
}

/// The key companies are matched by: trimmed, spaces collapsed, lowercase.
fn company_key(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// Work out what every row becomes, reading the CRM for duplicates.
pub async fn plan(pool: &SqlitePool, table: &Table, mapping: &[Field], choice: &ConsentChoice) -> Result<Plan, sqlx::Error> {
    let mut unread_consent: Vec<String> = Vec::new();
    let cell = |row: &[String], f: Field| -> String {
        mapping
            .iter()
            .position(|m| *m == f)
            .and_then(|i| row.get(i))
            .map(|c| c.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    let mut rows: Vec<PlannedRow> = table
        .rows
        .iter()
        .map(|(n, r)| {
            let mut name = cell(r, Field::Name);
            if name.is_empty() {
                name = [cell(r, Field::FirstName), cell(r, Field::LastName)]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            let notes_idx = mapping.iter().position(|m| *m == Field::Notes);
            PlannedRow {
                row: *n,
                name,
                email: cell(r, Field::Email),
                phone: cell(r, Field::Phone),
                company: cell(r, Field::Company),
                // Notes keep their line breaks.
                notes: notes_idx.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default(),
                tags: Vec::new(),
                consent: if mapping.contains(&Field::Consent) {
                    let value = cell(r, Field::Consent);
                    read_consent(&value).unwrap_or_else(|| {
                        if unread_consent.len() < UNREAD_LISTED && !unread_consent.contains(&value) {
                            unread_consent.push(value);
                        }
                        CONSENT_UNKNOWN
                    })
                } else if choice.all_agreed {
                    CONSENT_AGREED
                } else {
                    CONSENT_UNKNOWN
                },
                outcome: Outcome::Contact,
            }
        })
        .collect();
    // Consent is for an address: none without one, and an unsubscribe on
    // any row counts for all rows with that address, skipped ones too.
    let unsubscribed: HashSet<String> =
        rows.iter().filter(|r| r.consent == CONSENT_UNSUBSCRIBED && !r.email.is_empty()).map(|r| r.email.to_lowercase()).collect();
    for r in &mut rows {
        if r.email.is_empty() {
            r.consent = CONSENT_UNKNOWN;
        } else if unsubscribed.contains(&r.email.to_lowercase()) {
            r.consent = CONSENT_UNSUBSCRIBED;
        }
    }
    let tag_idx = mapping.iter().position(|m| *m == Field::Tags);

    // Existing contacts by email, read in chunks.
    let mut emails: Vec<String> = rows.iter().map(|r| r.email.to_lowercase()).filter(|e| !e.is_empty()).collect();
    emails.sort();
    emails.dedup();
    let mut existing: HashMap<String, (i64, String)> = HashMap::new();
    let mut unsubscribe: Vec<i64> = Vec::new();
    for chunk in emails.chunks(500) {
        for c in db::find_contacts_by_emails(pool, chunk).await? {
            let key = c.email.trim().to_lowercase();
            if unsubscribed.contains(&key) && c.marketing_consent != CONSENT_UNSUBSCRIBED {
                unsubscribe.push(c.id);
            }
            existing.entry(key).or_insert((c.id, c.name));
        }
    }
    let mut known_companies: HashMap<String, ()> = sqlx::query_scalar::<_, String>("SELECT name FROM companies")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|n| (company_key(&n), ()))
        .collect();

    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut new_companies: Vec<String> = Vec::new();
    for (r, (_, raw)) in rows.iter_mut().zip(&table.rows) {
        let raw_tags = tag_idx.and_then(|i| raw.get(i)).map(String::as_str).unwrap_or("");
        let parts: Vec<String> = raw_tags.split([',', ';']).map(str::to_string).collect();
        let skip = if r.name.is_empty() && r.email.is_empty() && r.phone.is_empty() && !r.company.is_empty() {
            r.outcome = Outcome::CompanyOnly;
            None
        } else if r.name.is_empty() {
            Some(Skip::NoName)
        } else {
            let create = CreateContact {
                name: r.name.clone(),
                company_id: None,
                email: r.email.clone(),
                phone: r.phone.clone(),
                notes: r.notes.clone(),
            };
            match create.validate().and_then(|_| normalize_tags(&parts)) {
                Err(e) => Some(Skip::Invalid(e)),
                Ok(tags) => {
                    r.tags = tags;
                    let key = r.email.to_lowercase();
                    if key.is_empty() {
                        None
                    } else if let Some((id, name)) = existing.get(&key) {
                        Some(Skip::Exists { email: r.email.clone(), contact_id: *id, name: name.clone() })
                    } else if let Some(first) = seen.get(&key) {
                        Some(Skip::Repeated { email: r.email.clone(), row: *first })
                    } else {
                        seen.insert(key, r.row);
                        None
                    }
                }
            }
        };
        if let Some(s) = skip {
            r.outcome = Outcome::Skipped(s);
            continue;
        }
        let key = company_key(&r.company);
        if !key.is_empty() && known_companies.insert(key, ()).is_none() {
            new_companies.push(r.company.clone());
        }
    }
    Ok(Plan { rows, new_companies, unsubscribe, unread_consent })
}

/// What an import wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    pub contacts: usize,
    pub companies: usize,
    pub skipped: usize,
    /// New contacts marked as agreed and as unsubscribed.
    pub agreed: usize,
    pub unsubscribed: usize,
    /// Contacts that were in the CRM and are unsubscribed now.
    pub existing_unsubscribed: usize,
}

/// Record a consent from the file. Returns how many contacts changed: 0
/// when the rules refuse it (an unsubscribe recorded since the plan was
/// made stays).
async fn record_consent(tx: &mut sqlx::SqliteConnection, contact_id: i64, change: &SetConsent, by: &Author) -> Result<usize, sqlx::Error> {
    match consent::set_in(tx, contact_id, change, by, Origin::Import).await {
        Ok(n) => Ok(n),
        Err(ConsentError::Invalid(_)) | Err(ConsentError::Db(sqlx::Error::RowNotFound)) => Ok(0),
        Err(ConsentError::Db(e)) => Err(e),
    }
}

/// Write the plan in one transaction: the new companies, then the
/// contacts with their company, tags and consent, then unsubscribes of
/// existing contacts. Run [`plan`] and [`ConsentChoice::check`] right
/// before, so duplicates are checked against the current CRM.
pub async fn apply(pool: &SqlitePool, plan: &Plan, choice: &ConsentChoice, by: &Author) -> Result<Summary, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let mut companies: HashMap<String, i64> = sqlx::query_as::<_, (i64, String)>("SELECT id, name FROM companies ORDER BY id")
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .rev() // the oldest of equal names wins
        .map(|(id, n)| (company_key(&n), id))
        .collect();
    let mut summary = Summary::default();
    for name in &plan.new_companies {
        let key = company_key(name);
        if companies.contains_key(&key) {
            continue;
        }
        let id = sqlx::query("INSERT INTO companies (name) VALUES (?)").bind(name).execute(&mut *tx).await?.last_insert_rowid();
        companies.insert(key, id);
        summary.companies += 1;
    }
    let mut tag_ids: HashMap<String, i64> = HashMap::new();
    for r in &plan.rows {
        match r.outcome {
            Outcome::Contact => {}
            Outcome::CompanyOnly => continue,
            Outcome::Skipped(_) => {
                summary.skipped += 1;
                continue;
            }
        }
        let company_id = companies.get(&company_key(&r.company)).copied();
        let id = sqlx::query("INSERT INTO contacts (company_id, name, email, phone, notes) VALUES (?, ?, ?, ?, ?)")
            .bind(company_id)
            .bind(&r.name)
            .bind(&r.email)
            .bind(&r.phone)
            .bind(&r.notes)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
        for tag in &r.tags {
            let key = db::tag_key(tag);
            let tag_id = match tag_ids.get(&key) {
                Some(id) => *id,
                None => {
                    let tag_id = db::ensure_tag(&mut tx, TagScope::Contact, tag).await?;
                    tag_ids.insert(key, tag_id);
                    tag_id
                }
            };
            sqlx::query("INSERT OR IGNORE INTO contact_tags (contact_id, tag_id) VALUES (?, ?)")
                .bind(id)
                .bind(tag_id)
                .execute(&mut *tx)
                .await?;
        }
        summary.contacts += 1;
        if r.consent != CONSENT_UNKNOWN && record_consent(&mut tx, id, &choice.change(r.consent), by).await? > 0 {
            if r.consent == CONSENT_AGREED {
                summary.agreed += 1;
            } else {
                summary.unsubscribed += 1;
            }
        }
    }
    // One change reaches every contact with the address, so a second
    // contact with it may already be done; count what changed.
    for id in &plan.unsubscribe {
        let open: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM contacts WHERE id = ? AND marketing_consent <> ?)")
            .bind(id)
            .bind(CONSENT_UNSUBSCRIBED)
            .fetch_one(&mut *tx)
            .await?;
        if open {
            summary.existing_unsubscribed += record_consent(&mut tx, *id, &choice.change(CONSENT_UNSUBSCRIBED), by).await?;
        }
    }
    tx.commit().await?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_outlook_google_and_german_headers() {
        let h = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            guess_mapping(&h(&["Vorname", "Nachname", "E-Mail-Adresse", "Telefon geschäftlich", "Firma", "Mobiltelefon", "Geburtstag"])),
            vec![Field::FirstName, Field::LastName, Field::Email, Field::Phone, Field::Company, Field::Ignore, Field::Ignore]
        );
        assert_eq!(
            guess_mapping(&h(&["First Name", "Last Name", "E-mail 1 - Value", "Phone 1 - Value", "Organization Name", "Labels"])),
            vec![Field::FirstName, Field::LastName, Field::Email, Field::Phone, Field::Company, Field::Tags]
        );
        assert_eq!(guess_mapping(&h(&["Name", "Email", "Notes"])), vec![Field::Name, Field::Email, Field::Notes]);
    }

    #[test]
    fn reads_consent_values_but_never_guesses_the_column() {
        for v in ["Ja", "yes", "TRUE", "x", "Opt-in"] {
            assert_eq!(read_consent(v), Some(CONSENT_AGREED), "{v}");
        }
        for v in ["Unsubscribed", "opt-out", "abgemeldet"] {
            assert_eq!(read_consent(v), Some(CONSENT_UNSUBSCRIBED), "{v}");
        }
        for v in ["", "nein", "No", "0"] {
            assert_eq!(read_consent(v), Some(CONSENT_UNKNOWN), "{v}");
        }
        assert_eq!(read_consent("maybe"), None);
        let headers = ["Name", "Marketing consent", "Newsletter", "Werbe-Einwilligung"].map(String::from);
        assert!(!guess_mapping(&headers).contains(&Field::Consent));
    }

    #[test]
    fn checks_the_mapping() {
        assert!(check_mapping(&[Field::Name, Field::Email]).is_ok());
        assert!(check_mapping(&[Field::Company]).is_ok());
        assert_eq!(check_mapping(&[Field::Email, Field::Phone]).unwrap_err().code, "import-name-unmapped");
        assert_eq!(check_mapping(&[Field::Name, Field::Email, Field::Email]).unwrap_err().code, "import-field-twice");
    }
}
