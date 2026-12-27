//! API contract types for tiny-files (ADR 1, ADR 4, ADR 36): the shapes
//! of `/api/v1`, shared by the server, `tiny-files-client` and the apps
//! that show attachments.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Longest file or folder name, in characters.
pub const MAX_NAME: usize = 200;

/// A folder in the document area.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct Folder {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub created_by: String,
    pub created_at: String,
    /// Groups this folder itself is restricted to (empty: it adds no
    /// restriction; a parent may still restrict it). Plan
    /// permissions.md: a folder is visible only to callers who pass
    /// every restricted folder on its path.
    #[sqlx(skip)]
    #[serde(default)]
    pub group_ids: Vec<i64>,
}

/// `PUT /api/v1/folders/{id}/access`: restrict a folder to these groups
/// (empty: lift the folder's own restriction).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct FolderAccess {
    pub group_ids: Vec<i64>,
}

/// A stored file (its metadata; the content is at `/files/{id}/content`).
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct FileMeta {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub name: String,
    /// Sniffed from the content, not taken from the upload.
    pub content_type: String,
    /// Bytes.
    pub size: i64,
    /// Hex SHA-256 of the content; identical uploads share one blob.
    pub sha256: String,
    pub uploaded_by: String,
    pub created_at: String,
    /// The current version's number (1 for a first upload).
    /// `content_type`, `size` and `sha256` are this version's;
    /// `uploaded_by` and `created_at` the first upload's. Older
    /// versions are at `/versions`.
    #[serde(default = "first_version")]
    pub version: i64,
    /// Uploaded to a record (an attachment panel), not into the
    /// document area: it shows on the records, not in the folders.
    #[serde(default)]
    pub attachment_only: bool,
    /// A record's app has locked it (ADR 86): no new version, no other
    /// folder, no deletion.
    #[serde(default)]
    pub locked: bool,
    /// Hex SHA-1 of the content, for clients that compare that one.
    /// Missing for a while on files from before it was kept.
    #[serde(default)]
    pub sha1: Option<String>,
    /// When the current content was last changed, as the upload said; the
    /// time of the upload when it didn't.
    #[serde(default)]
    pub modified_at: String,
}

fn first_version() -> i64 {
    1
}

/// One version of a file (`GET /api/v1/files/{id}/versions`), newest
/// first.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, JsonSchema)]
pub struct FileVersion {
    pub file_id: i64,
    /// 1, 2, 3, … per file.
    pub number: i64,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    /// As in [`FileMeta`].
    #[serde(default)]
    pub sha1: Option<String>,
    pub uploaded_by: String,
    pub created_at: String,
    /// As in [`FileMeta`].
    #[serde(default)]
    pub modified_at: String,
}

/// A file in the trash (`GET /api/v1/trash`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TrashedFile {
    pub file: FileMeta,
    pub deleted_at: String,
    pub deleted_by: String,
    /// The day it is removed for good (`YYYY-MM-DD`).
    pub purge_on: String,
}

/// A folder in the trash with what went there with it (`GET
/// /api/v1/trash/folders`). What was deleted before the folder is not in
/// it: files are listed on their own, but come back only after it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TrashedFolder {
    pub folder: Folder,
    /// The files in it, at any depth, that the caller may see.
    pub files: i64,
    /// Their size together, in bytes.
    pub size: i64,
    pub deleted_at: String,
    pub deleted_by: String,
    /// The day it is removed for good (`YYYY-MM-DD`).
    pub purge_on: String,
}

// ---- Attachments (plan files.md step 2) ----

/// The records a file may be attached to, per app: the loose
/// `app:kind:id` references of ADR 5 (the same syntax as wiki links,
/// ADR 34).
pub const ATTACH_KINDS: &[(&str, &[&str])] = &[
    ("crm", &["contact", "company", "deal", "ticket"]),
    ("projects", &["project", "task"]),
    ("orders", &["order", "invoice", "quote"]),
    ("wiki", &["page"]),
    ("books", &["receipt"]),
];

/// A record in another app, e.g. `crm:deal:4`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "String", into = "String")]
pub struct Target {
    pub app: String,
    pub kind: String,
    pub id: i64,
}

impl Target {
    pub fn new(app: &str, kind: &str, id: i64) -> Self {
        Self { app: app.to_string(), kind: kind.to_string(), id }
    }

    /// Parse `app:kind:id`; only known apps and kinds, ids above 0.
    pub fn parse(s: &str) -> Result<Target, ValidationError> {
        let bad = || ValidationError::new("target-invalid").arg("target", s.chars().take(60).collect::<String>());
        let mut it = s.trim().splitn(3, ':');
        let (app, kind, id) = (it.next().ok_or_else(bad)?, it.next().ok_or_else(bad)?, it.next().ok_or_else(bad)?);
        let id: i64 = id.parse().ok().filter(|id| *id > 0).ok_or_else(bad)?;
        if !ATTACH_KINDS.iter().any(|(a, kinds)| *a == app && kinds.contains(&kind)) {
            return Err(bad());
        }
        Ok(Target::new(app, kind, id))
    }
}

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.app, self.kind, self.id)
    }
}

impl TryFrom<String> for Target {
    type Error = ValidationError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Target::parse(&s)
    }
}

impl From<Target> for String {
    fn from(t: Target) -> String {
        t.to_string()
    }
}

/// A file attached to a record.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Attachment {
    pub target: Target,
    pub file: FileMeta,
    pub attached_by: String,
    pub attached_at: String,
}

/// `GET /api/v1/attachments?target=crm:deal:4`; also the query of
/// `DELETE /api/v1/attachments` (with `file_id`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TargetParams {
    /// `app:kind:id`, e.g. `crm:deal:4`.
    pub target: String,
    #[serde(default)]
    pub file_id: Option<i64>,
}

/// `POST /api/v1/attachments`: attach a stored file to a record (MCP
/// `attach_file` too).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Attach {
    pub file_id: i64,
    /// `app:kind:id`, e.g. `crm:deal:4`.
    pub target: String,
}

/// `POST /api/v1/attachments/lock`: lock a file for a record it is
/// attached to, for good (ADR 86). Only the suite's apps may, with the
/// stack secret.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LockFile {
    pub file_id: i64,
    /// `app:kind:id`, e.g. `books:receipt:4`.
    pub target: String,
    /// The content the app means; 409 when the file has another by now.
    pub sha256: String,
    /// Who it is locked for, for the audit log.
    #[serde(default)]
    pub by: String,
}

impl Attach {
    pub fn validate(&self) -> Result<Target, ValidationError> {
        Target::parse(&self.target)
    }
}

/// What a folder holds.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Listing {
    /// `None` for the top level.
    pub folder: Option<Folder>,
    /// From the top level down to `folder`'s parent.
    pub ancestors: Vec<Folder>,
    pub folders: Vec<Folder>,
    pub files: Vec<FileMeta>,
}

/// `GET /api/v1/files?folder_id=…` (no folder: the top level).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct ListParams {
    #[serde(default)]
    pub folder_id: Option<i64>,
}

/// Storage in use, against the instance's quota (`TINY_FILES_QUOTA_GB`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Usage {
    /// Bytes stored (each distinct content counted once).
    pub used_bytes: i64,
    /// `None`: no quota.
    pub quota_bytes: Option<i64>,
    /// Largest single upload, in bytes (`TINY_FILES_MAX_MB`).
    pub max_file_bytes: i64,
}

// ---- Input types (REST API, web forms, MCP tool arguments) ----

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreateFolder {
    pub name: String,
    /// `None` for the top level.
    #[serde(default)]
    pub parent_id: Option<i64>,
}

impl CreateFolder {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_name(&self.name)
    }
}

/// `POST /api/v1/files/{id}/move`: put a file into another folder
/// (`None`: the top level). A file uploaded to a record becomes a
/// document in that folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct MoveFile {
    #[serde(default)]
    pub folder_id: Option<i64>,
}

/// `POST /api/v1/files/{id}/rename` and `/folders/{id}/rename`. 409
/// (`name-taken`) when the folder already holds something with that name;
/// upper and lower case make no difference.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Rename {
    pub name: String,
}

impl Rename {
    pub fn validate(&self) -> Result<(), ValidationError> {
        check_name(&self.name)
    }
}

/// `POST /api/v1/folders/{id}/move`: put a folder, with everything in
/// it, into another one (`None`: the top level).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct MoveFolder {
    #[serde(default)]
    pub parent_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FileIdParam {
    pub file_id: i64,
}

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

/// A file or folder name: not empty, not too long, no path separators
/// or control characters.
pub fn check_name(name: &str) -> Result<(), ValidationError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ValidationError::new("name-required"));
    }
    if name.chars().count() > MAX_NAME {
        return Err(ValidationError::new("name-too-long").arg("max", MAX_NAME.to_string()));
    }
    if name == "." || name == ".." || name.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err(ValidationError::new("name-invalid"));
    }
    Ok(())
}

/// A file name from an upload, made safe to store: the last path part,
/// control characters dropped, trimmed, at most [`MAX_NAME`] characters.
pub fn clean_upload_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let cleaned: String = last.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(MAX_NAME).collect();
    match cleaned.as_str() {
        "" | "." | ".." => "file".to_string(),
        _ => cleaned,
    }
}

/// Human file size: 512 B, 12.3 KB, 4.0 MB (decimal units); with a
/// decimal comma for German.
pub fn human_size(bytes: i64, decimal_comma: bool) -> String {
    let (value, unit) = match bytes {
        b if b < 1000 => return format!("{b} B"),
        b if b < 1_000_000 => (b as f64 / 1e3, "KB"),
        b if b < 1_000_000_000 => (b as f64 / 1e6, "MB"),
        b => (b as f64 / 1e9, "GB"),
    };
    let s = format!("{value:.1} {unit}");
    if decimal_comma {
        s.replace('.', ",")
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(check_name("Contracts 2027").is_ok());
        assert_eq!(check_name("  ").unwrap_err().code, "name-required");
        assert_eq!(check_name("a/b").unwrap_err().code, "name-invalid");
        assert_eq!(check_name("..").unwrap_err().code, "name-invalid");
        assert_eq!(check_name(&"x".repeat(201)).unwrap_err().code, "name-too-long");
        assert_eq!(clean_upload_name("C:\\Users\\me\\Angebot.pdf"), "Angebot.pdf");
        assert_eq!(clean_upload_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_upload_name("a\u{0}b.txt"), "ab.txt");
        assert_eq!(clean_upload_name(""), "file");
    }

    #[test]
    fn targets() {
        assert_eq!(Target::parse("crm:deal:4").unwrap(), Target::new("crm", "deal", 4));
        assert_eq!(Target::parse(" wiki:page:9 ").unwrap().to_string(), "wiki:page:9");
        assert_eq!(Target::parse("crm:deal:0").unwrap_err().code, "target-invalid");
        assert!(Target::parse("crm:user:1").is_err());
        assert!(Target::parse("auth:user:1").is_err());
        assert!(Target::parse("crm:deal").is_err());
        let a: Attach = serde_json::from_str(r#"{"file_id": 1, "target": "projects:task:3"}"#).unwrap();
        assert_eq!(a.validate().unwrap(), Target::new("projects", "task", 3));
        let t: Target = serde_json::from_str("\"orders:invoice:2\"").unwrap();
        assert_eq!(serde_json::to_string(&t).unwrap(), "\"orders:invoice:2\"");
        assert!(serde_json::from_str::<Target>("\"x:y:1\"").is_err());
    }
}
