//! Database queries for tiny-wiki. Pool setup lives in `tiny_core::db`.

use std::collections::HashSet;

use sqlx::{Sqlite, SqlitePool, Transaction};
use tiny_wiki_api::*;

/// Days a deleted page stays in the trash.
pub const TRASH_DAYS: i64 = 30;

const PAGE_COLS: &str = "id, parent_id, title, slug, body, is_template, revision_id, created_at, updated_at, updated_by";
const SUMMARY_COLS: &str = "id, parent_id, title, slug, is_template, updated_at, updated_by";

/// Why a save did not happen.
#[derive(Debug)]
pub enum SaveError {
    /// The page changed since the edit started; carries the current page.
    Conflict(Box<Page>),
    /// The chosen parent is the page itself or one of its descendants.
    ParentCycle,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SaveError {
    fn from(e: sqlx::Error) -> Self {
        SaveError::Db(e)
    }
}

// ---- Reading ----

pub async fn list_pages(pool: &SqlitePool) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL ORDER BY title COLLATE NOCASE")))
        .fetch_all(pool)
        .await
}

pub async fn recent_pages(pool: &SqlitePool, limit: i64) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL ORDER BY updated_at DESC LIMIT ?"
    )))
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn list_templates(pool: &SqlitePool) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL AND is_template = 1 ORDER BY title COLLATE NOCASE"
    )))
    .fetch_all(pool)
    .await
}

/// A page that is not in the trash.
pub async fn get_page(pool: &SqlitePool, id: i64) -> Result<Page, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {PAGE_COLS} FROM pages WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(pool)
        .await
}

/// Pages by id (not in the trash), for resolving `[[wiki:page:N]]`.
pub async fn pages_by_ids(pool: &SqlitePool, ids: &[i64]) -> Result<Vec<PageSummary>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let marks = vec!["?"; ids.len()].join(",");
    let sql = format!("SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL AND id IN ({marks})");
    let mut q = sqlx::query_as(sqlx::AssertSqlSafe(sql));
    for id in ids {
        q = q.bind(id);
    }
    q.fetch_all(pool).await
}

/// Pages by title, case-insensitive (not in the trash).
pub async fn pages_by_titles(pool: &SqlitePool, titles: &[String]) -> Result<Vec<PageSummary>, sqlx::Error> {
    if titles.is_empty() {
        return Ok(Vec::new());
    }
    let wanted: HashSet<String> = titles.iter().map(|t| title_key(t)).collect();
    let mut pages: Vec<PageSummary> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL ORDER BY id")))
            .fetch_all(pool)
            .await?;
    pages.retain(|p| wanted.contains(&title_key(&p.title)));
    Ok(pages)
}

/// How titles are compared, as link targets store them. In Rust, because
/// SQLite's `lower` leaves "Ü" as it is.
fn title_key(title: &str) -> String {
    title.trim().to_lowercase()
}

pub async fn children(pool: &SqlitePool, id: i64) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SUMMARY_COLS} FROM pages WHERE deleted_at IS NULL AND parent_id = ? ORDER BY title COLLATE NOCASE"
    )))
    .bind(id)
    .fetch_all(pool)
    .await
}

/// The page's ancestors, root first.
pub async fn ancestors(pool: &SqlitePool, id: i64) -> Result<Vec<PageSummary>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "WITH RECURSIVE up(pid, depth) AS (
             SELECT parent_id, 1 FROM pages WHERE id = ?1
             UNION ALL
             SELECT p.parent_id, up.depth + 1 FROM pages p JOIN up ON p.id = up.pid WHERE up.depth < 50
         )
         SELECT {SUMMARY_COLS} FROM pages JOIN up ON pages.id = up.pid
         WHERE deleted_at IS NULL ORDER BY up.depth DESC"
    )))
    .bind(id)
    .fetch_all(pool)
    .await
}

async fn is_descendant_or_self(tx: &mut Transaction<'_, Sqlite>, page_id: i64, candidate: i64) -> Result<bool, sqlx::Error> {
    let n: i64 = sqlx::query_scalar(
        "WITH RECURSIVE down(id, depth) AS (
             SELECT ?1, 0
             UNION ALL
             SELECT p.id, down.depth + 1 FROM pages p JOIN down ON p.parent_id = down.id WHERE down.depth < 50
         )
         SELECT COUNT(*) FROM down WHERE id = ?2",
    )
    .bind(page_id)
    .bind(candidate)
    .fetch_one(&mut **tx)
    .await?;
    Ok(n > 0)
}

// ---- Writing ----

/// Store the page's links (the targets of its current text).
async fn write_links(tx: &mut Transaction<'_, Sqlite>, page_id: i64, targets: &[String]) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM links WHERE page_id = ?").bind(page_id).execute(&mut **tx).await?;
    for t in targets {
        sqlx::query("INSERT OR IGNORE INTO links (page_id, target) VALUES (?, ?)").bind(page_id).bind(t).execute(&mut **tx).await?;
    }
    Ok(())
}

async fn add_revision(
    tx: &mut Transaction<'_, Sqlite>,
    page_id: i64,
    title: &str,
    body: &str,
    author: &str,
    note: &str,
) -> Result<i64, sqlx::Error> {
    let rev = sqlx::query("INSERT INTO revisions (page_id, title, body, author, note) VALUES (?, ?, ?, ?, ?)")
        .bind(page_id)
        .bind(title)
        .bind(body)
        .bind(author)
        .bind(note.trim())
        .execute(&mut **tx)
        .await?
        .last_insert_rowid();
    sqlx::query(
        "UPDATE pages SET title = ?, slug = ?, body = ?, body_text = ?, revision_id = ?, updated_by = ?,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?",
    )
    .bind(title)
    .bind(slugify(title))
    .bind(body)
    .bind(crate::markdown::plain_text(body, usize::MAX))
    .bind(rev)
    .bind(author)
    .bind(page_id)
    .execute(&mut **tx)
    .await?;
    Ok(rev)
}

/// `RowNotFound` unless the parent is a page that is not in the trash
/// (`None`: the top level). A page never lands somewhere else than asked.
async fn live_parent(tx: &mut Transaction<'_, Sqlite>, parent: Option<i64>) -> Result<Option<i64>, sqlx::Error> {
    let Some(p) = parent else { return Ok(None) };
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM pages WHERE id = ? AND deleted_at IS NULL").bind(p).fetch_one(&mut **tx).await?;
    if n == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(parent)
}

pub async fn create_page(pool: &SqlitePool, input: &CreatePage, author: &str, links: &[String]) -> Result<Page, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let parent = live_parent(&mut tx, input.parent_id).await?;
    let id = sqlx::query("INSERT INTO pages (parent_id, title, is_template, updated_by) VALUES (?, ?, ?, ?)")
        .bind(parent)
        .bind(input.title.trim())
        .bind(input.is_template)
        .bind(author)
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    add_revision(&mut tx, id, input.title.trim(), &input.body, author, &input.note).await?;
    write_links(&mut tx, id, links).await?;
    tx.commit().await?;
    get_page(pool, id).await
}

/// Save a new revision. Refused with `Conflict` when the page's current
/// revision is not `input.base_revision_id`.
pub async fn update_page(pool: &SqlitePool, id: i64, input: &UpdatePage, author: &str, links: &[String]) -> Result<Page, SaveError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current: Page = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {PAGE_COLS} FROM pages WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if current.revision_id != input.base_revision_id {
        return Err(SaveError::Conflict(Box::new(current)));
    }
    let parent = live_parent(&mut tx, input.parent_id).await?;
    if let Some(p) = parent {
        if is_descendant_or_self(&mut tx, id, p).await? {
            return Err(SaveError::ParentCycle);
        }
    }
    sqlx::query("UPDATE pages SET parent_id = ?, is_template = ? WHERE id = ?")
        .bind(parent)
        .bind(input.is_template)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    let unchanged = current.title == input.title.trim() && current.body == input.body;
    if !unchanged {
        add_revision(&mut tx, id, input.title.trim(), &input.body, author, &input.note).await?;
        write_links(&mut tx, id, links).await?;
    }
    tx.commit().await?;
    Ok(get_page(pool, id).await?)
}

/// Autosave from the page view: like [`update_page`] for title and
/// text, but quick successive saves by one person fold into one
/// revision. When the page's latest revision is by `author`, has no
/// note, is not the page's first one and is younger than
/// `fold_secs`, it is replaced: the new revision gets a new id, so
/// anyone else still editing from the old one gets the usual conflict.
#[allow(clippy::too_many_arguments, reason = "mirrors `update_page`, plus `fold_secs`")]
pub async fn autosave_page(
    pool: &SqlitePool,
    id: i64,
    title: &str,
    body: &str,
    base_revision_id: i64,
    author: &str,
    links: &[String],
    fold_secs: i64,
) -> Result<Page, SaveError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let current: Page = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {PAGE_COLS} FROM pages WHERE id = ? AND deleted_at IS NULL")))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if current.revision_id != base_revision_id {
        return Err(SaveError::Conflict(Box::new(current)));
    }
    let title = title.trim();
    if current.title == title && current.body == body {
        return Ok(current);
    }
    let fold: Option<i64> = sqlx::query_scalar(
        "SELECT r.id FROM revisions r
          WHERE r.id = ? AND r.page_id = ? AND r.author = ? AND r.note = ''
            AND r.created_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?)
            AND EXISTS (SELECT 1 FROM revisions e WHERE e.page_id = r.page_id AND e.id < r.id)",
    )
    .bind(current.revision_id)
    .bind(id)
    .bind(author)
    .bind(format!("-{fold_secs} seconds"))
    .fetch_optional(&mut *tx)
    .await?;
    add_revision(&mut tx, id, title, body, author, "").await?;
    if let Some(old) = fold {
        sqlx::query("DELETE FROM revisions WHERE id = ?").bind(old).execute(&mut *tx).await?;
    }
    write_links(&mut tx, id, links).await?;
    tx.commit().await?;
    Ok(get_page(pool, id).await?)
}

/// Put a page under another one (or at the top). Not a revision: the
/// text is unchanged. Refuses a page's own subtree as its parent.
pub async fn move_page(pool: &SqlitePool, id: i64, parent: Option<i64>) -> Result<(), SaveError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query_scalar::<_, i64>("SELECT id FROM pages WHERE id = ? AND deleted_at IS NULL").bind(id).fetch_one(&mut *tx).await?;
    let parent = live_parent(&mut tx, parent).await?;
    if let Some(p) = parent {
        if is_descendant_or_self(&mut tx, id, p).await? {
            return Err(SaveError::ParentCycle);
        }
    }
    sqlx::query("UPDATE pages SET parent_id = ? WHERE id = ?").bind(parent).bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Offer a page as a template for new pages, or stop.
pub async fn set_template(pool: &SqlitePool, id: i64, on: bool) -> Result<(), sqlx::Error> {
    let done = sqlx::query("UPDATE pages SET is_template = ? WHERE id = ? AND deleted_at IS NULL").bind(on).bind(id).execute(pool).await?;
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

// ---- Revisions ----

pub async fn list_revisions(pool: &SqlitePool, page_id: i64) -> Result<Vec<RevisionSummary>, sqlx::Error> {
    sqlx::query_as("SELECT id, page_id, title, author, note, created_at FROM revisions WHERE page_id = ? ORDER BY id DESC")
        .bind(page_id)
        .fetch_all(pool)
        .await
}

pub async fn get_revision(pool: &SqlitePool, page_id: i64, id: i64) -> Result<Revision, sqlx::Error> {
    sqlx::query_as("SELECT * FROM revisions WHERE page_id = ? AND id = ?").bind(page_id).bind(id).fetch_one(pool).await
}

/// The revision before `id` of the same page, if any.
pub async fn previous_revision(pool: &SqlitePool, page_id: i64, id: i64) -> Result<Option<Revision>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM revisions WHERE page_id = ? AND id < ? ORDER BY id DESC LIMIT 1")
        .bind(page_id)
        .bind(id)
        .fetch_optional(pool)
        .await
}

// ---- Trash ----

/// Why a page did not go to the trash.
#[derive(Debug)]
pub enum TrashError {
    /// A subpage's own restriction shares no group with the page's, so
    /// no restriction on the subpage alone could keep both. Names every
    /// subpage in the way; the caller filters by what the reader sees.
    SubpageAccess(Vec<BlockingSubpage>),
    Db(sqlx::Error),
}

/// A subpage that keeps its parent out of the trash.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BlockingSubpage {
    pub id: i64,
    pub slug: String,
    pub title: String,
    /// In the trash itself: it still counts, since a restore puts it
    /// back below the page.
    pub trashed: bool,
}

impl From<sqlx::Error> for TrashError {
    fn from(e: sqlx::Error) -> Self {
        TrashError::Db(e)
    }
}

async fn own_groups(tx: &mut Transaction<'_, Sqlite>, id: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT group_id FROM page_groups WHERE page_id = ? ORDER BY group_id").bind(id).fetch_all(&mut **tx).await
}

/// Move a page to the trash. Its subpages move up to its parent and
/// keep its restriction, so nobody sees more than before: a subpage
/// without one of its own gets the page's groups, one with its own
/// keeps the groups both name.
pub async fn trash_page(pool: &SqlitePool, id: i64, by: &str) -> Result<(), TrashError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let done = sqlx::query(
        "UPDATE pages SET deleted_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), deleted_by = ? WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(by)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    // Restrictions above the page still apply after the move; only its
    // own would be lost. Subpages in the trash count too (restore).
    let groups = own_groups(&mut tx, id).await?;
    if !groups.is_empty() {
        let children: Vec<BlockingSubpage> =
            sqlx::query_as("SELECT id, slug, title, deleted_at IS NOT NULL AS trashed FROM pages WHERE parent_id = ? ORDER BY title, id")
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
        // All of them, so the person hears about every subpage at once.
        let mut blocking = Vec::new();
        for child in children {
            let own = own_groups(&mut tx, child.id).await?;
            let keep: Vec<i64> = if own.is_empty() { groups.clone() } else { own.iter().copied().filter(|g| groups.contains(g)).collect() };
            if keep.is_empty() {
                blocking.push(child);
            } else if keep != own && blocking.is_empty() {
                sqlx::query("DELETE FROM page_groups WHERE page_id = ?").bind(child.id).execute(&mut *tx).await?;
                for g in &keep {
                    sqlx::query("INSERT INTO page_groups (page_id, group_id) VALUES (?, ?)")
                        .bind(child.id)
                        .bind(g)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        if !blocking.is_empty() {
            // Dropping the transaction undoes what was written so far.
            return Err(TrashError::SubpageAccess(blocking));
        }
    }
    // Children move up to the deleted page's parent.
    sqlx::query("UPDATE pages SET parent_id = (SELECT parent_id FROM pages WHERE id = ?1) WHERE parent_id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Share links stop working with the page.
    sqlx::query("UPDATE share_links SET revoked_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE page_id = ? AND revoked_at IS NULL")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
pub struct TrashedPage {
    pub id: i64,
    pub title: String,
    pub deleted_at: String,
    pub deleted_by: String,
}

pub async fn list_trash(pool: &SqlitePool) -> Result<Vec<TrashedPage>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, deleted_at, COALESCE(deleted_by, '') AS deleted_by FROM pages
         WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC",
    )
    .fetch_all(pool)
    .await
}

pub async fn restore_page(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let done = sqlx::query("UPDATE pages SET deleted_at = NULL, deleted_by = NULL WHERE id = ? AND deleted_at IS NOT NULL")
        .bind(id)
        .execute(pool)
        .await?;
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

/// Remove pages that have been in the trash longer than [`TRASH_DAYS`].
/// Nothing happens while another process on this database is at it
/// (ADR 70).
pub async fn purge_trash(pool: &SqlitePool) -> Result<u64, sqlx::Error> {
    let Some(lease) = tiny_core::lease::acquire(pool, "trash.purge").await? else {
        return Ok(0);
    };
    let done = sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM pages WHERE deleted_at IS NOT NULL AND deleted_at < strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-{TRASH_DAYS} days')"
    )))
    .execute(pool)
    .await;
    lease.release().await;
    Ok(done?.rows_affected())
}

// ---- Links ----

/// Pages linking to `target` (`app:kind:id`). For a wiki page, links
/// by its title count too.
pub async fn backlinks(pool: &SqlitePool, target: &str, title_key: Option<&str>) -> Result<Vec<Backlink>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT p.id AS page_id, p.title, p.slug FROM links l JOIN pages p ON p.id = l.page_id
         WHERE p.deleted_at IS NULL AND (l.target = ? OR l.target = ?)
         ORDER BY p.title COLLATE NOCASE",
    )
    .bind(target)
    .bind(title_key.unwrap_or(""))
    .fetch_all(pool)
    .await
}

/// Titles linked with `[[Title]]` that no page has, one row per
/// linking page (title as the link key stores it, lowercase). The
/// caller counts only the linking pages the reader may see.
pub async fn missing_page_links(pool: &SqlitePool) -> Result<Vec<(String, i64)>, sqlx::Error> {
    let mut links: Vec<(String, i64)> = sqlx::query_as(
        "SELECT DISTINCT substr(l.target, 12) AS title, l.page_id
         FROM links l JOIN pages src ON src.id = l.page_id AND src.deleted_at IS NULL
         WHERE l.target LIKE 'wiki:title:%'
         ORDER BY title",
    )
    .fetch_all(pool)
    .await?;
    if !links.is_empty() {
        let titles: Vec<String> = sqlx::query_scalar("SELECT title FROM pages WHERE deleted_at IS NULL").fetch_all(pool).await?;
        let titles: HashSet<String> = titles.iter().map(|t| title_key(t)).collect();
        links.retain(|(title, _)| !titles.contains(title));
    }
    Ok(links)
}

// ---- Access (plan permissions.md step 3) ----

/// Replace a page's own restriction (empty: none).
pub async fn set_page_groups(pool: &SqlitePool, id: i64, groups: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM page_groups WHERE page_id = ?1").bind(id).execute(&mut *tx).await?;
    for g in groups {
        sqlx::query("INSERT OR IGNORE INTO page_groups (page_id, group_id) VALUES (?1, ?2)").bind(id).bind(g).execute(&mut *tx).await?;
    }
    tx.commit().await
}

// ---- Share links ----

/// Columns of a share link that may leave this module: everything but
/// the stored token.
const SHARE_COLS: &str = "id, page_id, created_by, created_at, expires_on, revoked_at";

/// What `share_links.token` holds: a hash, so the database (and a
/// backup of it) doesn't open any page. The prefix tells it from a
/// plain token of an earlier release.
fn stored_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    let hex: String = Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256:{hex}")
}

/// Create a link. The answer is the only place its token appears.
pub async fn create_share_link(pool: &SqlitePool, page_id: i64, by: &str, expires_on: Option<&str>) -> Result<ShareLink, sqlx::Error> {
    let token = tiny_core::web::random_token();
    let link: ShareLink = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO share_links (page_id, token, created_by, expires_on) VALUES (?, ?, ?, ?) RETURNING {SHARE_COLS}"
    )))
    .bind(page_id)
    .bind(stored_token(&token))
    .bind(by)
    .bind(expires_on.filter(|d| !d.trim().is_empty()))
    .fetch_one(pool)
    .await?;
    Ok(ShareLink { token: Some(token), ..link })
}

/// Hash the tokens an earlier release stored as they are; run at
/// startup. Their links keep working. Returns how many there were.
pub async fn hash_plain_share_tokens(pool: &SqlitePool) -> Result<usize, sqlx::Error> {
    let plain: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, token FROM share_links WHERE token NOT LIKE 'sha256:%'").fetch_all(pool).await?;
    for (id, token) in &plain {
        sqlx::query("UPDATE share_links SET token = ? WHERE id = ? AND token = ?")
            .bind(stored_token(token))
            .bind(id)
            .bind(token)
            .execute(pool)
            .await?;
    }
    Ok(plain.len())
}

/// A page's links that work on `today` (`YYYY-MM-DD`), as [`shared_page`]
/// decides it.
pub async fn list_share_links(pool: &SqlitePool, page_id: i64, today: &str) -> Result<Vec<ShareLink>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SHARE_COLS} FROM share_links WHERE page_id = ? AND revoked_at IS NULL AND (expires_on IS NULL OR expires_on >= ?) ORDER BY id DESC"
    )))
    .bind(page_id)
    .bind(today)
    .fetch_all(pool)
    .await
}

pub async fn revoke_share_link(pool: &SqlitePool, page_id: i64, id: i64) -> Result<(), sqlx::Error> {
    let done = sqlx::query(
        "UPDATE share_links SET revoked_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = ? AND page_id = ? AND revoked_at IS NULL",
    )
    .bind(id)
    .bind(page_id)
    .execute(pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

/// The page behind a share token, if the link works today (`today` is
/// `YYYY-MM-DD` in the server's calendar).
pub async fn shared_page(pool: &SqlitePool, token: &str, today: &str) -> Result<Option<Page>, sqlx::Error> {
    // Tokens only: a stored hash opens nothing.
    if !tiny_core::security::is_token_shaped(token) {
        return Ok(None);
    }
    // The plain token matches a link the previous release created while
    // both ran side by side during an update; the next start hashes it.
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM share_links s JOIN pages p ON p.id = s.page_id
         WHERE s.token IN (?, ?) AND s.revoked_at IS NULL AND p.deleted_at IS NULL
           AND (s.expires_on IS NULL OR s.expires_on >= ?)",
        PAGE_COLS.split(", ").map(|c| format!("p.{c}")).collect::<Vec<_>>().join(", ")
    )))
    .bind(stored_token(token))
    .bind(token)
    .bind(today)
    .fetch_optional(pool)
    .await
}
