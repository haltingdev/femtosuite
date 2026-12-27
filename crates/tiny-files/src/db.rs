//! Database access: folders and file metadata.

use std::collections::{HashMap, HashSet};

use sqlx::{SqliteConnection, SqlitePool};
use tiny_files_api::*;

use crate::names::{self, Kind};

const FOLDER_COLS: &str = "id, parent_id, name, created_by, created_at";
/// The time and SHA-1 are the current version's, the only place they are
/// stored.
const FILE_COLS: &str = "files.id, files.folder_id, files.name, files.content_type, files.size, files.sha256, files.uploaded_by, \
     files.created_at, files.version, files.attachment_only, \
     (SELECT v.sha1 FROM file_versions v WHERE v.file_id = files.id AND v.number = files.version) AS sha1, \
     COALESCE((SELECT COALESCE(v.modified_at, v.created_at) FROM file_versions v \
               WHERE v.file_id = files.id AND v.number = files.version), files.created_at) AS modified_at, \
     EXISTS (SELECT 1 FROM attachments l WHERE l.file_id = files.id AND l.locked_at IS NOT NULL) AS locked";

// ---- Names (ADR 80) ----
//
// Every write that puts a name into a folder goes through here, inside
// a `begin_write` transaction, so two of them can't take the same name.

/// Why a file or folder was not put where it should go.
#[derive(Debug)]
pub enum PlaceError {
    /// The folder already holds something with that name.
    Taken,
    /// A folder can't go into itself or a folder below it.
    IntoItself,
    /// The folder it belongs in is in the trash itself.
    ParentInTrash,
    /// It holds a folder the person can't see.
    HoldsHidden,
    /// `RowNotFound`: the item or the folder is not there.
    Db(sqlx::Error),
}

impl From<sqlx::Error> for PlaceError {
    fn from(e: sqlx::Error) -> Self {
        PlaceError::Db(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Item {
    File(i64),
    Folder(i64),
}

/// The keys of all names in `parent` (`None`: the top level), without
/// `except`'s own. Files in the trash and those uploaded to a record
/// only are in no folder's list, so they take no name.
pub(crate) async fn taken(conn: &mut SqliteConnection, parent: Option<i64>, except: Option<Item>) -> Result<HashSet<String>, sqlx::Error> {
    let folders: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM folders WHERE parent_id IS ? AND deleted_at IS NULL")
        .bind(parent)
        .fetch_all(&mut *conn)
        .await?;
    let files: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM files WHERE folder_id IS ? AND deleted_at IS NULL AND attachment_only = 0")
            .bind(parent)
            .fetch_all(&mut *conn)
            .await?;
    let folders = folders.into_iter().map(|(id, name)| (Item::Folder(id), name));
    let files = files.into_iter().map(|(id, name)| (Item::File(id), name));
    Ok(folders.chain(files).filter(|(item, _)| Some(*item) != except).map(|(_, name)| names::key(&name)).collect())
}

/// `Taken` when `name` is in use in `parent` by anything but `except`.
pub(crate) async fn check_free(
    conn: &mut SqliteConnection,
    parent: Option<i64>,
    name: &str,
    except: Option<Item>,
) -> Result<(), PlaceError> {
    if taken(conn, parent, except).await?.contains(&names::key(name)) {
        return Err(PlaceError::Taken);
    }
    Ok(())
}

/// `RowNotFound` unless `parent` is the top level or a live folder.
async fn check_parent(conn: &mut SqliteConnection, parent: Option<i64>) -> Result<(), sqlx::Error> {
    if let Some(p) = parent {
        sqlx::query_scalar::<_, i64>("SELECT id FROM folders WHERE id = ? AND deleted_at IS NULL").bind(p).fetch_one(conn).await?;
    }
    Ok(())
}

/// A file or folder that got a number because its name was in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Numbered {
    pub kind: Kind,
    pub id: i64,
    pub from: String,
    pub to: String,
}

/// Which names have to change so that none is there twice in a folder.
/// Folders keep theirs before files, older ones before newer ones.
async fn duplicates(conn: &mut SqliteConnection) -> Result<Vec<Numbered>, sqlx::Error> {
    let folders: Vec<(i64, Option<i64>, String)> =
        sqlx::query_as("SELECT id, parent_id, name FROM folders WHERE deleted_at IS NULL ORDER BY id").fetch_all(&mut *conn).await?;
    let files: Vec<(i64, Option<i64>, String)> =
        sqlx::query_as("SELECT id, folder_id, name FROM files WHERE deleted_at IS NULL AND attachment_only = 0 ORDER BY id")
            .fetch_all(&mut *conn)
            .await?;
    let items: Vec<(Kind, i64, Option<i64>, String)> = folders
        .into_iter()
        .map(|(id, parent, name)| (Kind::Folder, id, parent, name))
        .chain(files.into_iter().map(|(id, parent, name)| (Kind::File, id, parent, name)))
        .collect();
    // All names first: a new number must not hit one that comes later.
    let mut in_use: HashMap<Option<i64>, HashSet<String>> = HashMap::new();
    for (_, _, parent, name) in &items {
        in_use.entry(*parent).or_default().insert(names::key(name));
    }
    let mut seen: HashSet<(Option<i64>, String)> = HashSet::new();
    let mut out = Vec::new();
    for (kind, id, parent, from) in items {
        if seen.insert((parent, names::key(&from))) {
            continue;
        }
        let here = in_use.entry(parent).or_default();
        let to = names::free(&from, kind, here);
        here.insert(names::key(&to));
        out.push(Numbered { kind, id, from, to });
    }
    Ok(out)
}

/// Number the names that are there twice in one folder: from before
/// names were unique, and from the previous release while it runs next
/// to this one during an update. The write lock is only taken when
/// there is something to do.
pub async fn number_duplicates(pool: &SqlitePool) -> Result<Vec<Numbered>, sqlx::Error> {
    if duplicates(&mut *pool.acquire().await?).await?.is_empty() {
        return Ok(Vec::new());
    }
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let changes = duplicates(&mut tx).await?;
    for c in &changes {
        let sql = match c.kind {
            Kind::File => "UPDATE files SET name = ? WHERE id = ?",
            Kind::Folder => "UPDATE folders SET name = ? WHERE id = ?",
        };
        sqlx::query(sql).bind(&c.to).bind(c.id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(changes)
}

// ---- Folders ----

/// A live folder (not in the trash).
pub async fn get_folder(pool: impl sqlx::SqliteExecutor<'_>, id: i64) -> Result<Folder, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// The folders in `parent` (`None`: the top level), by name.
pub async fn child_folders(pool: impl sqlx::SqliteExecutor<'_>, parent: Option<i64>) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLDER_COLS} FROM folders WHERE parent_id IS ? AND deleted_at IS NULL ORDER BY name COLLATE NOCASE, id"
    )))
    .bind(parent)
    .fetch_all(pool)
    .await
}

pub async fn all_folders(pool: &SqlitePool) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FOLDER_COLS} FROM folders WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE, id"
    )))
    .fetch_all(pool)
    .await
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

pub async fn create_folder(pool: &SqlitePool, input: &CreateFolder, by: &str) -> Result<Folder, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    check_parent(&mut tx, input.parent_id).await?;
    check_free(&mut tx, input.parent_id, input.name.trim(), None).await?;
    let id = sqlx::query("INSERT INTO folders (parent_id, name, created_by) VALUES (?, ?, ?)")
        .bind(input.parent_id)
        .bind(input.name.trim())
        .bind(by)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    tx.commit().await?;
    Ok(get_folder(pool, id).await?)
}

pub async fn rename_folder(pool: &SqlitePool, id: i64, name: &str) -> Result<Folder, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let parent: Option<i64> =
        sqlx::query_scalar("SELECT parent_id FROM folders WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    check_free(&mut tx, parent, name, Some(Item::Folder(id))).await?;
    sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(get_folder(pool, id).await?)
}

/// Put a folder, with everything in it, into `parent` (`None`: the top
/// level).
pub async fn move_folder(pool: &SqlitePool, id: i64, parent: Option<i64>) -> Result<Folder, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let name: String =
        sqlx::query_scalar("SELECT name FROM folders WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    check_parent(&mut tx, parent).await?;
    // The target and all folders above it. UNION (not UNION ALL) ends
    // even if the tree had a loop.
    let inside: bool = sqlx::query_scalar(
        "WITH RECURSIVE up(id) AS (
             SELECT ?1 UNION SELECT f.parent_id FROM folders f JOIN up ON f.id = up.id WHERE f.parent_id IS NOT NULL
         ) SELECT EXISTS (SELECT 1 FROM up WHERE id = ?2)",
    )
    .bind(parent)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if inside {
        return Err(PlaceError::IntoItself);
    }
    check_free(&mut tx, parent, &name, Some(Item::Folder(id))).await?;
    sqlx::query("UPDATE folders SET parent_id = ? WHERE id = ?").bind(parent).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(get_folder(pool, id).await?)
}

// ---- Files ----

/// A live file (not in the trash).
pub async fn get_file(pool: impl sqlx::SqliteExecutor<'_>, id: i64) -> Result<FileMeta, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FILE_COLS} FROM files WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// The files listed in a folder (`None`: the top level): live, and not
/// uploaded to a record only.
pub async fn files_in(pool: impl sqlx::SqliteExecutor<'_>, folder: Option<i64>) -> Result<Vec<FileMeta>, sqlx::Error> {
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
    pub sha1: Option<&'a str>,
    /// As [`normal_time`] gives it; `None`: now.
    pub modified_at: Option<&'a str>,
    pub uploaded_by: &'a str,
    pub attachment_only: bool,
}

/// A time as we store it (UTC, milliseconds); `None` when `raw` is not an
/// RFC 3339 time from 1970 on.
pub async fn normal_time(pool: &SqlitePool, raw: &str) -> Result<Option<String>, sqlx::Error> {
    let b = raw.as_bytes();
    // SQLite reads more than that ("now", a bare number, a date alone).
    let shaped = b.is_ascii()
        && !b.contains(&b' ')
        && (20..=40).contains(&b.len())
        && b.iter().zip(b"dddd-dd-ddTdd:dd:dd").all(|(c, want)| if *want == b'd' { c.is_ascii_digit() } else { c == want })
        && (b.ends_with(b"Z") || matches!(b[b.len() - 6], b'+' | b'-'));
    if !shaped || &raw[..4] < "1970" {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?)").bind(raw).fetch_one(pool).await
}

/// A new file with its first version. In a folder whose list already has
/// the name it gets a number ("offer (2).pdf"): the caller can tell from
/// the name that comes back. `RowNotFound` when the folder is gone by now.
pub async fn insert_file(pool: &SqlitePool, f: &NewFile<'_>) -> Result<FileMeta, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    check_parent(&mut tx, f.folder_id).await?;
    let name =
        if f.attachment_only { f.name.to_string() } else { names::free(f.name, Kind::File, &taken(&mut tx, f.folder_id, None).await?) };
    let id = sqlx::query(
        "INSERT INTO files (folder_id, name, content_type, size, sha256, uploaded_by, attachment_only) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(f.folder_id)
    .bind(name)
    .bind(f.content_type)
    .bind(f.size)
    .bind(f.sha256)
    .bind(f.uploaded_by)
    .bind(f.attachment_only)
    .execute(&mut *tx)
    .await?
    .last_insert_rowid();
    let version = NewVersion {
        content_type: f.content_type,
        size: f.size,
        sha256: f.sha256,
        sha1: f.sha1,
        modified_at: f.modified_at,
        uploaded_by: f.uploaded_by,
    };
    insert_version(&mut tx, id, 1, &version).await?;
    tx.commit().await?;
    get_file(pool, id).await
}

/// Put a live file into `folder` (`None`: the top level); it is listed
/// there from now on, also when it was uploaded to a record only.
pub async fn move_file(pool: &SqlitePool, id: i64, folder: Option<i64>) -> Result<FileMeta, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let name: String =
        sqlx::query_scalar("SELECT name FROM files WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    check_parent(&mut tx, folder).await?;
    check_free(&mut tx, folder, &name, Some(Item::File(id))).await?;
    sqlx::query("UPDATE files SET folder_id = ?, attachment_only = 0 WHERE id = ?").bind(folder).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(get_file(pool, id).await?)
}

/// Give a live file another name. One uploaded to a record only is in
/// no folder's list, so any name will do.
pub async fn rename_file(pool: &SqlitePool, id: i64, name: &str) -> Result<FileMeta, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let (folder, attachment_only): (Option<i64>, bool) =
        sqlx::query_as("SELECT folder_id, attachment_only FROM files WHERE id = ? AND deleted_at IS NULL")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    if !attachment_only {
        check_free(&mut tx, folder, name, Some(Item::File(id))).await?;
    }
    sqlx::query("UPDATE files SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(get_file(pool, id).await?)
}

// ---- Versions (plan files.md step 3) ----

const VERSION_COLS: &str =
    "file_id, number, content_type, size, sha256, sha1, uploaded_by, created_at, COALESCE(modified_at, created_at) AS modified_at";

pub struct NewVersion<'a> {
    pub content_type: &'a str,
    pub size: i64,
    pub sha256: &'a str,
    pub sha1: Option<&'a str>,
    /// As [`normal_time`] gives it; `None`: now.
    pub modified_at: Option<&'a str>,
    pub uploaded_by: &'a str,
}

pub(crate) async fn insert_version(conn: &mut SqliteConnection, file: i64, number: i64, v: &NewVersion<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO file_versions (file_id, number, content_type, size, sha256, sha1, modified_at, uploaded_by) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(file)
    .bind(number)
    .bind(v.content_type)
    .bind(v.size)
    .bind(v.sha256)
    .bind(v.sha1)
    .bind(v.modified_at)
    .bind(v.uploaded_by)
    .execute(conn)
    .await?;
    Ok(())
}

/// Make new content the file's current version.
pub async fn add_version(pool: &SqlitePool, id: i64, v: &NewVersion<'_>) -> Result<FileMeta, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current: i64 =
        sqlx::query_scalar("SELECT version FROM files WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    let number = current + 1;
    insert_version(&mut tx, id, number, v).await?;
    sqlx::query("UPDATE files SET content_type = ?, size = ?, sha256 = ?, version = ? WHERE id = ?")
        .bind(v.content_type)
        .bind(v.size)
        .bind(v.sha256)
        .bind(number)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    get_file(pool, id).await
}

/// Contents whose SHA-1 is not known yet.
pub async fn without_sha1(pool: &SqlitePool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT DISTINCT sha256 FROM file_versions WHERE sha1 IS NULL").fetch_all(pool).await
}

/// Note the SHA-1 of a content on every version that has it.
pub async fn set_sha1(pool: &SqlitePool, sha256: &str, sha1: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE file_versions SET sha1 = ? WHERE sha256 = ? AND sha1 IS NULL").bind(sha1).bind(sha256).execute(pool).await?;
    Ok(())
}

/// Live documents (not attachment-only) whose name contains `q` (all
/// when empty), newest first.
pub async fn find_files(pool: &SqlitePool, q: &str, limit: i64) -> Result<Vec<FileMeta>, sqlx::Error> {
    // Compared in Rust: SQLite's LIKE takes "Ü" and "ü" for two letters.
    let q = crate::names::key(q.trim());
    let mut files: Vec<FileMeta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM files WHERE deleted_at IS NULL AND attachment_only = 0 ORDER BY created_at DESC, id DESC LIMIT ?"
    )))
    .bind(if q.is_empty() { limit } else { -1 })
    .fetch_all(pool)
    .await?;
    files.retain(|f| crate::names::key(&f.name).contains(&q));
    files.truncate(usize::try_from(limit).unwrap_or(0));
    Ok(files)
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
    sqlx::query("UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ?, deleted_device = NULL WHERE id = ? AND deleted_at IS NULL")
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

/// The files that were deleted themselves (not with their folder), most
/// recently deleted first, with the day each is removed for good.
pub async fn trashed(pool: &SqlitePool, days: i64) -> Result<Vec<TrashedFile>, sqlx::Error> {
    let files: Vec<FileMeta> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {FILE_COLS} FROM files WHERE deleted_at IS NOT NULL AND trashed_with IS NULL ORDER BY deleted_at DESC, id DESC"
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

/// Take a file out of the trash, back into its folder. If its name is in
/// use there by now, it gets a number. When the folder is in the trash
/// itself, that one has to come back first: anywhere else the file could
/// be seen by others than before.
pub async fn restore(pool: &SqlitePool, id: i64) -> Result<FileMeta, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let (folder, attachment_only, name): (Option<i64>, bool, String) =
        sqlx::query_as("SELECT folder_id, attachment_only, name FROM files WHERE id = ? AND deleted_at IS NOT NULL")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    check_restorable(&mut tx, folder).await?;
    let name = if attachment_only { name } else { names::free(&name, Kind::File, &taken(&mut tx, folder, None).await?) };
    sqlx::query("UPDATE files SET deleted_at = NULL, deleted_by = '', trashed_with = NULL, name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(get_file(pool, id).await?)
}

/// `ParentInTrash` unless something can be put back into `parent`.
async fn check_restorable(conn: &mut SqliteConnection, parent: Option<i64>) -> Result<(), PlaceError> {
    check_parent(conn, parent).await.map_err(|e| match e {
        sqlx::Error::RowNotFound => PlaceError::ParentInTrash,
        e => e.into(),
    })
}

/// Files in the trash for longer than `days`; those deleted with a
/// folder go with it ([`expired_folders`]).
pub async fn expired(pool: &SqlitePool, days: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM files WHERE deleted_at IS NOT NULL AND trashed_with IS NULL
           AND deleted_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ? || ' days')",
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
    sqlx::query_scalar::<_, i64>("SELECT id FROM files WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
    let unused = remove_files(&mut tx, &[id]).await?;
    tx.commit().await?;
    Ok(unused)
}

/// Delete the rows of `files`; returns the contents no version refers to
/// any more.
pub(crate) async fn remove_files(conn: &mut SqliteConnection, files: &[i64]) -> Result<Vec<String>, sqlx::Error> {
    let mut shas: HashSet<String> = HashSet::new();
    for id in files {
        shas.extend(
            sqlx::query_scalar::<_, String>("SELECT DISTINCT sha256 FROM file_versions WHERE file_id = ?")
                .bind(id)
                .fetch_all(&mut *conn)
                .await?,
        );
        sqlx::query("DELETE FROM files WHERE id = ?").bind(id).execute(&mut *conn).await?;
    }
    let mut unused = Vec::new();
    for sha in shas {
        let used: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM file_versions WHERE sha256 = ?)").bind(&sha).fetch_one(&mut *conn).await?;
        if !used {
            unused.push(sha);
        }
    }
    Ok(unused)
}

// ---- Folders in the trash (ADR 81) ----

/// `id` and every folder below it, live or not, parents first, each with
/// whether it is live.
pub(crate) async fn folders_below(conn: &mut SqliteConnection, id: i64) -> Result<Vec<(i64, bool)>, sqlx::Error> {
    let rows: Vec<(i64, Option<i64>, bool)> =
        sqlx::query_as("SELECT id, parent_id, deleted_at IS NULL FROM folders").fetch_all(conn).await?;
    let mut children: HashMap<i64, Vec<(i64, bool)>> = HashMap::new();
    let mut out = Vec::new();
    for (folder, parent, live) in rows {
        if folder == id {
            out.push((folder, live));
        } else if let Some(p) = parent {
            children.entry(p).or_default().push((folder, live));
        }
    }
    let mut at = 0;
    while at < out.len() {
        // Taken out of the map, so this ends even if the tree had a loop.
        out.extend(children.remove(&out[at].0).unwrap_or_default());
        at += 1;
    }
    Ok(out)
}

/// Move a live folder to the trash with everything in it. `sees` says
/// which folders the person may see: nobody deletes what is hidden from
/// them (`HoldsHidden`). Returns how many files went along.
pub async fn trash_folder(pool: &SqlitePool, id: i64, by: &str, sees: impl Fn(i64) -> bool) -> Result<u64, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let files = trash_folder_on(&mut tx, id, by, None, sees).await?;
    tx.commit().await?;
    Ok(files)
}

/// [`trash_folder`] inside a transaction. `device`: the sync client's
/// device that deletes it.
pub(crate) async fn trash_folder_on(
    tx: &mut SqliteConnection,
    id: i64,
    by: &str,
    device: Option<i64>,
    sees: impl Fn(i64) -> bool,
) -> Result<u64, PlaceError> {
    let below = folders_below(tx, id).await?;
    if below.first().is_none_or(|(_, live)| !live) {
        return Err(sqlx::Error::RowNotFound.into());
    }
    let live: Vec<i64> = below.into_iter().filter(|(_, live)| *live).map(|(f, _)| f).collect();
    if live.iter().any(|f| !sees(*f)) {
        return Err(PlaceError::HoldsHidden);
    }
    let now: String = sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now')").fetch_one(&mut *tx).await?;
    let mut files = 0;
    for f in live {
        sqlx::query("UPDATE folders SET deleted_at = ?, deleted_by = ?, deleted_device = ?, trashed_with = ? WHERE id = ?")
            .bind(&now)
            .bind(by)
            .bind(device)
            .bind(id)
            .bind(f)
            .execute(&mut *tx)
            .await?;
        files +=
            sqlx::query("UPDATE files SET deleted_at = ?, deleted_by = ?, deleted_device = ?, trashed_with = ? WHERE folder_id = ? AND deleted_at IS NULL")
                .bind(&now)
                .bind(by)
                .bind(device)
                .bind(id)
                .bind(f)
                .execute(&mut *tx)
                .await?
                .rows_affected();
    }
    Ok(files)
}

/// A folder that was deleted itself (not with one above it).
pub async fn get_trashed_folder(pool: &SqlitePool, id: i64) -> Result<Folder, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders WHERE id = ? AND trashed_with = id")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// The folders that were deleted themselves, most recently deleted first.
/// Counts and sizes only what `sees` allows.
pub async fn trashed_folders(pool: &SqlitePool, days: i64, sees: impl Fn(i64) -> bool) -> Result<Vec<TrashedFolder>, sqlx::Error> {
    let folders: Vec<Folder> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {FOLDER_COLS} FROM folders WHERE trashed_with = id"))).fetch_all(pool).await?;
    let rows: Vec<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, deleted_at, deleted_by, date(deleted_at, '+' || ? || ' days') FROM folders WHERE trashed_with = id")
            .bind(days)
            .fetch_all(pool)
            .await?;
    let mut when: HashMap<i64, (String, String, String)> = rows.into_iter().map(|(id, a, b, c)| (id, (a, b, c))).collect();
    let contents: Vec<(i64, i64, i64)> =
        sqlx::query_as("SELECT trashed_with, folder_id, size FROM files WHERE trashed_with IS NOT NULL AND folder_id IS NOT NULL")
            .fetch_all(pool)
            .await?;
    let mut sums: HashMap<i64, (i64, i64)> = HashMap::new();
    for (with, folder, size) in contents {
        if sees(folder) {
            let sum = sums.entry(with).or_default();
            *sum = (sum.0 + 1, sum.1 + size);
        }
    }
    let mut out: Vec<TrashedFolder> = folders
        .into_iter()
        .filter(|f| sees(f.id))
        .filter_map(|folder| {
            let (deleted_at, deleted_by, purge_on) = when.remove(&folder.id)?;
            let (files, size) = sums.get(&folder.id).copied().unwrap_or_default();
            Some(TrashedFolder { folder, files, size, deleted_at, deleted_by, purge_on })
        })
        .collect();
    out.sort_by(|a, b| (&b.deleted_at, b.folder.id).cmp(&(&a.deleted_at, a.folder.id)));
    Ok(out)
}

/// Take a folder out of the trash with all that went in with it. If its
/// name is in use by now, it gets a number; see [`restore`] for a parent
/// that is in the trash.
pub async fn restore_folder(pool: &SqlitePool, id: i64) -> Result<Folder, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let (parent, name): (Option<i64>, String) =
        sqlx::query_as("SELECT parent_id, name FROM folders WHERE id = ? AND trashed_with = id").bind(id).fetch_one(&mut *tx).await?;
    check_restorable(&mut tx, parent).await?;
    let name = names::free(&name, Kind::Folder, &taken(&mut tx, parent, None).await?);
    // Folders first: a live file is never in a folder in the trash.
    sqlx::query("UPDATE folders SET deleted_at = NULL, deleted_by = '', trashed_with = NULL WHERE trashed_with = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE files SET deleted_at = NULL, deleted_by = '', trashed_with = NULL WHERE trashed_with = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(get_folder(pool, id).await?)
}

/// Folders in the trash for longer than `days`, oldest first.
pub async fn expired_folders(pool: &SqlitePool, days: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM folders WHERE trashed_with = id AND deleted_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-' || ? || ' days')
         ORDER BY deleted_at, id",
    )
    .bind(days)
    .fetch_all(pool)
    .await
}

/// Remove a folder in the trash for good, with everything in it, also
/// what was in the trash before it. Returns the contents no version
/// refers to any more, as [`purge`].
pub async fn purge_folder(pool: &SqlitePool, id: i64, sees: impl Fn(i64) -> bool) -> Result<Vec<String>, PlaceError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM folders WHERE id = ? AND trashed_with = id").bind(id).fetch_one(&mut *tx).await?;
    let below = folders_below(&mut tx, id).await?;
    if below.iter().any(|(f, _)| !sees(*f)) {
        return Err(PlaceError::HoldsHidden);
    }
    let mut files = Vec::new();
    for (f, _) in &below {
        files.extend(sqlx::query_scalar::<_, i64>("SELECT id FROM files WHERE folder_id = ?").bind(f).fetch_all(&mut *tx).await?);
    }
    let unused = remove_files(&mut tx, &files).await?;
    for (f, _) in below.iter().rev() {
        sqlx::query("DELETE FROM folders WHERE id = ?").bind(f).execute(&mut *tx).await?;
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
pub async fn used_bytes(pool: impl sqlx::SqliteExecutor<'_>) -> Result<i64, sqlx::Error> {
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
        sqlx::query(
            "UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ?, deleted_device = NULL WHERE id = ?",
        )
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
/// migration 8).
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
        sqlx::query_as("SELECT app, kind, record_id FROM attachments WHERE file_id = ? ORDER BY attached_at, rowid")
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
