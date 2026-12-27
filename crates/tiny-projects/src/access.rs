//! Who sees which project (plan permissions.md step 4, ADR 37).
//!
//! A project may be restricted to groups (`project_groups`); its tasks
//! follow it. The rule is `tiny_core::access::Tree` with every project
//! at the top level: members see open projects and restricted ones of
//! their groups, guests only restricted ones of their groups, admins
//! and other apps (stack secret) everything. A task without a project
//! is open to members and hidden from guests.
//!
//! Every read of projects and tasks in the handlers goes through a
//! [`Reader`] (a test checks that web, REST and MCP call no read in
//! `db` directly). A hidden project or task is a 404, and lists, counts,
//! search and pickers leave it out.

use std::collections::HashMap;

use sqlx::SqlitePool;
use tiny_auth_client::Caller;
use tiny_core::access::{Tree, Viewer};
use tiny_core::error::{AppError, AppResult};
use tiny_projects_api::*;

use crate::db;

fn not_found(what: &str) -> AppError {
    AppError::NotFound(format!("{what} not found"))
}

fn or_404(what: &'static str) -> impl Fn(sqlx::Error) -> AppError {
    move |e| match e {
        sqlx::Error::RowNotFound => not_found(what),
        other => other.into(),
    }
}

/// Project and task reads for one reader.
pub struct Reader {
    pool: SqlitePool,
    tree: Tree,
    viewer: Viewer,
    grants: HashMap<i64, Vec<i64>>,
}

impl Reader {
    pub async fn new(pool: &SqlitePool, caller: Option<&Caller>) -> Result<Self, sqlx::Error> {
        // No resolved caller sees nothing (fail closed).
        let viewer = caller.map(Caller::viewer).unwrap_or(Viewer::Guest { groups: Vec::new() });
        let rows: Vec<(i64,)> = sqlx::query_as("SELECT id FROM projects").fetch_all(pool).await?;
        let grants: Vec<(i64, i64)> = sqlx::query_as("SELECT project_id, group_id FROM project_groups").fetch_all(pool).await?;
        let mut by_project: HashMap<i64, Vec<i64>> = HashMap::new();
        for (p, g) in &grants {
            by_project.entry(*p).or_default().push(*g);
        }
        Ok(Self { pool: pool.clone(), tree: Tree::new(rows.into_iter().map(|(id,)| (id, None)), grants), viewer, grants: by_project })
    }

    pub fn viewer(&self) -> &Viewer {
        &self.viewer
    }

    /// Admins, other apps and dev mode.
    pub fn sees_all(&self) -> bool {
        self.viewer == Viewer::All
    }

    pub fn is_guest(&self) -> bool {
        matches!(self.viewer, Viewer::Guest { .. })
    }

    pub fn sees_project(&self, id: i64) -> bool {
        self.tree.exists(id) && self.tree.visible(&self.viewer, Some(id))
    }

    /// Whether a task in `project` (None: no project) is visible, and
    /// so whether the reader may put one there.
    pub fn sees_task_in(&self, project: Option<i64>) -> bool {
        match project {
            Some(p) => self.sees_project(p),
            None => !self.is_guest(),
        }
    }

    /// The project's own groups (empty: open).
    pub fn groups_of(&self, id: i64) -> Vec<i64> {
        let mut g = self.grants.get(&id).cloned().unwrap_or_default();
        g.sort_unstable();
        g
    }

    pub fn is_restricted(&self, id: i64) -> bool {
        self.grants.contains_key(&id)
    }

    fn fill(&self, mut p: Project) -> Project {
        p.group_ids = self.groups_of(p.id);
        p
    }

    /// 404 unless the reader sees the project.
    pub fn check_project(&self, id: i64) -> AppResult<()> {
        if self.sees_project(id) {
            Ok(())
        } else {
            Err(not_found("project"))
        }
    }

    /// A task's new project: `None` keeps a guest's task where it is
    /// not allowed (guests can't take tasks out of shared projects);
    /// another project must be one the reader sees. 400 otherwise.
    pub fn check_target(&self, project: Option<i64>) -> AppResult<()> {
        if self.sees_task_in(project) {
            Ok(())
        } else if project.is_none() {
            Err(AppError::bad_request("guests keep tasks in a shared project"))
        } else {
            Err(AppError::bad_request("project not found"))
        }
    }

    /// The CRM links a task gets from this reader. The CRM is closed
    /// to guests (ADR 37), so a guest neither sets nor clears a link:
    /// their task keeps the links it has (`current`; none on a new
    /// task), and sending any other id is a 400. Everyone else gets
    /// what they sent.
    pub fn crm_links(&self, current: Option<&Task>, contact: Option<i64>, deal: Option<i64>) -> AppResult<(Option<i64>, Option<i64>)> {
        if !self.is_guest() {
            return Ok((contact, deal));
        }
        let kept = (current.and_then(|t| t.crm_contact_id), current.and_then(|t| t.crm_deal_id));
        if contact.is_some_and(|c| Some(c) != kept.0) || deal.is_some_and(|d| Some(d) != kept.1) {
            return Err(AppError::bad_request("guests can't change CRM links"));
        }
        Ok(kept)
    }

    pub async fn list_projects(&self) -> Result<Vec<Project>, sqlx::Error> {
        Ok(db::list_projects(&self.pool).await?.into_iter().filter(|p| self.sees_project(p.id)).map(|p| self.fill(p)).collect())
    }

    pub async fn list_projects_with_task_counts(&self) -> Result<Vec<db::ProjectWithTaskCount>, sqlx::Error> {
        Ok(db::list_projects_with_task_counts(&self.pool).await?.into_iter().filter(|p| self.sees_project(p.id)).collect())
    }

    pub async fn get_project(&self, id: i64) -> AppResult<Project> {
        self.check_project(id)?;
        Ok(self.fill(db::get_project(&self.pool, id).await.map_err(or_404("project"))?))
    }

    pub async fn list_tasks(&self, params: &ListTasksParams) -> Result<Vec<Task>, sqlx::Error> {
        Ok(db::list_tasks(&self.pool, params).await?.into_iter().filter(|t| self.sees_task_in(t.project_id)).collect())
    }

    pub async fn list_overdue(&self, limit: i64) -> Result<Vec<Task>, sqlx::Error> {
        let all = db::list_overdue(&self.pool, i64::MAX).await?;
        Ok(all.into_iter().filter(|t| self.sees_task_in(t.project_id)).take(limit.max(0) as usize).collect())
    }

    /// Open tasks due from one day to another (`YYYY-MM-DD`).
    pub async fn list_due(&self, from: &str, to: &str) -> Result<Vec<Task>, sqlx::Error> {
        Ok(db::list_due(&self.pool, from, to).await?.into_iter().filter(|t| self.sees_task_in(t.project_id)).collect())
    }

    pub async fn get_task(&self, id: i64) -> AppResult<Task> {
        let task = db::get_task(&self.pool, id).await.map_err(or_404("task"))?;
        if self.sees_task_in(task.project_id) {
            Ok(task)
        } else {
            Err(not_found("task"))
        }
    }

    /// Counts over what the reader sees.
    pub async fn stats(&self) -> Result<Stats, sqlx::Error> {
        if self.sees_all() {
            return db::stats(&self.pool).await;
        }
        let projects = self.list_projects().await?;
        let tasks = self.list_tasks(&ListTasksParams::default()).await?;
        let today: String = sqlx::query_scalar("SELECT date('now')").fetch_one(&self.pool).await?;
        let count = |s: &str| tasks.iter().filter(|t| t.status == s).count() as i64;
        Ok(Stats {
            projects_active: projects.iter().filter(|p| p.status == "active").count() as i64,
            projects_archived: projects.iter().filter(|p| p.status == "archived").count() as i64,
            tasks_todo: count("todo"),
            tasks_doing: count("doing"),
            tasks_done: count("done"),
            tasks_overdue: tasks.iter().filter(|t| t.status != "done" && t.due_date.as_deref().is_some_and(|d| d < today.as_str())).count()
                as i64,
        })
    }

    /// Ids of the tasks the reader sees (for search).
    pub async fn visible_task_ids(&self) -> Result<std::collections::HashSet<i64>, sqlx::Error> {
        Ok(self.list_tasks(&ListTasksParams::default()).await?.into_iter().map(|t| t.id).collect())
    }
}

#[cfg(test)]
mod tests {
    /// Handlers read projects and tasks only through a Reader.
    #[test]
    fn handlers_read_through_the_reader() {
        let reads = [
            "db::list_projects(",
            "db::list_projects_with_task_counts(",
            "db::get_project(",
            "db::list_tasks(",
            "db::list_overdue(",
            "db::list_due(",
            "db::get_task(",
            "db::stats(",
        ];
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let files = ["api.rs", "mcp.rs", "web/mod.rs", "web/pages.rs", "web/actions.rs", "web/create.rs", "web/modals.rs", "web/views.rs"];
        for f in files {
            let src = std::fs::read_to_string(format!("{dir}/{f}")).unwrap();
            for r in reads {
                assert!(!src.contains(r), "{f} calls {r} directly; use access::Reader");
            }
        }
    }
}
