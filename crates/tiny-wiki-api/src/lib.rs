//! API contract types for tiny-wiki (ADR 1, ADR 4): the shapes
//! exchanged over its REST API and MCP tools, shared by the server,
//! `tiny-wiki-client` and the apps that show wiki backlinks.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Longest page title, in characters.
pub const MAX_TITLE: usize = 200;
/// Largest page body, in bytes (Markdown source).
pub const MAX_BODY: usize = 200_000;
/// Longest revision note, in characters.
pub const MAX_NOTE: usize = 200;

/// A page with its current text.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Page {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    /// URL slug from the title; the page's URL is `/p/{id}-{slug}`.
    pub slug: String,
    /// Markdown source.
    pub body: String,
    /// Offered as a starting point under "New page".
    pub is_template: bool,
    /// The current revision; send it back as `base_revision_id` when
    /// updating, so concurrent edits are detected.
    pub revision_id: i64,
    pub created_at: String,
    pub updated_at: String,
    /// Who saved the current revision (email, `stack` or `dev`).
    pub updated_by: String,
    /// Groups this page itself is restricted to (empty: it adds no
    /// restriction; a page above may still restrict it, ADR 37).
    #[sqlx(skip)]
    #[serde(default)]
    pub group_ids: Vec<i64>,
}

/// A page without its text, for lists and the tree.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct PageSummary {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub slug: String,
    pub is_template: bool,
    pub updated_at: String,
    pub updated_by: String,
}

/// One saved version of a page.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Revision {
    pub id: i64,
    pub page_id: i64,
    pub title: String,
    pub body: String,
    pub author: String,
    pub note: String,
    pub created_at: String,
}

/// A revision without its text.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct RevisionSummary {
    pub id: i64,
    pub page_id: i64,
    pub title: String,
    pub author: String,
    pub note: String,
    pub created_at: String,
}

/// A page that links to a record (`GET /api/v1/backlinks?target=…`).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Backlink {
    pub page_id: i64,
    pub title: String,
    pub slug: String,
}

impl Backlink {
    /// The page's path in tiny-wiki.
    pub fn path(&self) -> String {
        page_path(self.page_id, &self.slug)
    }
}

/// A public read-only link to a page.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct ShareLink {
    pub id: i64,
    pub page_id: i64,
    /// Random token; the public URL is `/s/{token}`. Only in the answer
    /// that creates the link: tiny-wiki keeps a hash of it (ADR 68).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[sqlx(default)]
    pub token: Option<String>,
    pub created_by: String,
    pub created_at: String,
    /// Last day the link works (`YYYY-MM-DD`), if limited.
    pub expires_on: Option<String>,
    pub revoked_at: Option<String>,
}

/// The path of a page in tiny-wiki.
pub fn page_path(id: i64, slug: &str) -> String {
    if slug.is_empty() {
        format!("/p/{id}")
    } else {
        format!("/p/{id}-{slug}")
    }
}

/// A URL slug for a title: lowercase ASCII letters, digits and dashes;
/// German umlauts and ß are spelled out.
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        let piece: &str = match c {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            'à' | 'á' | 'â' | 'å' => "a",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ò' | 'ó' | 'ô' => "o",
            'ù' | 'ú' | 'û' => "u",
            'ç' => "c",
            'ñ' => "n",
            _ => "-",
        };
        out.push_str(piece);
    }
    let mut slug = String::new();
    for part in out.split('-').filter(|p| !p.is_empty()) {
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(part);
    }
    slug.chars().take(80).collect::<String>().trim_end_matches('-').to_string()
}

/// A link target into the suite: `crm:contact:12`, `projects:task:7`,
/// `wiki:page:5`. Stored for backlinks and asked for by other apps.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SuiteRef {
    pub app: String,
    pub kind: String,
    pub id: i64,
}

/// The record kinds a wiki link may point at, per app.
pub const LINK_KINDS: &[(&str, &[&str])] = &[
    ("crm", &["contact", "company", "deal", "ticket"]),
    ("projects", &["project", "task"]),
    ("orders", &["order", "invoice"]),
    ("wiki", &["page"]),
];

impl SuiteRef {
    pub fn new(app: &str, kind: &str, id: i64) -> Self {
        Self { app: app.to_string(), kind: kind.to_string(), id }
    }

    /// Parse `app:kind:id`; only known apps and kinds.
    pub fn parse(s: &str) -> Option<SuiteRef> {
        let mut it = s.trim().splitn(3, ':');
        let (app, kind, id) = (it.next()?, it.next()?, it.next()?);
        let id: i64 = id.parse().ok().filter(|id| *id > 0)?;
        LINK_KINDS.iter().any(|(a, kinds)| *a == app && kinds.contains(&kind)).then(|| SuiteRef::new(app, kind, id))
    }
}

impl std::fmt::Display for SuiteRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.app, self.kind, self.id)
    }
}

// ---- Input types (REST API, web forms, MCP tool arguments) ----

/// A validation failure with a stable code (same shape as in the other
/// contract crates; the ftl key equals the code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub code: &'static str,
    pub args: Vec<(String, String)>,
}

impl ValidationError {
    pub fn new(code: &'static str) -> Self {
        Self { code, args: Vec::new() }
    }

    pub fn arg(mut self, name: &str, value: impl Into<String>) -> Self {
        self.args.push((name.to_string(), value.into()));
        self
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code)
    }
}

impl std::error::Error for ValidationError {}

fn check_text(title: &str, body: &str, note: &str) -> Result<(), ValidationError> {
    if title.trim().is_empty() {
        return Err(ValidationError::new("title-required"));
    }
    if title.trim().chars().count() > MAX_TITLE {
        return Err(ValidationError::new("title-too-long").arg("max", MAX_TITLE.to_string()));
    }
    if body.len() > MAX_BODY {
        return Err(ValidationError::new("body-too-long").arg("max", MAX_BODY.to_string()));
    }
    if note.trim().chars().count() > MAX_NOTE {
        return Err(ValidationError::new("note-too-long").arg("max", MAX_NOTE.to_string()));
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreatePage {
    pub title: String,
    /// Markdown. Suite links: `[[crm:contact:12]]`, `[[projects:task:7|label]]`;
    /// wiki links: `[[Page title]]` or `[[wiki:page:5]]`.
    #[serde(default)]
    pub body: String,
    /// Parent page in the tree.
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub is_template: bool,
    /// Revision note.
    #[serde(default)]
    pub note: String,
}

impl CreatePage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_text(&self.title, &self.body, &self.note)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct UpdatePage {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub is_template: bool,
    #[serde(default)]
    pub note: String,
    /// The revision the edit started from. If the page has a newer one,
    /// the update is refused with 409 and nothing is saved.
    pub base_revision_id: i64,
}

impl UpdatePage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_text(&self.title, &self.body, &self.note)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct AppendToPage {
    /// Markdown appended after a blank line.
    pub text: String,
    #[serde(default)]
    pub note: String,
}

impl AppendToPage {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.text.trim().is_empty() {
            return Err(ValidationError::new("text-required"));
        }
        check_text("x", &self.text, &self.note)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateShareLink {
    /// Last day the link works, `YYYY-MM-DD`; none for no limit.
    #[serde(default)]
    pub expires_on: Option<String>,
}

impl CreateShareLink {
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(d) = self.expires_on.as_deref().filter(|d| !d.trim().is_empty()) {
            if !is_valid_date(d) {
                return Err(ValidationError::new("expires-invalid"));
            }
        }
        Ok(())
    }
}

/// Whether `s` is a real calendar date written `YYYY-MM-DD`, leap years
/// included; the same check as in tiny-orders-api. By hand, so the
/// contract stays free of a date dependency.
fn is_valid_date(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 {
        return false;
    }
    if !parts.iter().all(|p| p.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>(), parts[2].parse::<u32>()) else {
        return false;
    };
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

/// Query of `GET /api/v1/backlinks`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BacklinksParams {
    /// `app:kind:id`, e.g. `crm:contact:12`.
    pub target: String,
}

/// Tool arguments naming a page.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PageIdParam {
    pub page_id: i64,
}

/// Tool arguments for `append_to_page`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AppendParams {
    pub page_id: i64,
    pub text: String,
    #[serde(default)]
    pub note: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Kunden-Onboarding: Müller & Söhne"), "kunden-onboarding-mueller-soehne");
        assert_eq!(slugify("  "), "");
        assert_eq!(slugify("Meeting notes 2026-12-19"), "meeting-notes-2026-12-19");
    }

    #[test]
    fn suite_refs() {
        assert_eq!(SuiteRef::parse("crm:contact:12"), Some(SuiteRef::new("crm", "contact", 12)));
        assert_eq!(SuiteRef::parse("crm:contact:0"), None);
        assert_eq!(SuiteRef::parse("crm:user:1"), None);
        assert_eq!(SuiteRef::parse("auth:user:1"), None);
        assert_eq!(SuiteRef::new("wiki", "page", 5).to_string(), "wiki:page:5");
    }

    #[test]
    fn share_link_dates() {
        assert!(CreateShareLink { expires_on: Some("2027-01-31".into()) }.validate().is_ok());
        assert!(CreateShareLink { expires_on: Some("31.01.2027".into()) }.validate().is_err());
        assert!(CreateShareLink { expires_on: Some("2027-02-30".into()) }.validate().is_err());
        assert!(CreateShareLink { expires_on: Some("2028-02-29".into()) }.validate().is_ok());
        assert!(CreateShareLink { expires_on: Some(String::new()) }.validate().is_ok());
    }
}

/// `PUT /api/v1/pages/{id}/access`: restrict a page (and everything
/// below it) to these groups; empty lifts the page's own restriction.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PageAccess {
    pub group_ids: Vec<i64>,
}
