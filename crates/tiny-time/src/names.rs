//! Names for ids, resolved at read time (ADR 5, 16): people from
//! tiny-auth's user directory, projects and tasks from tiny-projects,
//! asked as the reader so restricted projects stay hidden (ADR 37).

use std::collections::HashMap;
use std::time::Duration;

use tiny_core::error::{AppError, AppResult};
use tiny_projects_client::TinyProjectsClient;
use tiny_time_api::{Entry, EntryView};

use crate::AppState;

#[derive(Default, Clone)]
pub struct Names {
    pub users: HashMap<i64, String>,
    pub projects: HashMap<i64, String>,
    /// Task id → (title, project id).
    pub tasks: HashMap<i64, (String, Option<i64>)>,
    /// tiny-projects answered (pickers are hidden when it didn't).
    pub projects_up: bool,
    /// tiny-projects listed its tasks.
    pub tasks_up: bool,
    /// tiny-auth listed its users (or sign-in is off).
    pub users_up: bool,
    /// Project id → (customer company id, hour budget in minutes).
    pub project_meta: HashMap<i64, (Option<i64>, Option<i64>)>,
    /// tiny-crm company names (customers).
    pub companies: HashMap<i64, String>,
}

impl Names {
    /// Looks the names up, as the user of `token` (none: auth off, or
    /// another app with the stack secret).
    pub async fn load(state: &AppState, token: Option<String>) -> Names {
        let mut names = Names::default();
        let users = state.auth.list_users().await;
        names.users_up = users.is_ok();
        if let Ok(Some(users)) = users {
            names.users = users.into_iter().map(|u| (u.id, if u.name.trim().is_empty() { u.email } else { u.name })).collect();
        }
        names.users.entry(crate::access::DEV_USER).or_insert_with(|| "Dev".to_string());
        let client = projects_client(state, token.clone());
        let crm = crm_client(state, token);
        let all = Default::default();
        let companies = async {
            match &crm {
                Some(c) => c.list_companies().await.ok(),
                None => None,
            }
        };
        let (projects, tasks, companies) = tokio::join!(client.list_projects(), client.list_tasks(&all), companies);
        if let Ok(projects) = projects {
            names.projects_up = true;
            names.project_meta = projects.iter().map(|p| (p.id, (p.crm_company_id, p.budget_minutes))).collect();
            names.projects = projects.into_iter().map(|p| (p.id, p.name)).collect();
        }
        if let Some(companies) = companies {
            names.companies = companies.into_iter().map(|c| (c.id, c.name)).collect();
        }
        if let Ok(tasks) = tasks {
            names.tasks_up = true;
            names.tasks = tasks.into_iter().map(|t| (t.id, (t.title, t.project_id))).collect();
        }
        names
    }

    pub fn user(&self, id: i64) -> String {
        self.users.get(&id).cloned().unwrap_or_else(|| format!("#{id}"))
    }

    pub fn project(&self, id: Option<i64>) -> Option<String> {
        id.map(|p| self.projects.get(&p).cloned().unwrap_or_else(|| format!("#{p}")))
    }

    /// The customer an entry's hours count for: its project's customer,
    /// else the company booked on the entry itself. Only reliable while
    /// `projects_up`: billing, reports by customer and the hours panels
    /// refuse to guess (`service::needs`).
    pub fn customer_of(&self, e: &Entry) -> Option<i64> {
        e.project_id.and_then(|p| self.project_meta.get(&p).and_then(|m| m.0)).or(e.crm_company_id)
    }

    pub fn company(&self, id: i64) -> String {
        self.companies.get(&id).cloned().unwrap_or_else(|| format!("#{id}"))
    }

    pub fn budget(&self, project: i64) -> Option<i64> {
        self.project_meta.get(&project).and_then(|m| m.1)
    }

    /// The reader sees this project in tiny-projects.
    pub fn sees_project(&self, id: i64) -> bool {
        self.projects.contains_key(&id)
    }

    pub fn task(&self, id: Option<i64>) -> Option<String> {
        id.map(|t| self.tasks.get(&t).map(|(title, _)| title.clone()).unwrap_or_else(|| format!("#{t}")))
    }

    pub fn view(&self, entry: Entry) -> EntryView {
        EntryView {
            user_name: Some(self.user(entry.user_id)),
            project_name: self.project(entry.project_id),
            task_title: self.task(entry.task_id),
            entry,
        }
    }
}

/// Which projects the acting person sees in tiny-projects, asked when a
/// booking names one: time is only booked on a project its booker sees.
pub struct Sight {
    client: TinyProjectsClient,
}

impl Sight {
    /// As the user of `token` (none: auth off, where everything is seen).
    pub fn new(state: &AppState, token: Option<String>) -> Sight {
        Sight { client: projects_client(state, token) }
    }

    /// Fails unless the acting person sees `project`. A hidden project
    /// answers like one that doesn't exist, so ids can't be probed. While
    /// tiny-projects doesn't answer this is 503: booking blind would let
    /// hidden projects through.
    pub async fn check(&self, project: i64) -> AppResult<()> {
        let projects = self.client.list_projects().await.map_err(|_| AppError::Unavailable("tiny-projects can't be reached".into()))?;
        if projects.iter().any(|p| p.id == project) {
            Ok(())
        } else {
            Err(crate::i18n::validation_err(tiny_time_api::ValidationError::new("entry-project-unknown")))
        }
    }
}

/// A tiny-crm client as the reader; none when no CRM is configured.
pub fn crm_client(state: &AppState, token: Option<String>) -> Option<tiny_crm_client::TinyCrmClient> {
    if state.crm_url.is_empty() {
        return None;
    }
    let client = tiny_crm_client::TinyCrmClient::with_timeout(state.crm_url.clone(), Duration::from_secs(2));
    Some(match token.or_else(tiny_core::config::stack_secret_from_env) {
        Some(t) => client.with_stack_secret(t),
        None => client,
    })
}

/// A tiny-projects client as the reader.
pub fn projects_client(state: &AppState, token: Option<String>) -> TinyProjectsClient {
    let client = TinyProjectsClient::with_timeout(state.projects_url.clone(), Duration::from_secs(2));
    match token.or_else(tiny_core::config::stack_secret_from_env) {
        Some(t) => client.with_user_token(t),
        None => client,
    }
}
