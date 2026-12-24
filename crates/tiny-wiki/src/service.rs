//! Operations shared by the web UI, the REST API and the MCP server, so
//! all three save pages and draw links the same way.

use std::collections::HashMap;

use tiny_auth_client::Caller;
use tiny_core::error::AppError;
use tiny_core::i18n::Tr;
use tiny_wiki_api::*;

use crate::access::Reader;
use crate::db::{self, SaveError};
use crate::markdown::{self, DrawnLink, LinkTarget, WikiLink};
use crate::AppState;

/// Who a revision is credited to.
pub fn author(caller: Option<&Caller>) -> String {
    caller.map(|c| c.label()).unwrap_or_else(|| "unknown".to_string())
}

/// The link targets of a page's text, as stored for backlinks.
pub fn link_targets(state: &AppState, body: &str) -> Vec<String> {
    markdown::extract_links(body, |u| state.links.url_to_ref(u)).into_iter().map(|l| l.target.key()).collect()
}

pub async fn create(state: &AppState, input: &CreatePage, author: &str) -> Result<Page, AppError> {
    let links = link_targets(state, &input.body);
    let page = db::create_page(&state.pool, input, author, &links).await?;
    tracing::info!(target: "audit", log = "audit", event = "page.created", page_id = page.id, by = %author);
    Ok(page)
}

pub async fn update(state: &AppState, id: i64, input: &UpdatePage, author: &str) -> Result<Page, SaveError> {
    let links = link_targets(state, &input.body);
    let page = db::update_page(&state.pool, id, input, author, &links).await?;
    tracing::info!(target: "audit", log = "audit", event = "page.updated", page_id = id, revision_id = page.revision_id, by = %author);
    Ok(page)
}

/// Saves from editing in place fold into one revision per person
/// while they keep typing (see [`db::autosave_page`]).
pub const AUTOSAVE_FOLD_SECS: i64 = 10 * 60;

/// Autosave title and text from the page view.
pub async fn autosave(state: &AppState, id: i64, title: &str, body: &str, base_revision_id: i64, author: &str) -> Result<Page, SaveError> {
    let links = link_targets(state, body);
    let before = base_revision_id;
    let page = db::autosave_page(&state.pool, id, title, body, base_revision_id, author, &links, AUTOSAVE_FOLD_SECS).await?;
    if page.revision_id != before {
        tracing::info!(target: "audit", log = "audit", event = "page.updated", page_id = id, revision_id = page.revision_id, by = %author, autosave = true);
    }
    Ok(page)
}

/// Append Markdown to a page as a new revision (agent notes, MCP).
/// Only to a page the reader sees.
pub async fn append(state: &AppState, r: &Reader, id: i64, input: &AppendToPage, author: &str) -> Result<Page, AppError> {
    // Retry once if someone saved in between: appending never needs a merge.
    for _ in 0..2 {
        let page = r.get_page(id).await?;
        let body = if page.body.trim().is_empty() {
            input.text.trim_end().to_string()
        } else {
            format!("{}\n\n{}", page.body.trim_end(), input.text.trim_end())
        };
        let update = UpdatePage {
            title: page.title.clone(),
            body,
            parent_id: page.parent_id,
            is_template: page.is_template,
            note: input.note.clone(),
            base_revision_id: page.revision_id,
        };
        update.validate().map_err(crate::i18n::validation_err)?;
        match self::update(state, id, &update, author).await {
            Ok(p) => return Ok(p),
            Err(SaveError::Conflict(_)) => continue,
            Err(e) => return Err(save_err(e)),
        }
    }
    Err(AppError::Conflict("the page keeps changing; try again".to_string()))
}

/// A save error as an HTTP error (409 for conflicts).
pub fn save_err(e: SaveError) -> AppError {
    match e {
        SaveError::Conflict(p) => {
            AppError::Conflict(format!("the page changed since revision you started from; current revision is {}", p.revision_id))
        }
        SaveError::ParentCycle => AppError::bad_request_code("parent-cycle", crate::i18n::tr_en().t("parent-cycle")),
        SaveError::Db(e) => e.into(),
    }
}

/// Everything needed to draw a set of links for one reader: names of
/// suite records the reader may see, and the wiki pages linked by id or
/// title. Built once per page (or editor request), then [`Self::draw`]
/// per link.
pub struct LinkDrawer {
    names: HashMap<SuiteRef, crate::links::Resolved>,
    by_id: HashMap<i64, PageSummary>,
    by_title: HashMap<String, PageSummary>,
    /// Titles of pages that exist but are hidden from the reader: drawn
    /// as plain text, without "create this page".
    hidden_titles: std::collections::HashSet<String>,
    missing_hint: String,
}

impl LinkDrawer {
    pub async fn new(state: &AppState, r: &Reader, links: &[WikiLink], token: Option<&str>, tr: &Tr) -> Self {
        let suite: Vec<SuiteRef> = links
            .iter()
            .filter_map(|l| match &l.target {
                LinkTarget::Ref(r) if r.app != "wiki" => Some(r.clone()),
                _ => None,
            })
            .collect();
        let page_ids: Vec<i64> = links
            .iter()
            .filter_map(|l| match &l.target {
                LinkTarget::Ref(r) if r.app == "wiki" => Some(r.id),
                _ => None,
            })
            .collect();
        let titles: Vec<String> = links
            .iter()
            .filter_map(|l| match &l.target {
                LinkTarget::Title(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        let names = state.links.resolve(&suite, token).await;
        let by_id = r.pages_by_ids(&page_ids).await.unwrap_or_default().into_iter().map(|p| (p.id, p)).collect();
        let mut by_title: HashMap<String, PageSummary> = HashMap::new();
        let (seen, hidden_titles) = r.pages_by_titles(&titles).await.unwrap_or_default();
        for p in seen {
            by_title.entry(p.title.trim().to_lowercase()).or_insert(p);
        }
        LinkDrawer { names, by_id, by_title, hidden_titles, missing_hint: tr.t("link-missing-hint") }
    }

    pub fn draw(&self, l: &WikiLink, links: &crate::links::SuiteLinks) -> DrawnLink {
        match &l.target {
            LinkTarget::Ref(r) if r.app == "wiki" => match self.by_id.get(&r.id) {
                Some(p) => DrawnLink {
                    href: Some(page_path(p.id, &p.slug)),
                    text: l.label.clone().unwrap_or_else(|| p.title.clone()),
                    class: "wiki",
                },
                None => DrawnLink { href: None, text: l.label.clone().unwrap_or_else(|| r.to_string()), class: "missing" },
            },
            LinkTarget::Ref(r) => match self.names.get(r) {
                Some(res) => DrawnLink {
                    href: links.href(r, res.path.as_deref()),
                    text: l.label.clone().unwrap_or_else(|| res.name.clone()),
                    class: "suite",
                },
                // App down, record gone or not visible: keep the link, show the id (ADR 6).
                None => {
                    DrawnLink { href: links.href(r, None), text: l.label.clone().unwrap_or_else(|| r.to_string()), class: "unresolved" }
                }
            },
            LinkTarget::Title(t)
                if self.hidden_titles.contains(&t.trim().to_lowercase()) && !self.by_title.contains_key(&t.trim().to_lowercase()) =>
            {
                DrawnLink { href: None, text: l.label.clone().unwrap_or_else(|| t.clone()), class: "unresolved" }
            }
            LinkTarget::Title(t) => match self.by_title.get(&t.trim().to_lowercase()) {
                Some(p) => DrawnLink {
                    href: Some(page_path(p.id, &p.slug)),
                    text: l.label.clone().unwrap_or_else(|| p.title.clone()),
                    class: "wiki",
                },
                None => DrawnLink {
                    href: Some(format!("/new?title={}", tiny_core::web::urlencode(t))),
                    text: format!("{} {}", l.label.clone().unwrap_or_else(|| t.clone()), self.missing_hint),
                    class: "missing",
                },
            },
        }
    }
}

/// Render a page for a signed-in reader: suite links show the names the
/// reader may see, wiki links point at pages (or at "create this page").
pub async fn render_for_reader(state: &AppState, r: &Reader, body: &str, token: Option<&str>, tr: &Tr) -> String {
    let links = markdown::extract_links(body, |u| state.links.url_to_ref(u));
    let drawer = LinkDrawer::new(state, r, &links, token, tr).await;
    markdown::render(body, |l: &WikiLink| drawer.draw(l, &state.links))
}

/// Render a page for the public (share links): nothing is looked up,
/// suite links show only the label the author wrote, and no link leads
/// into the suite.
pub fn render_public(body: &str, tr: &Tr) -> String {
    let internal = tr.t("link-internal");
    markdown::render(body, |l: &WikiLink| DrawnLink {
        href: None,
        text: match (&l.label, &l.target) {
            (Some(label), _) => label.clone(),
            (None, LinkTarget::Title(t)) => t.clone(),
            (None, LinkTarget::Ref(_)) => internal.clone(),
        },
        class: "internal",
    })
}

/// Move a page to the trash (see [`db::trash_page`]). The caller has
/// checked the capability and that the reader sees the page.
pub async fn trash(state: &AppState, id: i64, by: &str) -> Result<(), db::TrashError> {
    db::trash_page(&state.pool, id, by).await?;
    tracing::info!(target: "audit", log = "audit", event = "page.trashed", page_id = id, by = %by);
    Ok(())
}

/// The subpages that kept a page out of the trash, as `r` may know
/// them: the ones the reader sees, and whether there are others. A
/// hidden subpage is never named, and not counted either.
pub struct TrashBlocked {
    pub seen: Vec<db::BlockingSubpage>,
    pub hidden: bool,
}

impl TrashBlocked {
    pub fn new(r: &Reader, blocking: Vec<db::BlockingSubpage>) -> Self {
        let (seen, hidden): (Vec<_>, Vec<_>) = blocking.into_iter().partition(|b| r.sees(b.id));
        Self { seen, hidden: !hidden.is_empty() }
    }
}

/// A trash error as an HTTP error, with the message in `tr`'s language.
/// The message names the subpages in the way that `r` sees.
pub fn trash_err(e: db::TrashError, r: &Reader, tr: &Tr) -> AppError {
    match e {
        db::TrashError::SubpageAccess(blocking) => {
            let blocked = TrashBlocked::new(r, blocking);
            let mut message = tr.t("trash-subpage-access");
            if !blocked.seen.is_empty() {
                let pages = blocked.seen.iter().map(|b| format!("\"{}\" (id {})", b.title, b.id)).collect::<Vec<_>>().join(", ");
                message = format!("{message} {}", tr.t_var("trash-subpage-access-pages", "pages", pages));
            }
            if blocked.hidden {
                let key = if blocked.seen.is_empty() { "trash-blocked-hidden" } else { "trash-blocked-hidden-too" };
                message = format!("{message} {}", tr.t(key));
            }
            AppError::bad_request_code("trash-subpage-access", message)
        }
        db::TrashError::Db(sqlx::Error::RowNotFound) => AppError::NotFound("page not found".into()),
        db::TrashError::Db(e) => e.into(),
    }
}

// ---- Access (plan permissions.md step 3, ADR 37) ----

/// Why a page's access was not changed.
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

impl From<AppError> for AccessError {
    fn from(e: AppError) -> Self {
        AccessError::App(e)
    }
}

/// Restrict a page and everything below it to `groups` (empty: lift
/// its own restriction). Admins may set anything; members only on pages
/// they see, keeping one of their own groups; guests never.
pub async fn set_access(state: &AppState, who: &Caller, id: i64, groups: &[i64]) -> Result<Page, AccessError> {
    let r = Reader::new(&state.pool, Some(who)).await?;
    r.check(id)?;
    if who.is_guest() || matches!(who, Caller::Public) {
        return Err(AccessError::App(AppError::Forbidden("guests can't change access".into())));
    }
    let mut groups: Vec<i64> = groups.iter().copied().filter(|g| *g > 0).collect();
    groups.sort_unstable();
    groups.dedup();
    if *r.viewer() != tiny_core::access::Viewer::All && !groups.is_empty() && !groups.iter().any(|g| who.groups().contains(g)) {
        return Err(AccessError::Code("access-keep-own-group", Vec::new()));
    }
    if let Ok(Some(known)) = state.auth.list_groups().await {
        if let Some(unknown) = groups.iter().find(|g| !known.iter().any(|k| k.id == **g)) {
            return Err(AccessError::Code("access-group-unknown", vec![("id".into(), unknown.to_string())]));
        }
    }
    db::set_page_groups(&state.pool, id, &groups).await?;
    tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "wiki", kind = "page", id, groups = ?groups, by = %author(Some(who)));
    Ok(Reader::new(&state.pool, Some(who)).await?.get_page(id).await?)
}
