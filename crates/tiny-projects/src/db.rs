//! Database queries for tiny-projects.
//! Pool setup lives in `tiny_core::db`; types in `tiny_projects_api`.

use sqlx::SqlitePool;

use tiny_projects_api::*;

/// A project with its task count, for display in the web UI.
#[derive(Debug, sqlx::FromRow)]
pub struct ProjectWithTaskCount {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub status: String,
    pub created_at: String,
    pub crm_company_id: Option<i64>,
    pub budget_minutes: Option<i64>,
    pub task_count: i64,
}

// ---- Projects ----

pub async fn list_projects(pool: &SqlitePool) -> Result<Vec<Project>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM projects ORDER BY created_at DESC").fetch_all(pool).await
}

pub async fn list_projects_with_task_counts(pool: &SqlitePool) -> Result<Vec<ProjectWithTaskCount>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.*, (SELECT COUNT(*) FROM tasks t WHERE t.project_id = p.id) AS task_count
         FROM projects p ORDER BY p.created_at DESC",
    )
    .fetch_all(pool)
    .await
}

pub async fn get_project(pool: &SqlitePool, id: i64) -> Result<Project, sqlx::Error> {
    sqlx::query_as("SELECT * FROM projects WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn create_project(pool: &SqlitePool, input: &CreateProject) -> Result<Project, sqlx::Error> {
    let id = sqlx::query("INSERT INTO projects (name, description, crm_company_id, budget_minutes) VALUES (?, ?, ?, ?)")
        .bind(input.name.trim())
        .bind(input.description.trim())
        .bind(input.crm_company_id)
        .bind(input.budget_minutes)
        .execute(pool)
        .await?
        .last_insert_rowid();
    get_project(pool, id).await
}

// ---- Tasks ----

/// List tasks with optional filters (status, project, CRM links).
pub async fn list_tasks(pool: &SqlitePool, params: &ListTasksParams) -> Result<Vec<Task>, sqlx::Error> {
    let mut qb = sqlx::QueryBuilder::new("SELECT * FROM tasks");
    let mut sep = " WHERE ";
    if let Some(s) = &params.status {
        qb.push(sep);
        qb.push("status = ");
        qb.push_bind(s);
        sep = " AND ";
    }
    if let Some(p) = params.project_id {
        qb.push(sep);
        qb.push("project_id = ");
        qb.push_bind(p);
        sep = " AND ";
    }
    if let Some(c) = params.crm_contact_id {
        qb.push(sep);
        qb.push("crm_contact_id = ");
        qb.push_bind(c);
        sep = " AND ";
    }
    if let Some(d) = params.crm_deal_id {
        qb.push(sep);
        qb.push("crm_deal_id = ");
        qb.push_bind(d);
    }
    qb.push(" ORDER BY created_at DESC");
    qb.build_query_as::<Task>().fetch_all(pool).await
}

/// Overdue tasks: due before `today` (`YYYY-MM-DD`) and not done.
pub async fn list_overdue(pool: &SqlitePool, today: &str, limit: i64) -> Result<Vec<Task>, sqlx::Error> {
    sqlx::query_as(
        "SELECT * FROM tasks
         WHERE due_date IS NOT NULL AND due_date < ? AND status != 'done'
         ORDER BY due_date LIMIT ?",
    )
    .bind(today)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// Open tasks due in a window, both days included.
pub async fn list_due(pool: &SqlitePool, from: &str, to: &str) -> Result<Vec<Task>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM tasks WHERE due_date BETWEEN ? AND ? AND status != 'done' ORDER BY due_date, id")
        .bind(from)
        .bind(to)
        .fetch_all(pool)
        .await
}

pub async fn get_task(pool: &SqlitePool, id: i64) -> Result<Task, sqlx::Error> {
    sqlx::query_as("SELECT * FROM tasks WHERE id = ?").bind(id).fetch_one(pool).await
}

pub async fn create_task(pool: &SqlitePool, input: &CreateTask) -> Result<Task, sqlx::Error> {
    let id = sqlx::query(
        "INSERT INTO tasks
         (project_id, title, status, priority, due_date, notes, crm_contact_id, crm_deal_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(input.project_id)
    .bind(input.title.trim())
    .bind(&input.status)
    .bind(&input.priority)
    .bind(&input.due_date)
    .bind(input.notes.trim())
    .bind(input.crm_contact_id)
    .bind(input.crm_deal_id)
    .execute(pool)
    .await?
    .last_insert_rowid();
    get_task(pool, id).await
}

pub async fn set_task_status(pool: &SqlitePool, id: i64, status: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE tasks SET status = ? WHERE id = ?").bind(status).bind(id).execute(pool).await?;
    Ok(())
}

pub async fn update_task(pool: &SqlitePool, id: i64, input: &UpdateTask) -> Result<Task, sqlx::Error> {
    sqlx::query(
        "UPDATE tasks SET project_id = ?, title = ?, status = ?, priority = ?,
         due_date = ?, notes = ?, crm_contact_id = ?, crm_deal_id = ?
         WHERE id = ?",
    )
    .bind(input.project_id)
    .bind(input.title.trim())
    .bind(&input.status)
    .bind(&input.priority)
    .bind(&input.due_date)
    .bind(input.notes.trim())
    .bind(input.crm_contact_id)
    .bind(input.crm_deal_id)
    .bind(id)
    .execute(pool)
    .await?;
    get_task(pool, id).await
}

pub async fn delete_task(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM tasks WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn update_project(pool: &SqlitePool, id: i64, input: &UpdateProject) -> Result<Project, sqlx::Error> {
    sqlx::query("UPDATE projects SET name = ?, description = ?, status = ?, crm_company_id = ?, budget_minutes = ? WHERE id = ?")
        .bind(input.name.trim())
        .bind(input.description.trim())
        .bind(&input.status)
        .bind(input.crm_company_id)
        .bind(input.budget_minutes)
        .bind(id)
        .execute(pool)
        .await?;
    get_project(pool, id).await
}

pub async fn delete_project(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    // tasks.project_id is ON DELETE SET NULL, so tasks survive.
    sqlx::query("DELETE FROM projects WHERE id = ?").bind(id).execute(pool).await?;
    Ok(())
}

// ---- Stats ----

pub async fn stats(pool: &SqlitePool, today: &str) -> Result<Stats, sqlx::Error> {
    let projects_active = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE status = 'active'").fetch_one(pool).await?;
    let projects_archived = sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE status = 'archived'").fetch_one(pool).await?;
    let tasks_todo = sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE status = 'todo'").fetch_one(pool).await?;
    let tasks_doing = sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE status = 'doing'").fetch_one(pool).await?;
    let tasks_done = sqlx::query_scalar("SELECT COUNT(*) FROM tasks WHERE status = 'done'").fetch_one(pool).await?;
    let tasks_overdue = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tasks
         WHERE due_date IS NOT NULL AND due_date < ? AND status != 'done'",
    )
    .bind(today)
    .fetch_one(pool)
    .await?;
    Ok(Stats { projects_active, projects_archived, tasks_todo, tasks_doing, tasks_done, tasks_overdue })
}

// ---- Access (ADR 37) ----

/// Restrict a project (and so its tasks) to `groups`; empty lifts it.
pub async fn set_project_groups(pool: &SqlitePool, id: i64, groups: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM project_groups WHERE project_id = ?").bind(id).execute(&mut *tx).await?;
    for g in groups {
        sqlx::query("INSERT INTO project_groups (project_id, group_id) VALUES (?, ?)").bind(id).bind(g).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// Delete a restricted project together with its tasks: left without a
/// project they would be open to every member.
pub async fn delete_project_and_tasks(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM tasks WHERE project_id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM projects WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await
}
