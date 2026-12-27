//! Uploads and deletes: the steps that touch both the database and the
//! blob store, shared by the REST API and the web UI.

use axum::extract::Multipart;
use tiny_auth_client::Caller;
use tiny_core::access::Viewer;
use tiny_core::error::{AppError, AppResult};
use tiny_files_api::*;

use crate::access::Reader;
use crate::upload::{stage, StageError, Staged};
use crate::{db, AppState};

#[derive(Debug)]
pub enum UploadError {
    /// Over `TINY_FILES_MAX_MB`.
    TooLarge,
    /// Would go over `TINY_FILES_QUOTA_GB`.
    OverQuota,
    /// A guest, and `TINY_FILES_GUEST_UPLOADS` is off.
    GuestsOff,
    /// The form had no file.
    NoFile,
    /// `folder_id` names no folder.
    NoFolder,
    /// `target` is not an `app:kind:id` of the suite.
    BadTarget,
    /// The caller may not read the record `target` names, or it is gone.
    NoSuchRecord,
    /// The record's app can't be asked right now.
    RecordUnavailable,
    /// The file for a new version is not there (or in the trash).
    NoSuchFile,
    /// A new version with the same content as the current one.
    Unchanged,
    /// A record's app has locked the file (ADR 86).
    Locked,
    /// The upload broke off or the form was malformed.
    Read(String),
    Store(anyhow::Error),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for UploadError {
    fn from(e: sqlx::Error) -> Self {
        if db::is_locked_error(&e) {
            return UploadError::Locked;
        }
        UploadError::Db(e)
    }
}

impl UploadError {
    /// The ftl key (= stable error code) for messages.
    pub fn code(&self) -> &'static str {
        match self {
            UploadError::TooLarge => "upload-too-large",
            UploadError::OverQuota => "upload-over-quota",
            UploadError::GuestsOff => "upload-not-for-guests",
            UploadError::NoFile => "upload-no-file",
            UploadError::NoFolder => "folder-not-found",
            UploadError::BadTarget => "target-invalid",
            UploadError::NoSuchRecord => "record-not-found",
            UploadError::RecordUnavailable => "record-unavailable",
            UploadError::NoSuchFile => "file-not-found",
            UploadError::Unchanged => "version-unchanged",
            UploadError::Locked => "file-locked",
            UploadError::Read(_) => "upload-broken",
            UploadError::Store(_) | UploadError::Db(_) => "upload-failed",
        }
    }
}

/// A refused look at the file itself, as an upload error.
fn no_file(e: AppError) -> UploadError {
    match e {
        AppError::Unavailable(_) => UploadError::RecordUnavailable,
        _ => UploadError::NoSuchFile,
    }
}

/// Refuses a guest while uploads by guests are off
/// (`Limits::guest_uploads`). Every way to add bytes comes through
/// here, before any of the request's body is read.
fn check_may_upload(state: &AppState, reader: &Reader) -> Result<(), UploadError> {
    if matches!(reader.viewer, Viewer::Guest { .. }) && !state.limits.guest_uploads {
        return Err(UploadError::GuestsOff);
    }
    Ok(())
}

/// Whether `reader` may add files and versions at all: the pages show
/// the upload controls only then.
pub fn may_upload(state: &AppState, reader: &Reader) -> bool {
    check_may_upload(state, reader).is_ok()
}

/// Who did it, for `uploaded_by` and the audit log.
pub fn author(c: Option<&Caller>) -> String {
    c.map(|c| c.label()).unwrap_or_else(|| "unknown".to_string())
}

/// The longest text field of an upload form (bytes): ids, a target, a
/// URL to go back to.
const MAX_TEXT_FIELD: usize = 8 * 1024;

/// A text field, read in chunks so a longer one is refused before it
/// is in memory.
async fn text_field(mut field: axum::extract::multipart::Field<'_>) -> Result<String, UploadError> {
    let mut buf = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(|e| UploadError::Read(e.body_text()))? {
        if buf.len() + chunk.len() > MAX_TEXT_FIELD {
            return Err(UploadError::Read("a form field is too long".into()));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Stream one file part to staging and into the store, within the size
/// limit and the quota. Returns `None` for the empty part a file input
/// left blank sends.
async fn store_part(state: &AppState, field: axum::extract::multipart::Field<'_>) -> Result<Option<(String, Staged)>, UploadError> {
    let raw_name = field.file_name().unwrap_or_default().to_string();
    let staged = stage(field, state.limits.max_file_bytes).await.map_err(|e| match e {
        StageError::TooLarge => UploadError::TooLarge,
        StageError::Read(m) => UploadError::Read(m),
        StageError::Io(e) => UploadError::Store(e.into()),
    })?;
    if raw_name.is_empty() && staged.size == 0 {
        return Ok(None);
    }
    let new_blob = !db::blob_known(&state.pool, &staged.sha256).await?;
    if let (Some(quota), true) = (state.limits.quota_bytes, new_blob) {
        if db::used_bytes(&state.pool).await? + staged.size > quota {
            return Err(UploadError::OverQuota);
        }
    }
    state.store.put_file(&staged.sha256, &staged.path).await.map_err(UploadError::Store)?;
    Ok(Some((raw_name, staged)))
}

/// After the row is written: a purge of the last version with this
/// content may have removed the blob between our check and the insert.
async fn ensure_blob(state: &AppState, staged: &Staged) -> Result<(), UploadError> {
    if !state.store.exists(&staged.sha256).await.map_err(|e| UploadError::Store(e.into()))? {
        state.store.put_file(&staged.sha256, &staged.path).await.map_err(UploadError::Store)?;
    }
    Ok(())
}

/// Store every file of a multipart form. Fields, before the files:
/// `folder_id` (optional) and `target` (optional, `app:kind:id`), then
/// any number of `file` parts.
///
/// - A guest only when the operator allows it (`TINY_FILES_GUEST_UPLOADS`).
/// - Only into a folder `reader` may see (a guest never at the top level).
/// - Only to a record the reader may read.
/// - With a `target`, each file is attached to that record; without a
///   folder it is an attachment only, not listed in the folders.
pub async fn receive(state: &AppState, form: Multipart, reader: &Reader, by: &str) -> Result<Vec<FileMeta>, UploadError> {
    receive_with_fields(state, form, reader, by, &mut Vec::new()).await
}

/// Like [`receive`]; other short text fields before the files (like
/// `return_to`) are collected into `fields`.
pub async fn receive_with_fields(
    state: &AppState,
    mut form: Multipart,
    reader: &Reader,
    by: &str,
    fields: &mut Vec<(String, String)>,
) -> Result<Vec<FileMeta>, UploadError> {
    check_may_upload(state, reader)?;
    let tree = crate::access::load(&state.pool).await.map_err(UploadError::Db)?;
    let mut folder_id: Option<i64> = None;
    let mut target: Option<Target> = None;
    let mut out = Vec::new();
    while let Some(field) = form.next_field().await.map_err(|e| UploadError::Read(e.body_text()))? {
        match field.name().unwrap_or_default() {
            "folder_id" => {
                let text = text_field(field).await?;
                folder_id = match text.trim() {
                    "" => None,
                    v => {
                        let id: i64 = v.parse().map_err(|_| UploadError::NoFolder)?;
                        db::get_folder(&state.pool, id).await.map_err(|_| UploadError::NoFolder)?;
                        Some(id)
                    }
                };
                if !tree.visible(&reader.viewer, folder_id) {
                    return Err(UploadError::NoFolder);
                }
            }
            "target" => {
                let text = text_field(field).await?;
                target = match text.trim() {
                    "" => None,
                    v => Some(Target::parse(v).map_err(|_| UploadError::BadTarget)?),
                };
                // Before any file is read or stored.
                if let Some(t) = &target {
                    match state.records.sees(reader, t).await {
                        Ok(true) => {}
                        Ok(false) => return Err(UploadError::NoSuchRecord),
                        Err(_) => return Err(UploadError::RecordUnavailable),
                    }
                }
            }
            "file" if !tree.visible(&reader.viewer, folder_id) => return Err(UploadError::NoFolder),
            "file" => {
                let Some((raw_name, staged)) = store_part(state, field).await? else {
                    continue;
                };
                let name = clean_upload_name(&raw_name);
                let file = db::insert_file(
                    &state.pool,
                    &db::NewFile {
                        folder_id,
                        name: &name,
                        content_type: &staged.content_type,
                        size: staged.size,
                        sha256: &staged.sha256,
                        uploaded_by: by,
                        attachment_only: target.is_some() && folder_id.is_none(),
                    },
                )
                .await?;
                ensure_blob(state, &staged).await?;
                tracing::info!(target: "audit", log = "audit", event = "file.uploaded", file_id = file.id, size = file.size, by = %by);
                if let Some(t) = &target {
                    db::attach(&state.pool, file.id, t, by).await?;
                    tracing::info!(target: "audit", log = "audit", event = "file.attached", file_id = file.id, target = %t, by = %by);
                }
                out.push(file);
            }
            name if field.file_name().is_none() && fields.len() < 8 => {
                let name = name.to_string();
                let text = text_field(field).await?;
                fields.push((name, text.chars().take(2000).collect()));
            }
            _ => {}
        }
    }
    if out.is_empty() {
        return Err(UploadError::NoFile);
    }
    Ok(out)
}

/// A new version of a file from a multipart form with one `file` part.
/// The name stays; the content, type and size are the new ones.
pub async fn receive_version(state: &AppState, mut form: Multipart, reader: &Reader, id: i64, by: &str) -> Result<FileMeta, UploadError> {
    check_may_upload(state, reader)?;
    let current = crate::api::visible_file(state, reader, id).await.map_err(no_file)?;
    if current.locked {
        return Err(UploadError::Locked);
    }
    while let Some(field) = form.next_field().await.map_err(|e| UploadError::Read(e.body_text()))? {
        if field.name() != Some("file") {
            continue;
        }
        let Some((_, staged)) = store_part(state, field).await? else {
            continue;
        };
        if staged.sha256 == current.sha256 {
            return Err(UploadError::Unchanged);
        }
        let file = db::add_version(&state.pool, id, &staged.content_type, staged.size, &staged.sha256, by).await.map_err(|e| match e {
            sqlx::Error::RowNotFound => UploadError::NoSuchFile,
            e => e.into(),
        })?;
        ensure_blob(state, &staged).await?;
        tracing::info!(target: "audit", log = "audit", event = "file.version_added", file_id = id, version = file.version, size = file.size, by = %by);
        return Ok(file);
    }
    Err(UploadError::NoFile)
}

/// Make an older version current again: it becomes the newest version
/// (same content, no new blob), so the history only ever grows.
pub async fn restore_version(state: &AppState, reader: &Reader, id: i64, number: i64, by: &str) -> Result<FileMeta, UploadError> {
    let current = crate::api::visible_file(state, reader, id).await.map_err(no_file)?;
    let v = db::get_version(&state.pool, id, number).await.map_err(|_| UploadError::NoSuchFile)?;
    if v.sha256 == current.sha256 {
        return Err(UploadError::Unchanged);
    }
    let file = db::add_version(&state.pool, id, &v.content_type, v.size, &v.sha256, by).await?;
    tracing::info!(target: "audit", log = "audit", event = "file.version_restored", file_id = id, from = number, version = file.version, by = %by);
    Ok(file)
}

/// Move a file `who` may see into a folder they may see (`None`: the
/// top level). Members only: a guest can't take a file out of what was
/// shared with them. A move can widen who sees the file; that is the
/// mover's call, as with uploads, and it is audited.
pub async fn move_file(state: &AppState, who: &Caller, reader: &Reader, id: i64, folder: Option<i64>) -> AppResult<FileMeta> {
    if who.is_guest() || matches!(who, Caller::Public) {
        return Err(AppError::Forbidden("guests can't move files".into()));
    }
    let file = crate::api::visible_file(state, reader, id).await?;
    let tree = crate::access::load(&state.pool).await?;
    if let Some(f) = folder {
        db::get_folder(&state.pool, f).await.map_err(crate::api::not_found)?;
    }
    if !tree.visible(&reader.viewer, folder) {
        return Err(AppError::NotFound("folder not found".into()));
    }
    let moved = db::move_file(&state.pool, id, folder).await.map_err(crate::api::not_found)?;
    tracing::info!(target: "audit", log = "audit", event = "file.moved", file_id = id, from = ?file.folder_id, to = ?folder, by = %author(Some(who)));
    Ok(moved)
}

/// Move a file to the trash. Its attachments stay and come back with it.
pub async fn trash(state: &AppState, id: i64, by: &str) -> Result<FileMeta, sqlx::Error> {
    let file = db::trash(&state.pool, id, by).await?;
    tracing::info!(target: "audit", log = "audit", event = "file.trashed", file_id = id, by = %by);
    Ok(file)
}

pub async fn restore(state: &AppState, id: i64, by: &str) -> Result<FileMeta, sqlx::Error> {
    let file = db::restore(&state.pool, id).await?;
    tracing::info!(target: "audit", log = "audit", event = "file.restored", file_id = id, by = %by);
    Ok(file)
}

/// Remove a file for good; its blobs go when no version uses them.
pub async fn purge(state: &AppState, id: i64, by: &str) -> Result<(), sqlx::Error> {
    for sha in db::purge(&state.pool, id).await? {
        if let Err(e) = state.store.delete(&sha).await {
            // The rows are gone; a leftover blob only costs space.
            tracing::warn!("could not remove blob {sha}: {e}");
        }
    }
    tracing::info!(target: "audit", log = "audit", event = "file.purged", file_id = id, by = %by);
    Ok(())
}

/// Remove what has been in the trash longer than the retention. Nothing
/// happens while another process on this database is at it (ADR 70).
pub async fn purge_expired(state: &AppState) -> Result<usize, sqlx::Error> {
    let Some(lease) = tiny_core::lease::acquire(&state.pool, "trash.purge").await? else {
        return Ok(0);
    };
    let result = async {
        let ids = db::expired(&state.pool, state.limits.trash_days).await?;
        for id in &ids {
            purge(state, *id, "system").await?;
        }
        Ok(ids.len())
    }
    .await;
    lease.release().await;
    result
}

/// Empty the trash hourly (in the binary; tests call [`purge_expired`]).
pub fn spawn_purger(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut every = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            every.tick().await;
            match purge_expired(&state).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("trash: removed {n} file(s) for good"),
                Err(e) => tracing::warn!("trash purge failed: {e}"),
            }
        }
    })
}

/// Attach a stored file `reader` may see to a record they may read.
pub async fn attach(state: &AppState, reader: &Reader, file_id: i64, target: &Target, by: &str) -> AppResult<Attachment> {
    let file = crate::api::visible_file(state, reader, file_id).await?;
    crate::api::check_record(state, reader, target).await?;
    if db::attach(&state.pool, file_id, target, by).await? {
        tracing::info!(target: "audit", log = "audit", event = "file.attached", file_id, target = %target, by = %by);
    }
    db::attachments_of(&state.pool, target)
        .await?
        .into_iter()
        .find(|a| a.file.id == file.id)
        .ok_or_else(|| AppError::NotFound("not found".into()))
}

/// Take a file off a record. A file that was only uploaded to records
/// goes to the trash instead of losing its last record: nothing stays
/// behind that no page shows, the record still says who may see it
/// there, and restoring puts it back.
pub async fn detach(state: &AppState, reader: &Reader, file_id: i64, target: &Target, by: &str) -> AppResult<()> {
    crate::api::visible_file(state, reader, file_id).await?;
    crate::api::check_record(state, reader, target).await?;
    match db::detach(&state.pool, file_id, target, by).await.map_err(crate::api::not_found)? {
        db::Detached::NotAttached => return Err(AppError::NotFound("not attached".into())),
        db::Detached::Unlinked => {
            tracing::info!(target: "audit", log = "audit", event = "file.detached", file_id, target = %target, by = %by)
        }
        db::Detached::Trashed => {
            tracing::info!(target: "audit", log = "audit", event = "file.trashed", file_id, target = %target, by = %by)
        }
    }
    Ok(())
}

/// Lock a file for a record it is attached to (ADR 86): from now on its
/// content, its place and that link stay. There is no way back.
pub async fn lock(state: &AppState, input: &LockFile) -> AppResult<FileMeta> {
    let target = Target::parse(&input.target).map_err(crate::i18n::validation_err)?;
    match db::lock(&state.pool, input.file_id, &target, &input.sha256, &input.by).await? {
        db::Lock::NotAttached => return Err(AppError::NotFound("not attached".into())),
        db::Lock::Changed => return Err(crate::api::conflict("file-changed")),
        db::Lock::Already => {}
        db::Lock::Locked => {
            tracing::info!(target: "audit", log = "audit", event = "file.locked", file_id = input.file_id, target = %target, by = %input.by)
        }
    }
    db::get_file(&state.pool, input.file_id).await.map_err(crate::api::not_found)
}

/// Shown in the browser (images, PDF); everything else is downloaded.
pub fn shows_inline(content_type: &str) -> bool {
    content_type == "application/pdf"
        || matches!(content_type, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif" | "image/bmp")
}

/// Human file size: 512 B, 12.3 KB, 4.0 MB (decimal units).
pub fn human_size(bytes: i64, locale: tiny_core::i18n::Locale) -> String {
    tiny_files_api::human_size(bytes, matches!(locale, tiny_core::i18n::Locale::De))
}

// ---- Access (plan permissions.md step 2, ADR 37) ----

/// Why a folder's access was not changed.
pub enum AccessError {
    /// Not found, not allowed, a database error.
    App(AppError),
    /// A refused request, with a stable code and its arguments.
    Code(&'static str, Vec<(String, String)>),
}

impl From<sqlx::Error> for AccessError {
    fn from(e: sqlx::Error) -> Self {
        AccessError::App(e.into())
    }
}

/// Restrict a folder to `groups` (empty: lift its own restriction).
/// Admins may set anything; members only on folders they see, and a
/// restriction must keep one of their own groups, so nobody locks
/// themselves out by accident; guests never.
pub async fn set_access(state: &AppState, who: &Caller, id: i64, groups: &[i64]) -> Result<Folder, AccessError> {
    let viewer = who.viewer();
    let tree = crate::access::load(&state.pool).await?;
    if !tree.visible(&viewer, Some(id)) {
        return Err(AccessError::App(AppError::NotFound("not found".into())));
    }
    if who.is_guest() || matches!(who, Caller::Public) {
        return Err(AccessError::App(AppError::Forbidden("guests can't change access".into())));
    }
    let mut groups: Vec<i64> = groups.iter().copied().filter(|g| *g > 0).collect();
    groups.sort_unstable();
    groups.dedup();
    if viewer != Viewer::All && !groups.is_empty() && !groups.iter().any(|g| who.groups().contains(g)) {
        return Err(AccessError::Code("access-keep-own-group", Vec::new()));
    }
    if let Ok(Some(known)) = state.auth.list_groups().await {
        if let Some(unknown) = groups.iter().find(|g| !known.iter().any(|k| k.id == **g)) {
            return Err(AccessError::Code("access-group-unknown", vec![("id".into(), unknown.to_string())]));
        }
    }
    db::set_folder_groups(&state.pool, id, &groups).await?;
    tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "files", kind = "folder", id, groups = ?groups, by = %author(Some(who)));
    let mut folder = db::get_folder(&state.pool, id).await?;
    folder.group_ids = groups;
    Ok(folder)
}
