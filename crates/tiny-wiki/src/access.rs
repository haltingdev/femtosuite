//! Who sees which page (plan permissions.md step 3, ADR 37).
//!
//! A page may be restricted to groups (`page_groups`); the rule is the
//! shared tree rule from `tiny_core::access`: a reader sees a page when
//! they pass every restricted page on its path, so a subpage narrows
//! access and never widens it. Guests see only pages shared with one of
//! their groups, and the pages below them.
//!
//! Every read of pages in the handlers goes through a [`Reader`] (a
//! test checks that web, REST, MCP and the link drawer call no page
//! read in `db` directly). A hidden page is a 404, and lists, trees,
//! backlinks, search, link labels and "missing pages" leave it out.
//! Share links (`/s/…`) are outside this: whoever holds one sees that
//! page, as before.

use std::collections::{BTreeMap, HashSet};

use sqlx::SqlitePool;
use tiny_auth_client::Caller;
use tiny_core::access::{Tree, Viewer};
use tiny_core::error::{AppError, AppResult};
use tiny_wiki_api::*;

use crate::db;

/// The page tree and its grants (pages in the trash included, so a
/// restored page keeps its place).
pub async fn load(pool: &SqlitePool) -> Result<Tree, sqlx::Error> {
    let rows: Vec<(i64, Option<i64>)> = sqlx::query_as("SELECT id, parent_id FROM pages").fetch_all(pool).await?;
    let grants: Vec<(i64, i64)> = sqlx::query_as("SELECT page_id, group_id FROM page_groups").fetch_all(pool).await?;
    Ok(Tree::new(rows, grants))
}

fn hidden() -> AppError {
    AppError::NotFound("page not found".into())
}

fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => hidden(),
        other => other.into(),
    }
}

/// Page reads for one reader.
pub struct Reader {
    pool: SqlitePool,
    tree: Tree,
    /// Pages in the trash: in the tree, but nothing goes below them.
    trashed: HashSet<i64>,
    viewer: Viewer,
}

impl Reader {
    pub async fn new(pool: &SqlitePool, caller: Option<&Caller>) -> Result<Self, sqlx::Error> {
        // No resolved caller sees nothing (fail closed).
        let viewer = caller.map(Caller::viewer).unwrap_or(Viewer::Guest { groups: Vec::new() });
        let trashed: Vec<i64> = sqlx::query_scalar("SELECT id FROM pages WHERE deleted_at IS NOT NULL").fetch_all(pool).await?;
        Ok(Self { pool: pool.clone(), tree: load(pool).await?, trashed: trashed.into_iter().collect(), viewer })
    }

    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub fn sees(&self, id: i64) -> bool {
        self.tree.visible(&self.viewer, Some(id))
    }

    /// Whether the reader may put a page here (`None`: the top level,
    /// members only). Never below a page in the trash.
    pub fn sees_parent(&self, parent: Option<i64>) -> bool {
        self.tree.visible(&self.viewer, parent) && !parent.is_some_and(|p| self.trashed.contains(&p))
    }

    /// 404 unless the reader sees the page.
    pub fn check(&self, id: i64) -> AppResult<()> {
        if self.sees(id) {
            Ok(())
        } else {
            Err(hidden())
        }
    }

    /// The parent a save should keep: forms list only pages the reader
    /// sees, so "none" from a reader who can't see the current parent
    /// means "unchanged", not "move to the top". A new parent must be
    /// one the reader sees (404 otherwise).
    pub fn resolve_parent(&self, current: Option<i64>, requested: Option<i64>) -> AppResult<Option<i64>> {
        if requested == current {
            return Ok(current);
        }
        if requested.is_none() && current.is_some_and(|p| !self.sees(p)) {
            return Ok(current);
        }
        if !self.sees_parent(requested) {
            return Err(hidden());
        }
        Ok(requested)
    }

    /// For trees: a page whose parent is hidden shows at the top.
    fn shown(&self, mut p: PageSummary) -> PageSummary {
        if p.parent_id.is_some_and(|parent| !self.sees(parent)) {
            p.parent_id = None;
        }
        p
    }

    fn keep(&self, pages: Vec<PageSummary>) -> Vec<PageSummary> {
        pages.into_iter().filter(|p| self.sees(p.id)).map(|p| self.shown(p)).collect()
    }

    pub async fn get_page(&self, id: i64) -> AppResult<Page> {
        self.check(id)?;
        let mut page = db::get_page(&self.pool, id).await.map_err(not_found)?;
        page.group_ids = self.tree.own_groups(id);
        Ok(page)
    }

    pub async fn list_pages(&self) -> AppResult<Vec<PageSummary>> {
        Ok(self.keep(db::list_pages(&self.pool).await?))
    }

    pub async fn recent_pages(&self, limit: usize) -> AppResult<Vec<PageSummary>> {
        let mut pages = self.keep(db::recent_pages(&self.pool, 1000).await?);
        pages.truncate(limit);
        Ok(pages)
    }

    pub async fn list_templates(&self) -> AppResult<Vec<PageSummary>> {
        Ok(self.keep(db::list_templates(&self.pool).await?))
    }

    pub async fn children(&self, id: i64) -> AppResult<Vec<PageSummary>> {
        Ok(self.keep(db::children(&self.pool, id).await?))
    }

    /// Breadcrumbs: only the ancestors the reader sees.
    pub async fn ancestors(&self, id: i64) -> AppResult<Vec<PageSummary>> {
        Ok(self.keep(db::ancestors(&self.pool, id).await?))
    }

    pub async fn backlinks(&self, target: &str, title_key: Option<&str>) -> AppResult<Vec<Backlink>> {
        Ok(db::backlinks(&self.pool, target, title_key).await?.into_iter().filter(|b| self.sees(b.page_id)).collect())
    }

    /// Missing titles with the number of visible pages linking them.
    pub async fn missing_pages(&self) -> AppResult<Vec<(String, i64)>> {
        let mut counts: BTreeMap<String, i64> = BTreeMap::new();
        for (title, page) in db::missing_page_links(&self.pool).await? {
            if self.sees(page) {
                *counts.entry(title).or_default() += 1;
            }
        }
        Ok(counts.into_iter().collect())
    }

    pub async fn list_trash(&self) -> AppResult<Vec<db::TrashedPage>> {
        Ok(db::list_trash(&self.pool).await?.into_iter().filter(|t| self.sees(t.id)).collect())
    }

    pub async fn list_revisions(&self, id: i64) -> AppResult<Vec<RevisionSummary>> {
        self.check(id)?;
        Ok(db::list_revisions(&self.pool, id).await?)
    }

    pub async fn get_revision(&self, id: i64, rev: i64) -> AppResult<Revision> {
        self.check(id)?;
        db::get_revision(&self.pool, id, rev).await.map_err(not_found)
    }

    pub async fn previous_revision(&self, id: i64, rev: i64) -> AppResult<Option<Revision>> {
        self.check(id)?;
        Ok(db::previous_revision(&self.pool, id, rev).await?)
    }

    pub async fn list_share_links(&self, id: i64) -> AppResult<Vec<ShareLink>> {
        self.check(id)?;
        Ok(db::list_share_links(&self.pool, id, &crate::web::today()).await?)
    }

    /// Pages linked by id that the reader sees.
    pub async fn pages_by_ids(&self, ids: &[i64]) -> AppResult<Vec<PageSummary>> {
        Ok(db::pages_by_ids(&self.pool, ids).await?.into_iter().filter(|p| self.sees(p.id)).collect())
    }

    /// Pages linked by title: the ones the reader sees, and the titles
    /// (lowercase) of pages that exist but are hidden from them.
    pub async fn pages_by_titles(&self, titles: &[String]) -> AppResult<(Vec<PageSummary>, HashSet<String>)> {
        let mut seen = Vec::new();
        let mut hidden = HashSet::new();
        for p in db::pages_by_titles(&self.pool, titles).await? {
            if self.sees(p.id) {
                seen.push(p);
            } else {
                hidden.insert(p.title.trim().to_lowercase());
            }
        }
        Ok((seen, hidden))
    }
}

#[cfg(test)]
mod tests {
    /// Handlers read pages through `Reader` only: none of these `db`
    /// reads may be called from the web UI, REST, MCP or the service.
    #[test]
    fn handlers_read_pages_through_the_reader() {
        const READS: [&str; 15] = [
            "get_page",
            "list_pages",
            "recent_pages",
            "list_templates",
            "pages_by_ids",
            "pages_by_titles",
            "children",
            "ancestors",
            "backlinks",
            "missing_page_links",
            "list_trash",
            "list_revisions",
            "get_revision",
            "previous_revision",
            "list_share_links",
        ];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let files = ["api.rs", "mcp.rs", "service.rs", "web/mod.rs", "web/pages.rs", "web/views.rs"];
        for f in files {
            let text = std::fs::read_to_string(dir.join(f)).unwrap();
            for read in READS {
                assert!(!text.contains(&format!("db::{read}(")), "{f} calls db::{read} directly; use access::Reader");
            }
        }
    }
}
