//! Database access: folders and file metadata.

use sqlx::SqlitePool;
use tiny_files_api::*;

const FOLDER_COLS: &str = "id, parent_id, name, created_by, created_at";
const FILE_COLS: &str = "files.id, files.folder_id, files.name, files.content_type, files.size, files.sha256, files.uploaded_by, \
     files.created_at, files.version, files.attachment_only, \
     EXISTS (SELECT 1 FROM attachments l WHERE l.file_id = files.id AND l.locked_at IS NOT NULL) AS locked";

// ---- Folders ----

pub async fn get_folder(pool: &SqlitePool, id: i64) -> Result<Folder, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders WHERE id = ?"))).bind(id).fetch_one(pool).await
}

/// The folders in `parent` (`None`: the top level), by name.
pub async fn child_folders(pool: &SqlitePool, parent: Option<i64>) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders WHERE parent_id IS ? ORDER BY name COLLATE NOCASE, id")))
        .bind(parent)
        .fetch_all(pool)
        .await
}

pub async fn all_folders(pool: &SqlitePool) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders ORDER BY name COLLATE NOCASE, id"))).fetch_all(pool).await
}

/// From the top level down to `id`'s parent.
pub async fn ancestors(pool: &SqlitePool, id: i64) -> Result<Vec<Folder>, sqlx::Error> {
    let mut out: Vec<Folder> = Vec::new();
    let mut at = get_folder(pool, id).await?.parent_id;
    while let Some(p) = at {
        if out.iter().any(|f| f.id == p) || out.len() > 64 {
            break;
        }
        let f = get_folder(pool, p).await?;
        at = f.parent_id;
        out.push(f);
    }
    out.reverse();
    Ok(out)
}

pub async fn create_folder(pool: &SqlitePool, input: &CreateFolder, by: &str) -> Result<Folder, sqlx::Error> {
    if let Some(p) = input.parent_id {
        get_folder(pool, p).await?;
    }
    let id = sqlx::query("INSERT INTO folders (parent_id, name, created_by) VALUES (?, ?, ?)")
        .bind(input.parent_id)
        .bind(input.name.trim())
        .bind(by)
        .execute(pool)
        .await?
        .last_insert_rowid();
    get_folder(pool, id).await
}

/// Delete an empty folder. `Ok(false)` when it still holds something.
pub async fn delete_folder(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    get_folder(pool, id).await?;
    let used: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM folders WHERE parent_id = ?1) + (SELECT COUNT(*) FROM files WHERE folder_id = ?1)",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    if used > 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM folders WHERE id = ?").bind(id).execute(pool).await?;
    Ok(true)
}

// ---- Files ----

/// A live file (not in the trash).
pub async fn get_file(pool: &SqlitePool, id: i64) -> Result<FileMeta, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FILE_COLS} FROM files WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// The files listed in a folder (`None`: the top level): live, and not
/// uploaded to a record only.
pub async fn files_in(pool: &SqlitePool, folder: Option<i64>) -> Result<Vec<FileMeta>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM files WHERE folder_id IS ? AND deleted_at IS NULL AND attachment_only = 0 ORDER BY name COLLATE NOCASE, id"
    )))
    .bind(folder)
    .fetch_all(pool)
    .await
}

pub struct NewFile<'a> {
    pub folder_id: Option<i64>,
    pub name: &'a str,
    pub content_type: &'a str,
    pub size: i64,
    pub sha256: &'a str,
    pub uploaded_by: &'a str,
    pub attachment_only: bool,
}

/// A new file with its first version.
pub async fn insert_file(pool: &SqlitePool, f: &NewFile<'_>) -> Result<FileMeta, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let id = sqlx::query(
        "INSERT INTO files (folder_id, name, content_type, size, sha256, uploaded_by, attachment_only) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(f.folder_id)
    .bind(f.name)
    .bind(f.content_type)
    .bind(f.size)
    .bind(f.sha256)
    .bind(f.uploaded_by)
    .bind(f.attachment_only)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    sqlx::query("INSERT INTO file_versions (file_id, number, content_type, size, sha256, uploaded_by) VALUES (?, 1, ?, ?, ?, ?)")
        .bind(id)
        .bind(f.content_type)
        .bind(f.size)
        .bind(f.sha256)
        .bind(f.uploaded_by)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    get_file(pool, id).await
}

/// Put a live file into `folder` (`None`: the top level); it is listed
/// there from now on, also when it was uploaded to a record only.
pub async fn move_file(pool: &SqlitePool, id: i64, folder: Option<i64>) -> Result<FileMeta, sqlx::Error> {
    let n = sqlx::query("UPDATE files SET folder_id = ?, attachment_only = 0 WHERE id = ? AND deleted_at IS NULL")
        .bind(folder)
        .bind(id)
        .execute(pool)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    get_file(pool, id).await
}

// ---- Versions (plan files.md step 3) ----

const VERSION_COLS: &str = "file_id, number, content_type, size, sha256, uploaded_by, created_at";

/// Make new content the file's current version.
pub async fn add_version(
    pool: &SqlitePool,
    id: i64,
    content_type: &str,
    size: i64,
    sha256: &str,
    by: &str,
) -> Result<FileMeta, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current: i64 =
        sqlx::query_scalar("SELECT version FROM files WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    let number = current + 1;
    sqlx::query("INSERT INTO file_versions (file_id, number, content_type, size, sha256, uploaded_by) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(id)
        .bind(number)
        .bind(content_type)
        .bind(size)
        .bind(sha256)
        .bind(by)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE files SET content_type = ?, size = ?, sha256 = ?, version = ? WHERE id = ?")
        .bind(content_type)
        .bind(size)
        .bind(sha256)
        .bind(number)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    get_file(pool, id).await
}

/// Live documents (not attachment-only) whose name contains `q` (all
/// when empty), newest first.
pub async fn find_files(pool: &SqlitePool, q: &str, limit: i64) -> Result<Vec<FileMeta>, sqlx::Error> {
    let pattern = format!("%{}%", q.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM files WHERE deleted_at IS NULL AND attachment_only = 0 AND name LIKE ? ESCAPE '\\' ORDER BY created_at DESC, id DESC LIMIT ?"
    )))
    .bind(pattern)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// A file's versions, newest first.
pub async fn versions(pool: &SqlitePool, id: i64) -> Result<Vec<FileVersion>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {VERSION_COLS} FROM file_versions WHERE file_id = ? ORDER BY number DESC")))
        .bind(id)
        .fetch_all(pool)
        .await
}

pub async fn get_version(pool: &SqlitePool, id: i64, number: i64) -> Result<FileVersion, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {VERSION_COLS} FROM file_versions WHERE file_id = ? AND number = ?")))
        .bind(id)
        .bind(number)
        .fetch_one(pool)
        .await
}

// ---- Trash (plan files.md step 3) ----

/// Move a live file to the trash.
pub async fn trash(pool: &SqlitePool, id: i64, by: &str) -> Result<FileMeta, sqlx::Error> {
    let file = get_file(pool, id).await?;
    sqlx::query("UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ? WHERE id = ? AND deleted_at IS NULL")
        .bind(by)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(file)
}

/// A file in the trash, with when and by whom it was deleted.
pub async fn get_trashed(pool: &SqlitePool, id: i64) -> Result<(FileMeta, String, String), sqlx::Error> {
    let file: FileMeta =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FILE_COLS} FROM files WHERE id = ? AND deleted_at IS NOT NULL")))
            .bind(id)
            .fetch_one(pool)
            .await?;
    let (at, by): (String, String) =
        sqlx::query_as("SELECT deleted_at, deleted_by FROM files WHERE id = ?").bind(id).fetch_one(pool).await?;
    Ok((file, at, by))
}

/// Everything in the trash, most recently deleted first, with the day
/// each is removed for good.
pub async fn trashed(pool: &SqlitePool, days: i64) -> Result<Vec<TrashedFile>, sqlx::Error> {
    let files: Vec<FileMeta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM files WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC, id DESC"
    )))
    .fetch_all(pool)
    .await?;
    let rows: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, deleted_at, deleted_by, date(deleted_at, '+' || ? || ' days') FROM files WHERE deleted_at IS NOT NULL")
            .bind(days)
            .fetch_all(pool)
            .await?;
    let by_id: std::collections::HashMap<i64, (String, String, String)> = rows.into_iter().map(|(id, a, b, c)| (id, (a, b, c))).collect();
    Ok(files
        .into_iter()
        .filter_map(|file| {
            let (deleted_at, deleted_by, purge_on) = by_id.get(&file.id)?.clone();
            Some(TrashedFile { file, deleted_at, deleted_by, purge_on })
        })
        .collect())
}

pub async fn restore(pool: &SqlitePool, id: i64) -> Result<FileMeta, sqlx::Error> {
    get_trashed(pool, id).await?;
    sqlx::query("UPDATE files SET deleted_at = NULL, deleted_by = '' WHERE id = ?").bind(id).execute(pool).await?;
    get_file(pool, id).await
}

/// Files in the trash for longer than `days`.
pub async fn expired(pool: &SqlitePool, days: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM files WHERE deleted_at IS NOT NULL AND deleted_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ? || ' days')",
    )
    .bind(days)
    .fetch_all(pool)
    .await
}

/// Remove a file for good, with its versions and attachments. Returns
/// the contents no version refers to any more (the caller removes their
/// blobs).
pub async fn purge(pool: &SqlitePool, id: i64) -> Result<Vec<String>, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let shas: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT sha256 FROM file_versions WHERE file_id = ?").bind(id).fetch_all(&mut *tx).await?;
    let gone = sqlx::query("DELETE FROM files WHERE id = ?").bind(id).execute(&mut *tx).await?.rows_affected();
    if gone == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    let mut unused = Vec::new();
    for sha in shas {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file_versions WHERE sha256 = ?").bind(&sha).fetch_one(&mut *tx).await?;
        if n == 0 {
            unused.push(sha);
        }
    }
    tx.commit().await?;
    Ok(unused)
}

/// Whether any version uses this content already (its blob is stored).
pub async fn blob_known(pool: &SqlitePool, sha256: &str) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file_versions WHERE sha256 = ?").bind(sha256).fetch_one(pool).await?;
    Ok(n > 0)
}

/// Bytes stored: each distinct content once, old versions and the
/// trash included.
pub async fn used_bytes(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE(SUM(size), 0) FROM (SELECT sha256, MAX(size) AS size FROM file_versions GROUP BY sha256)")
        .fetch_one(pool)
        .await
}

pub async fn file_count(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM files WHERE deleted_at IS NULL").fetch_one(pool).await
}

// ---- Attachments (plan files.md step 2) ----

/// Link a live file to a record; true when it was not linked yet.
pub async fn attach(pool: &SqlitePool, file_id: i64, target: &Target, by: &str) -> Result<bool, sqlx::Error> {
    get_file(pool, file_id).await?;
    let n = sqlx::query("INSERT OR IGNORE INTO attachments (app, kind, record_id, file_id, attached_by) VALUES (?, ?, ?, ?, ?)")
        .bind(&target.app)
        .bind(&target.kind)
        .bind(target.id)
        .bind(file_id)
        .bind(by)
        .execute(pool)
        .await?
        .rows_affected();
    Ok(n > 0)
}

/// What [`detach`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detached {
    NotAttached,
    Unlinked,
    /// It was the last record of a file uploaded to records only: the
    /// file is in the trash and keeps the link.
    Trashed,
}

/// Take a live file off a record. One transaction, so two removals at
/// once can't leave an uploaded file without any record.
pub async fn detach(pool: &SqlitePool, file_id: i64, target: &Target, by: &str) -> Result<Detached, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let attachment_only: bool = sqlx::query_scalar("SELECT attachment_only FROM files WHERE id = ? AND deleted_at IS NULL")
        .bind(file_id)
        .fetch_one(&mut *tx)
        .await?;
    let (all, here): (i64, i64) =
        sqlx::query_as("SELECT COUNT(*), COALESCE(SUM(app = ? AND kind = ? AND record_id = ?), 0) FROM attachments WHERE file_id = ?")
            .bind(&target.app)
            .bind(&target.kind)
            .bind(target.id)
            .bind(file_id)
            .fetch_one(&mut *tx)
            .await?;
    if here == 0 {
        return Ok(Detached::NotAttached);
    }
    let done = if attachment_only && all == 1 {
        sqlx::query("UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ? WHERE id = ?")
            .bind(by)
            .bind(file_id)
            .execute(&mut *tx)
            .await?;
        Detached::Trashed
    } else {
        sqlx::query("DELETE FROM attachments WHERE app = ? AND kind = ? AND record_id = ? AND file_id = ?")
            .bind(&target.app)
            .bind(&target.kind)
            .bind(target.id)
            .bind(file_id)
            .execute(&mut *tx)
            .await?;
        Detached::Unlinked
    };
    tx.commit().await?;
    Ok(done)
}

// ---- Locked files (ADR 86) ----

/// Whether a write failed because the file is locked (the triggers of
/// migration 7).
pub fn is_locked_error(e: &sqlx::Error) -> bool {
    e.as_database_error().is_some_and(|e| e.message() == "the file is locked")
}

/// What [`lock`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    /// The file is not live or not on that record.
    NotAttached,
    /// Its content is not the one the record's app means.
    Changed,
    Locked,
    /// It was locked for that record before.
    Already,
}

/// Lock a live file for a record it is attached to. One transaction, so
/// the content can't change between the comparison and the lock.
pub async fn lock(pool: &SqlitePool, file_id: i64, target: &Target, sha256: &str, by: &str) -> Result<Lock, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let found: Option<(String, bool)> = sqlx::query_as(
        "SELECT files.sha256, a.locked_at IS NOT NULL FROM attachments a JOIN files ON files.id = a.file_id
         WHERE a.app = ? AND a.kind = ? AND a.record_id = ? AND a.file_id = ? AND files.deleted_at IS NULL",
    )
    .bind(&target.app)
    .bind(&target.kind)
    .bind(target.id)
    .bind(file_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((current, locked)) = found else {
        return Ok(Lock::NotAttached);
    };
    if current != sha256 {
        return Ok(Lock::Changed);
    }
    if locked {
        return Ok(Lock::Already);
    }
    sqlx::query(
        "UPDATE attachments SET locked_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), locked_by = ?
         WHERE app = ? AND kind = ? AND record_id = ? AND file_id = ?",
    )
    .bind(by)
    .bind(&target.app)
    .bind(&target.kind)
    .bind(target.id)
    .bind(file_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Lock::Locked)
}

/// The records of every file in the trash that was uploaded to a
/// record, as (file id, record).
pub async fn targets_in_trash(pool: &SqlitePool) -> Result<Vec<(i64, Target)>, sqlx::Error> {
    let rows: Vec<(i64, String, String, i64)> = sqlx::query_as(
        "SELECT a.file_id, a.app, a.kind, a.record_id FROM attachments a JOIN files f ON f.id = a.file_id
         WHERE f.deleted_at IS NOT NULL AND f.attachment_only = 1",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(file, app, kind, id)| (file, Target { app, kind, id })).collect())
}

/// The live files on a record, oldest attachment first.
pub async fn attachments_of(pool: &SqlitePool, target: &Target) -> Result<Vec<Attachment>, sqlx::Error> {
    let files: Vec<FileMeta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM attachments a JOIN files ON files.id = a.file_id
         WHERE a.app = ? AND a.kind = ? AND a.record_id = ? AND files.deleted_at IS NULL ORDER BY a.attached_at, files.id"
    )))
    .bind(&target.app)
    .bind(&target.kind)
    .bind(target.id)
    .fetch_all(pool)
    .await?;
    let meta: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT file_id, attached_by, attached_at FROM attachments WHERE app = ? AND kind = ? AND record_id = ?")
            .bind(&target.app)
            .bind(&target.kind)
            .bind(target.id)
            .fetch_all(pool)
            .await?;
    Ok(files
        .into_iter()
        .filter_map(|file| {
            let (_, by, at) = meta.iter().find(|m| m.0 == file.id)?.clone();
            Some(Attachment { target: target.clone(), file, attached_by: by, attached_at: at })
        })
        .collect())
}

/// The records a file is attached to.
pub async fn targets_of(pool: &SqlitePool, file_id: i64) -> Result<Vec<Target>, sqlx::Error> {
    let rows: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT app, kind, record_id FROM attachments WHERE file_id = ? ORDER BY attached_at, app, kind, record_id")
            .bind(file_id)
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().map(|(app, kind, id)| Target { app, kind, id }).collect())
}

// ---- Access (plan permissions.md step 2) ----

/// Replace a folder's own restriction (empty: none).
pub async fn set_folder_groups(pool: &SqlitePool, id: i64, groups: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM folder_groups WHERE folder_id = ?1").bind(id).execute(&mut *tx).await?;
    for g in groups {
        sqlx::query("INSERT OR IGNORE INTO folder_groups (folder_id, group_id) VALUES (?1, ?2)").bind(id).bind(g).execute(&mut *tx).await?;
    }
    tx.commit().await
}
