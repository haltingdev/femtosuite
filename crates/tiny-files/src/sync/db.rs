//! What a path means, and the writes of a sync client. Each write is one
//! transaction from finding the path to the last change.

use sqlx::{SqliteConnection, SqlitePool};
use tiny_core::access::Tree;
use unicode_normalization::UnicodeNormalization;

use super::{Refused, Who};
use crate::db::{self, NewVersion, PlaceError};
use crate::names;
use crate::upload::Staged;

/// How long an upload and the delete after it are taken for the two
/// halves of a rename, and single deletes for parts of one folder. A sync
/// of many files takes a while between the two.
const TOGETHER: &str = "-1 hour";
/// How long after a failed upload its path is not deleted (S10).
const AFTER_FAILURE: &str = "-1 minute";

/// A file or folder, `Folder(None)` being the top level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    File(i64),
    Folder(Option<i64>),
}

/// How names are compared.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// As the client wrote it, in either Unicode form.
    Exact,
    /// Upper and lower case make no difference (ADR 80).
    Any,
}

fn same(a: &str, b: &str, how: Spelling) -> bool {
    match how {
        Spelling::Exact => a == b || a.nfc().eq(b.nfc()),
        Spelling::Any => names::key(a) == names::key(b),
    }
}

/// What the person sees under `name` in a folder they see.
async fn child(
    conn: &mut SqliteConnection,
    tree: &Tree,
    who: &Who,
    parent: Option<i64>,
    name: &str,
    how: Spelling,
) -> Result<Option<Item>, sqlx::Error> {
    for f in db::child_folders(&mut *conn, parent).await? {
        if same(&f.name, name, how) && tree.visible(&who.viewer, Some(f.id)) {
            return Ok(Some(Item::Folder(Some(f.id))));
        }
    }
    let files: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, name FROM files WHERE folder_id IS ? AND deleted_at IS NULL AND attachment_only = 0")
            .bind(parent)
            .fetch_all(conn)
            .await?;
    Ok(files.into_iter().find(|(_, n)| same(n, name, how)).map(|(id, _)| Item::File(id)))
}

async fn walk(conn: &mut SqliteConnection, tree: &Tree, who: &Who, path: &[String], how: Spelling) -> Result<Option<Item>, sqlx::Error> {
    if !tree.visible(&who.viewer, None) {
        return Ok(None);
    }
    let mut at = Item::Folder(None);
    for name in path {
        let Item::Folder(folder) = at else { return Ok(None) };
        match child(conn, tree, who, folder, name, how).await? {
            Some(item) => at = item,
            None => return Ok(None),
        }
    }
    Ok(Some(at))
}

/// What is at `path`, as far as the person sees it.
pub async fn find(conn: &mut SqliteConnection, tree: &Tree, who: &Who, path: &[String]) -> Result<Option<Item>, sqlx::Error> {
    walk(conn, tree, who, path, Spelling::Exact).await
}

/// The folder a path is in, and the last name of the path, which must be
/// one we would store as it is: a name that comes back different from a
/// list looks like another file to the client.
async fn place<'a>(conn: &mut SqliteConnection, tree: &Tree, who: &Who, path: &'a [String]) -> Result<(Option<i64>, &'a str), Refused> {
    let (name, above) = path.split_last().ok_or(Refused::Forbidden("this is the top level"))?;
    if tiny_files_api::check_name(name).is_err() || name.trim() != name {
        return Err(Refused::Bad("tiny files can't store this name"));
    }
    match find(conn, tree, who, above).await? {
        Some(Item::Folder(folder)) => Ok((folder, name)),
        _ => Err(Refused::NoParent),
    }
}

// ---- Files ----

/// What an upload did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    Added(i64),
    Version(i64, i64),
    /// The content was there already: only its time was set (S12).
    Unchanged(i64),
    /// The same content under a name that differs in upper and lower case
    /// only (S11).
    Renamed(i64),
}

/// A content that is to be a file's, and its time (`None`: now).
pub struct Content<'a> {
    pub content_type: &'a str,
    pub size: i64,
    pub sha256: &'a str,
    pub sha1: Option<&'a str>,
    pub modified_at: Option<&'a str>,
}

impl<'a> Content<'a> {
    pub fn of(staged: &'a Staged, modified_at: Option<&'a str>) -> Self {
        Self { content_type: &staged.content_type, size: staged.size, sha256: &staged.sha256, sha1: Some(&staged.sha1), modified_at }
    }
}

const NAME_IN_USE: Refused = Refused::Conflict("the name is in use in this folder");

/// Before the content is read: whether [`put`] would refuse it anyway.
/// `sha1`: what the client says about the content.
pub async fn check_put(pool: &SqlitePool, who: &Who, path: &[String], sha1: Option<&str>) -> Result<(), Refused> {
    let mut tx = pool.begin().await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let (parent, name) = place(&mut tx, &tree, who, path).await?;
    match child(&mut tx, &tree, who, parent, name, Spelling::Exact).await? {
        Some(Item::File(_)) => return Ok(()),
        Some(Item::Folder(_)) => return Err(Refused::Conflict("a folder has this name")),
        None => {}
    }
    match child(&mut tx, &tree, who, parent, name, Spelling::Any).await? {
        Some(Item::File(id)) => match (sha1, db::get_file(&mut *tx, id).await?.sha1) {
            (Some(new), Some(old)) if !new.eq_ignore_ascii_case(&old) => Err(NAME_IN_USE),
            _ => Ok(()),
        },
        Some(Item::Folder(_)) => Err(NAME_IN_USE),
        // Perhaps something the person can't see.
        None => Ok(db::check_free(&mut tx, parent, name, None).await?),
    }
}

/// Put `content` at `path`: a new file, or a new version of the one that
/// is there (S6).
pub async fn put(pool: &SqlitePool, who: &Who, path: &[String], content: &Content<'_>) -> Result<Put, Refused> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let (parent, name) = place(&mut tx, &tree, who, path).await?;
    let done = put_on(&mut tx, &tree, who, parent, name, content).await?;
    tx.commit().await?;
    Ok(done)
}

async fn put_on(
    tx: &mut SqliteConnection,
    tree: &Tree,
    who: &Who,
    parent: Option<i64>,
    name: &str,
    content: &Content<'_>,
) -> Result<Put, Refused> {
    let version = NewVersion {
        content_type: content.content_type,
        size: content.size,
        sha256: content.sha256,
        sha1: content.sha1,
        modified_at: content.modified_at,
        uploaded_by: &who.label,
    };
    let file = match child(tx, tree, who, parent, name, Spelling::Exact).await? {
        Some(Item::Folder(_)) => return Err(Refused::Conflict("a folder has this name")),
        Some(Item::File(id)) => Some((id, false)),
        None => match child(tx, tree, who, parent, name, Spelling::Any).await? {
            Some(Item::File(id)) => Some((id, true)),
            _ => None,
        },
    };
    if let Some((id, other_case)) = file {
        let current = db::get_file(&mut *tx, id).await?;
        let unchanged = current.sha256 == content.sha256;
        if other_case && !unchanged {
            return Err(NAME_IN_USE);
        }
        if other_case {
            sqlx::query("UPDATE files SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
        }
        if unchanged {
            set_time(tx, id, content.modified_at).await?;
            return Ok(if other_case { Put::Renamed(id) } else { Put::Unchanged(id) });
        }
        let number = current.version + 1;
        db::insert_version(tx, id, number, &version).await?;
        sqlx::query("UPDATE files SET content_type = ?, size = ?, sha256 = ?, version = ? WHERE id = ?")
            .bind(content.content_type)
            .bind(content.size)
            .bind(content.sha256)
            .bind(number)
            .bind(id)
            .execute(tx)
            .await?;
        return Ok(Put::Version(id, number));
    }
    db::check_free(tx, parent, name, None).await?;
    let id =
        sqlx::query("INSERT INTO files (folder_id, name, content_type, size, sha256, uploaded_by, device_id) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(parent)
            .bind(name)
            .bind(content.content_type)
            .bind(content.size)
            .bind(content.sha256)
            .bind(&who.label)
            .bind(who.device_id)
            .execute(&mut *tx)
            .await?
            .last_insert_rowid();
    db::insert_version(tx, id, 1, &version).await?;
    Ok(Put::Added(id))
}

/// Set when a file's current content was changed; `None`: leave it.
async fn set_time(tx: &mut SqliteConnection, id: i64, modified_at: Option<&str>) -> Result<(), sqlx::Error> {
    let Some(at) = modified_at else { return Ok(()) };
    sqlx::query("UPDATE file_versions SET modified_at = ?1 WHERE file_id = ?2 AND number = (SELECT version FROM files WHERE id = ?2)")
        .bind(at)
        .bind(id)
        .execute(tx)
        .await?;
    Ok(())
}

/// `PROPPATCH`: false for a folder, whose time we don't keep.
pub async fn touch(pool: &SqlitePool, who: &Who, path: &[String], modified_at: &str) -> Result<bool, Refused> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let Item::File(id) = find(&mut tx, &tree, who, path).await?.ok_or(Refused::NotFound)? else {
        return Ok(false);
    };
    set_time(&mut tx, id, Some(modified_at)).await?;
    tx.commit().await?;
    Ok(true)
}

/// Seconds since 1970 as we store a time; `None` when out of range.
pub async fn stored_time(pool: &SqlitePool, seconds: i64) -> Result<Option<String>, sqlx::Error> {
    // To the end of the year 9999.
    if !(0..=253_402_300_799).contains(&seconds) {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?, 'unixepoch')").bind(seconds).fetch_one(pool).await
}

// ---- Folders ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mkcol {
    Created(i64),
    /// It was there under a name that differs in upper and lower case only.
    Renamed(i64),
}

pub async fn mkcol(pool: &SqlitePool, who: &Who, path: &[String]) -> Result<Mkcol, Refused> {
    use axum::http::StatusCode;
    const THERE: Refused = Refused::Status(StatusCode::METHOD_NOT_ALLOWED, "it is there already");
    if path.is_empty() {
        return Err(THERE);
    }
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let (parent, name) = place(&mut tx, &tree, who, path).await?;
    if child(&mut tx, &tree, who, parent, name, Spelling::Exact).await?.is_some() {
        return Err(THERE);
    }
    let done = match child(&mut tx, &tree, who, parent, name, Spelling::Any).await? {
        Some(Item::Folder(Some(id))) => {
            sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
            Mkcol::Renamed(id)
        }
        _ => {
            db::check_free(&mut tx, parent, name, None).await?;
            let id = sqlx::query("INSERT INTO folders (parent_id, name, created_by, device_id) VALUES (?, ?, ?, ?)")
                .bind(parent)
                .bind(name)
                .bind(&who.label)
                .bind(who.device_id)
                .execute(&mut *tx)
                .await?
                .last_insert_rowid();
            Mkcol::Created(id)
        }
    };
    tx.commit().await?;
    Ok(done)
}

// ---- Deleting ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// Nothing was done, on purpose (S10, S11).
    Ignored,
    FileTrashed(i64),
    /// With how many files, those deleted one by one before included.
    FolderTrashed(i64, u64),
    /// The second half of a rename: it is at its new place now (S9).
    FileMoved(i64),
    FolderMoved(i64),
}

pub async fn delete(pool: &SqlitePool, who: &Who, path: &[String]) -> Result<Deleted, Refused> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let done = delete_on(&mut tx, who, path).await?;
    tx.commit().await?;
    Ok(done)
}

async fn delete_on(tx: &mut SqliteConnection, who: &Who, path: &[String]) -> Result<Deleted, Refused> {
    if path.is_empty() {
        return Err(Refused::Forbidden("this is the top level"));
    }
    // The client clears away what it thinks its failed upload left. That
    // is the file as it was before (S10).
    let failed = sqlx::query(
        "DELETE FROM sync_uploads WHERE device_id = ? AND path = ?
           AND (failed_at IS NULL OR failed_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?))",
    )
    .bind(who.device_id)
    .bind(path.join("/"))
    .bind(AFTER_FAILURE)
    .execute(&mut *tx)
    .await?;
    if failed.rows_affected() > 0 {
        return Ok(Deleted::Ignored);
    }
    let tree = crate::access::load_on(tx).await?;
    match find(tx, &tree, who, path).await? {
        Some(Item::File(id)) => delete_file(tx, &tree, who, id).await,
        Some(Item::Folder(Some(id))) => delete_folder(tx, &tree, who, id).await,
        Some(Item::Folder(None)) => Err(Refused::Forbidden("this is the top level")),
        // The old spelling of what has the new one by now (S11).
        None if walk(tx, &tree, who, path, Spelling::Any).await?.is_some() => Ok(Deleted::Ignored),
        None => Err(Refused::NotFound),
    }
}

async fn delete_file(tx: &mut SqliteConnection, tree: &Tree, who: &Who, id: i64) -> Result<Deleted, Refused> {
    if let Some((new, folder, name)) = uploaded_again(tx, tree, who, id).await? {
        // The old file goes to the new one's place and keeps its number,
        // versions, attachments and links.
        let modified: Option<String> = sqlx::query_scalar("SELECT modified_at FROM file_versions WHERE file_id = ? AND number = 1")
            .bind(new)
            .fetch_one(&mut *tx)
            .await?;
        db::remove_files(tx, &[new]).await?;
        sqlx::query("UPDATE files SET moved_from = folder_id, folder_id = ?, name = ? WHERE id = ?")
            .bind(folder)
            .bind(name)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        set_time(tx, id, modified.as_deref()).await?;
        return Ok(Deleted::FileMoved(id));
    }
    sqlx::query("UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ?, deleted_device = ? WHERE id = ?")
        .bind(&who.label)
        .bind(who.device_id)
        .bind(id)
        .execute(tx)
        .await?;
    Ok(Deleted::FileTrashed(id))
}

/// The file this device just uploaded with the same content, if it is
/// nothing but that upload: the other half of a rename (S9). Among
/// several, the one whose name and folder fit best.
async fn uploaded_again(
    tx: &mut SqliteConnection,
    tree: &Tree,
    who: &Who,
    id: i64,
) -> Result<Option<(i64, Option<i64>, String)>, sqlx::Error> {
    let candidates: Vec<(i64, Option<i64>, String, i64)> = sqlx::query_as(
        "SELECT n.id, n.folder_id, n.name,
                4 * (n.name = o.name)
              + 2 * (nf.name IS of.name)
              + 1 * EXISTS (SELECT 1 FROM files m WHERE m.moved_from = o.folder_id AND m.folder_id = n.folder_id) AS fits
         FROM files o JOIN files n ON n.sha256 = o.sha256
              LEFT JOIN folders of ON of.id = o.folder_id LEFT JOIN folders nf ON nf.id = n.folder_id
         WHERE o.id = ?1 AND n.id > o.id AND n.device_id = ?2 AND n.version = 1 AND n.deleted_at IS NULL AND n.attachment_only = 0
           AND n.moved_from IS NULL AND n.created_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?3)
           AND NOT EXISTS (SELECT 1 FROM attachments a WHERE a.file_id = n.id)
         ORDER BY fits DESC, n.id DESC",
    )
    .bind(id)
    .bind(who.device_id)
    .bind(TOGETHER)
    .fetch_all(tx)
    .await?;
    Ok(candidates.into_iter().find(|(_, folder, ..)| tree.visible(&who.viewer, *folder)).map(|(id, folder, name, _)| (id, folder, name)))
}

async fn delete_folder(tx: &mut SqliteConnection, tree: &Tree, who: &Who, id: i64) -> Result<Deleted, Refused> {
    if let Some(new) = moved_to(tx, tree, who, id).await? {
        take_place(tx, id, new).await?;
        return Ok(Deleted::FolderMoved(id));
    }
    let files = db::trash_folder_on(tx, id, &who.label, Some(who.device_id), |f| tree.visible(&who.viewer, Some(f))).await?;
    // The client deletes a folder file by file and the empty folder last.
    // In the trash it is one thing again, and comes back as one (ADR 81).
    let before = sqlx::query(
        "UPDATE files SET trashed_with = ?1, deleted_at = (SELECT deleted_at FROM folders WHERE id = ?1)
         WHERE folder_id = ?1 AND deleted_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2) AND trashed_with IS NULL AND deleted_device = ?3",
    )
    .bind(id)
    .bind(TOGETHER)
    .bind(who.device_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    let folders: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM folders WHERE parent_id = ? AND trashed_with = id
           AND deleted_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?) AND deleted_device = ?",
    )
    .bind(id)
    .bind(TOGETHER)
    .bind(who.device_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut below = 0;
    for f in folders {
        for (table, count) in [("files", true), ("folders", false)] {
            let sql = format!(
                "UPDATE {table} SET trashed_with = ?1, deleted_at = (SELECT deleted_at FROM folders WHERE id = ?1) WHERE trashed_with = ?2"
            );
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(id).bind(f).execute(&mut *tx).await?.rows_affected();
            below += if count { rows } else { 0 };
        }
    }
    Ok(Deleted::FolderTrashed(id, files + before + below))
}

/// The folder this device made for what was in folder `id`: a renamed
/// folder arrives as a new one, whose files take over the old ones one by
/// one ([`delete_file`]), and then the old one is deleted. `None` while
/// something the person sees is still in the old one.
async fn moved_to(tx: &mut SqliteConnection, tree: &Tree, who: &Who, id: i64) -> Result<Option<i64>, sqlx::Error> {
    if !db::files_in(&mut *tx, Some(id)).await?.is_empty()
        || db::child_folders(&mut *tx, Some(id)).await?.iter().any(|f| tree.visible(&who.viewer, Some(f.id)))
    {
        return Ok(None);
    }
    // Where most of it went. A restriction somebody set on the new folder
    // in the meantime counts more than the old one's.
    let new: Option<i64> = sqlx::query_scalar(
        "WITH went(folder) AS (
             SELECT folder_id FROM files WHERE moved_from = ?1 AND deleted_at IS NULL
             UNION ALL SELECT parent_id FROM folders WHERE moved_from = ?1 AND deleted_at IS NULL
         )
         SELECT f.id FROM went JOIN folders f ON f.id = went.folder
         WHERE f.deleted_at IS NULL AND f.device_id = ?2 AND f.moved_from IS NULL AND f.id > ?1
           AND f.created_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?3)
           AND NOT EXISTS (SELECT 1 FROM folder_groups g WHERE g.folder_id = f.id)
         GROUP BY f.id ORDER BY COUNT(*) DESC, f.id LIMIT 1",
    )
    .bind(id)
    .bind(who.device_id)
    .bind(TOGETHER)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(new) = new.filter(|n| tree.visible(&who.viewer, Some(*n))) else { return Ok(None) };
    // Moved into itself ("a" to "a/b"): two folders after all.
    Ok((!db::folders_below(tx, id).await?.iter().any(|(f, _)| *f == new)).then_some(new))
}

/// Folder `old` goes to the place of `new` and takes in what is there. It
/// keeps its number, who may see it, and its part of the trash.
async fn take_place(tx: &mut SqliteConnection, old: i64, new: i64) -> Result<(), sqlx::Error> {
    let (parent, name): (Option<i64>, String) =
        sqlx::query_as("SELECT parent_id, name FROM folders WHERE id = ?").bind(new).fetch_one(&mut *tx).await?;
    for sql in [
        "UPDATE files SET folder_id = ?1 WHERE folder_id = ?2",
        "UPDATE folders SET parent_id = ?1 WHERE parent_id = ?2",
        // What moved into the new folder did not leave the old one.
        "UPDATE files SET moved_from = NULL WHERE moved_from = ?1 AND ?2 > 0",
        "UPDATE folders SET moved_from = NULL WHERE moved_from = ?1 AND ?2 > 0",
    ] {
        sqlx::query(sql).bind(old).bind(new).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM folders WHERE id = ?").bind(new).execute(&mut *tx).await?;
    sqlx::query("UPDATE folders SET moved_from = parent_id, parent_id = ?, name = ? WHERE id = ?")
        .bind(parent)
        .bind(name)
        .bind(old)
        .execute(tx)
        .await?;
    Ok(())
}

// ---- Moving and copying ----

/// Move what is at `from` to `to`. What is there goes to the trash, or
/// with `overwrite` off the move is refused. True: something was there.
pub async fn relocate(pool: &SqlitePool, who: &Who, from: &[String], to: &[String], overwrite: bool) -> Result<(Item, bool), Refused> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let item = find(&mut tx, &tree, who, from).await?.ok_or(Refused::NotFound)?;
    if item == Item::Folder(None) {
        return Err(Refused::Forbidden("this is the top level"));
    }
    let (parent, name) = place(&mut tx, &tree, who, to).await?;
    if let Item::Folder(Some(id)) = item {
        let below = db::folders_below(&mut tx, id).await?;
        if parent.is_some_and(|p| below.iter().any(|(f, _)| *f == p)) {
            return Err(PlaceError::IntoItself.into());
        }
    }
    let there = child(&mut tx, &tree, who, parent, name, Spelling::Exact).await?.filter(|i| *i != item);
    if let Some(there) = there {
        make_room(&mut tx, &tree, who, there, item, overwrite).await?;
    }
    let (table, column, id, key) = match item {
        Item::File(id) => ("files", "folder_id", id, db::Item::File(id)),
        Item::Folder(id) => ("folders", "parent_id", id.unwrap_or_default(), db::Item::Folder(id.unwrap_or_default())),
    };
    db::check_free(&mut tx, parent, name, Some(key)).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE {table} SET {column} = ?, name = ? WHERE id = ?")))
        .bind(parent)
        .bind(name)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((item, there.is_some()))
}

async fn make_room(tx: &mut SqliteConnection, tree: &Tree, who: &Who, there: Item, coming: Item, overwrite: bool) -> Result<(), Refused> {
    if !overwrite {
        return Err(Refused::Status(axum::http::StatusCode::PRECONDITION_FAILED, "something is there already"));
    }
    match there {
        Item::File(id) => {
            sqlx::query("UPDATE files SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ? WHERE id = ?")
                .bind(&who.label)
                .bind(id)
                .execute(tx)
                .await?;
        }
        Item::Folder(id) => {
            let id = id.ok_or(Refused::Forbidden("this is the top level"))?;
            // Not when it holds what is on its way there.
            let below = db::folders_below(tx, id).await?;
            let holds = match coming {
                Item::Folder(c) => below.iter().any(|(f, _)| Some(*f) == c),
                Item::File(f) => db::get_file(&mut *tx, f).await?.folder_id.is_some_and(|p| below.iter().any(|(f, _)| *f == p)),
            };
            if holds {
                return Err(Refused::Conflict("it holds what is to be moved"));
            }
            db::trash_folder_on(tx, id, &who.label, None, |f| tree.visible(&who.viewer, Some(f))).await?;
        }
    }
    Ok(())
}

/// Copy a file. An existing one gets a new version, as with [`put`].
pub async fn copy(pool: &SqlitePool, who: &Who, from: &[String], to: &[String], overwrite: bool) -> Result<Put, Refused> {
    use axum::http::StatusCode;
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let id = match find(&mut tx, &tree, who, from).await? {
        Some(Item::File(id)) => id,
        Some(Item::Folder(_)) => return Err(Refused::Status(StatusCode::NOT_IMPLEMENTED, "only files can be copied")),
        None => return Err(Refused::NotFound),
    };
    let (parent, name) = place(&mut tx, &tree, who, to).await?;
    if !overwrite && child(&mut tx, &tree, who, parent, name, Spelling::Exact).await?.is_some() {
        return Err(Refused::Status(StatusCode::PRECONDITION_FAILED, "something is there already"));
    }
    let f = db::get_file(&mut *tx, id).await?;
    let content = Content {
        content_type: &f.content_type,
        size: f.size,
        sha256: &f.sha256,
        sha1: f.sha1.as_deref(),
        modified_at: Some(&f.modified_at),
    };
    let done = put_on(&mut tx, &tree, who, parent, name, &content).await?;
    tx.commit().await?;
    Ok(done)
}

// ---- Uploads that failed (S10) ----

/// An upload to a path, noted as failed unless [`done`](Self::done) is
/// called: also when the client hangs up and the request is dropped.
pub struct Running {
    pool: SqlitePool,
    device_id: i64,
    path: String,
    ended: bool,
}

impl Running {
    pub async fn start(pool: &SqlitePool, who: &Who, path: &[String]) -> Result<Self, sqlx::Error> {
        let path = path.join("/");
        sqlx::query("INSERT OR REPLACE INTO sync_uploads (device_id, path) VALUES (?, ?)")
            .bind(who.device_id)
            .bind(&path)
            .execute(pool)
            .await?;
        Ok(Self { pool: pool.clone(), device_id: who.device_id, path, ended: false })
    }

    pub async fn done(mut self) -> Result<(), sqlx::Error> {
        self.ended = true;
        sqlx::query("DELETE FROM sync_uploads WHERE device_id = ? AND path = ?")
            .bind(self.device_id)
            .bind(&self.path)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.ended {
            return;
        }
        let (pool, device_id, path) = (self.pool.clone(), self.device_id, std::mem::take(&mut self.path));
        // A row without a time counts as failed too, so nothing depends
        // on this being written before the client's next call.
        tokio::spawn(async move {
            let _ =
                sqlx::query("UPDATE sync_uploads SET failed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE device_id = ? AND path = ?")
                    .bind(device_id)
                    .bind(path)
                    .execute(&pool)
                    .await;
        });
    }
}

/// Forget uploads that began more than a day ago.
pub async fn forget_uploads(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sync_uploads WHERE started_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-1 day')").execute(pool).await?;
    Ok(())
}
