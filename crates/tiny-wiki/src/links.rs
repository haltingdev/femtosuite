//! Links into the suite: where a record lives (paths and public URLs)
//! and what it is called (names resolved at read time through the
//! typed clients, ADR 5/16).
//!
//! Names are looked up with the **reader's own token**, so a page never
//! shows the name of a ticket its reader may not see (ADR 32). An app
//! that is down, slow or says "not found" leaves the link with its id
//! (ADR 6).

use std::collections::HashMap;
use std::time::Duration;

use tiny_core::config::SuiteApp;
use tiny_crm_client::TinyCrmClient;
use tiny_orders_client::TinyOrdersClient;
use tiny_projects_client::TinyProjectsClient;
use tiny_wiki_api::SuiteRef;

/// Per-app timeout for name lookups.
const TIMEOUT: Duration = Duration::from_secs(2);

/// The suite apps the wiki links into.
#[derive(Clone)]
pub struct SuiteLinks {
    apps: Vec<(String, String, String)>, // (id, api url, public url)
}

impl SuiteLinks {
    pub fn from_registry(apps: Vec<SuiteApp>) -> Self {
        Self { apps: apps.into_iter().map(|a| (a.id.to_string(), a.url, a.public_url)).collect() }
    }

    pub fn from_env() -> Self {
        Self::from_registry(tiny_core::config::suite_apps())
    }

    fn api_url(&self, app: &str) -> Option<&str> {
        self.apps.iter().find(|(id, ..)| id == app).map(|(_, url, _)| url.as_str())
    }

    fn public_url(&self, app: &str) -> Option<&str> {
        self.apps.iter().find(|(id, ..)| id == app).map(|(_, _, p)| p.as_str())
    }

    /// The browser URL of a record (wiki pages stay relative). `path`
    /// overrides the usual one. `None` while the org doesn't use the app or
    /// the area it is in (ADR 97): the link would lead nowhere.
    pub fn href(&self, r: &SuiteRef, path: Option<&str>) -> Option<String> {
        if !tiny_core::features::record_on(&r.app, &r.kind) {
            return None;
        }
        let path = match path {
            Some(p) => p.to_string(),
            None => record_path(r)?,
        };
        if r.app == "wiki" {
            return Some(path);
        }
        Some(format!("{}{}", self.public_url(&r.app)?, path))
    }

    /// The record behind a suite page URL, e.g.
    /// `https://crm.example.com/contacts/12` → `crm:contact:12`.
    pub fn url_to_ref(&self, url: &str) -> Option<SuiteRef> {
        for (app, api, public) in &self.apps {
            for base in [public, api] {
                if let Some(path) = url.strip_prefix(base.as_str()) {
                    if let Some(r) = path_to_ref(app, path) {
                        return Some(r);
                    }
                }
            }
        }
        None
    }

    /// Display names for the given records, looked up with `token`.
    /// Records that could not be resolved are missing from the map.
    pub async fn resolve(&self, refs: &[SuiteRef], token: Option<&str>) -> HashMap<SuiteRef, Resolved> {
        let mut names = HashMap::new();
        // A record in an area that is switched off isn't asked for (ADR 97).
        let refs: Vec<&SuiteRef> = refs.iter().filter(|r| tiny_core::features::record_on(&r.app, &r.kind)).collect();
        let ids = |app: &str, kind: &str| -> Vec<i64> { refs.iter().filter(|r| r.app == app && r.kind == kind).map(|r| r.id).collect() };
        // CRM
        if refs.iter().any(|r| r.app == "crm") {
            if let Some(url) = self.api_url("crm") {
                if tiny_core::availability::is_available(url).await {
                    let mut crm = TinyCrmClient::with_timeout(url, TIMEOUT);
                    if let Some(t) = token {
                        crm = crm.with_stack_secret(t);
                    }
                    let contacts = ids("crm", "contact");
                    let deals = ids("crm", "deal");
                    let (c, d, companies) = tokio::join!(
                        async {
                            if contacts.is_empty() {
                                Ok(vec![])
                            } else {
                                crm.list_contacts_by_ids(&contacts).await
                            }
                        },
                        async {
                            if deals.is_empty() {
                                Ok(vec![])
                            } else {
                                crm.list_deals_by_ids(&deals).await
                            }
                        },
                        async {
                            if ids("crm", "company").is_empty() {
                                Ok(vec![])
                            } else {
                                crm.list_companies().await
                            }
                        },
                    );
                    for x in c.unwrap_or_default() {
                        names.insert(SuiteRef::new("crm", "contact", x.id), Resolved::name(x.name));
                    }
                    for x in d.unwrap_or_default() {
                        names.insert(SuiteRef::new("crm", "deal", x.id), Resolved::name(x.title));
                    }
                    let wanted = ids("crm", "company");
                    for x in companies.unwrap_or_default() {
                        if wanted.contains(&x.id) {
                            names.insert(SuiteRef::new("crm", "company", x.id), Resolved::name(x.name));
                        }
                    }
                    let tickets = futures_all(ids("crm", "ticket"), |id| {
                        let crm = crm.clone();
                        async move { crm.get_ticket(id).await.ok().map(|t| (id, format!("#{id} {}", t.subject))) }
                    })
                    .await;
                    for (id, name) in tickets {
                        names.insert(SuiteRef::new("crm", "ticket", id), Resolved::name(name));
                    }
                }
            }
        }
        // Projects
        if refs.iter().any(|r| r.app == "projects") {
            if let Some(url) = self.api_url("projects") {
                if tiny_core::availability::is_available(url).await {
                    let mut p = TinyProjectsClient::with_timeout(url, TIMEOUT);
                    if let Some(t) = token {
                        p = p.with_user_token(t);
                    }
                    let wanted = ids("projects", "project");
                    if !wanted.is_empty() {
                        for x in p.list_projects().await.unwrap_or_default() {
                            if wanted.contains(&x.id) {
                                names.insert(SuiteRef::new("projects", "project", x.id), Resolved::name(x.name));
                            }
                        }
                    }
                    let tasks = futures_all(ids("projects", "task"), |id| {
                        let p = p.clone();
                        async move { p.get_task(id).await.ok().map(|t| (id, t.title)) }
                    })
                    .await;
                    for (id, name) in tasks {
                        names.insert(SuiteRef::new("projects", "task", id), Resolved::name(name));
                    }
                }
            }
        }
        // Orders
        if refs.iter().any(|r| r.app == "orders") {
            if let Some(url) = self.api_url("orders") {
                if tiny_core::availability::is_available(url).await {
                    let mut o = TinyOrdersClient::with_timeout(url, TIMEOUT);
                    if let Some(t) = token {
                        o = o.with_stack_secret(t);
                    }
                    let orders = futures_all(ids("orders", "order"), |id| {
                        let o = o.clone();
                        async move { o.get_order(id).await.ok().map(|x| (id, x.order.external_id)) }
                    })
                    .await;
                    for (id, name) in orders {
                        names.insert(SuiteRef::new("orders", "order", id), Resolved::name(name));
                    }
                    let invoices = futures_all(ids("orders", "invoice"), |id| {
                        let o = o.clone();
                        async move { o.get_invoice(id).await.ok().map(|x| (id, x.invoice.number.unwrap_or_else(|| format!("#{id}")))) }
                    })
                    .await;
                    for (id, name) in invoices {
                        // Invoices have their own page (ADR 39).
                        names.insert(SuiteRef::new("orders", "invoice", id), Resolved { name, path: Some(format!("/invoices/{id}")) });
                    }
                }
            }
        }
        names
    }
}

/// A resolved record: its name, and its page when that is not the
/// usual [`record_path`].
#[derive(Debug, Clone)]
pub struct Resolved {
    pub name: String,
    pub path: Option<String>,
}

impl Resolved {
    fn name(name: String) -> Self {
        Self { name, path: None }
    }
}

/// Run one lookup per id concurrently; keep the ones that answered.
async fn futures_all<F, Fut, T>(ids: Vec<i64>, f: F) -> Vec<T>
where
    F: Fn(i64) -> Fut,
    Fut: std::future::Future<Output = Option<T>> + Send + 'static,
    T: Send + 'static,
{
    let mut set = tokio::task::JoinSet::new();
    for id in ids.into_iter().take(50) {
        set.spawn(f(id));
    }
    let mut out = Vec::new();
    while let Some(r) = set.join_next().await {
        if let Ok(Some(v)) = r {
            out.push(v);
        }
    }
    out
}

/// The path of a record's page in its app.
pub fn record_path(r: &SuiteRef) -> Option<String> {
    let id = r.id;
    Some(match (r.app.as_str(), r.kind.as_str()) {
        ("crm", "contact") => format!("/contacts/{id}"),
        ("crm", "company") => format!("/companies/{id}"),
        ("crm", "deal") => format!("/deals/{id}/edit"),
        ("crm", "ticket") => format!("/tickets/{id}"),
        ("projects", "project") => format!("/projects/{id}"),
        ("projects", "task") => format!("/tasks/{id}/edit"),
        ("orders", "order") => format!("/orders/{id}"),
        ("orders", "invoice") => format!("/invoices/{id}"),
        ("wiki", "page") => format!("/p/{id}"),
        _ => return None,
    })
}

/// The record behind a path of `app`, the inverse of [`record_path`].
fn path_to_ref(app: &str, path: &str) -> Option<SuiteRef> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    let (kind, id) = match (app, segs.as_slice()) {
        ("crm", ["contacts", id, ..]) => ("contact", *id),
        ("crm", ["companies", id, ..]) => ("company", *id),
        ("crm", ["deals", id, ..]) => ("deal", *id),
        ("crm", ["tickets", id, ..]) => ("ticket", *id),
        ("projects", ["projects", id, ..]) => ("project", *id),
        ("projects", ["tasks", id, ..]) => ("task", *id),
        ("orders", ["orders", id, ..]) => ("order", *id),
        ("orders", ["invoices", id, ..]) if id.bytes().all(|b| b.is_ascii_digit()) => ("invoice", *id),
        ("wiki", ["p", id_slug, ..]) => ("page", id_slug.split('-').next().unwrap_or("")),
        _ => return None,
    };
    SuiteRef::parse(&format!("{app}:{kind}:{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links() -> SuiteLinks {
        SuiteLinks {
            apps: vec![
                ("crm".into(), "http://crm:3000".into(), "https://crm.example.com".into()),
                ("wiki".into(), "http://wiki:3005".into(), "https://wiki.example.com".into()),
            ],
        }
    }

    #[test]
    fn urls_map_to_records() {
        let l = links();
        assert_eq!(l.url_to_ref("https://crm.example.com/contacts/12"), Some(SuiteRef::new("crm", "contact", 12)));
        assert_eq!(l.url_to_ref("https://crm.example.com/tickets/3?x=1"), Some(SuiteRef::new("crm", "ticket", 3)));
        assert_eq!(l.url_to_ref("https://crm.example.com/contacts"), None);
        assert_eq!(l.url_to_ref("https://wiki.example.com/p/5-onboarding"), Some(SuiteRef::new("wiki", "page", 5)));
        assert_eq!(l.url_to_ref("https://elsewhere.example.com/contacts/1"), None);
    }

    #[test]
    fn records_map_to_urls() {
        let l = links();
        assert_eq!(l.href(&SuiteRef::new("crm", "contact", 12), None).as_deref(), Some("https://crm.example.com/contacts/12"));
        assert_eq!(l.href(&SuiteRef::new("wiki", "page", 5), None).as_deref(), Some("/p/5"));
        assert_eq!(l.href(&SuiteRef::new("projects", "task", 1), None), None, "app not in the registry");
    }
}
