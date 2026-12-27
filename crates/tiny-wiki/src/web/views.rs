//! View models and templates.

use super::*;

/// A link to a page, for breadcrumbs, children and backlinks.
pub(crate) struct PageLink {
    pub title: String,
    pub path: String,
}

impl From<&PageSummary> for PageLink {
    fn from(p: &PageSummary) -> Self {
        Self { title: p.title.clone(), path: page_path(p.id, &p.slug) }
    }
}

/// A row of the page tree.
pub(crate) struct TreeRow {
    pub title: String,
    pub path: String,
    pub depth: usize,
    pub is_template: bool,
    pub updated: String,
}

/// The pages as a tree, flattened depth-first (children by title).
pub(crate) fn tree_rows(pages: &[PageSummary], fmt: &Fmt) -> Vec<TreeRow> {
    use std::collections::{HashMap, HashSet};
    let ids: HashSet<i64> = pages.iter().map(|p| p.id).collect();
    let mut kids: HashMap<Option<i64>, Vec<&PageSummary>> = HashMap::new();
    for p in pages {
        // A parent that is gone (trash) makes the page a root.
        let parent = p.parent_id.filter(|id| ids.contains(id));
        kids.entry(parent).or_default().push(p);
    }
    let mut out = Vec::new();
    let mut stack: Vec<(&PageSummary, usize)> = kids.get(&None).map(|v| v.iter().rev().map(|p| (*p, 0)).collect()).unwrap_or_default();
    let mut seen = HashSet::new();
    while let Some((p, depth)) = stack.pop() {
        if !seen.insert(p.id) {
            continue;
        }
        out.push(TreeRow {
            title: p.title.clone(),
            path: page_path(p.id, &p.slug),
            depth: depth.min(6),
            is_template: p.is_template,
            updated: fmt.date(&p.updated_at),
        });
        if let Some(children) = kids.get(&Some(p.id)) {
            for c in children.iter().rev() {
                stack.push((c, depth + 1));
            }
        }
    }
    out
}

/// A row of the sidebar's page tree.
pub(crate) struct SideRow {
    pub id: i64,
    pub title: String,
    pub path: String,
    pub depth: usize,
    pub has_children: bool,
    pub is_current: bool,
    /// Shown: a root, or every ancestor is open.
    pub visible: bool,
    /// Its children are shown.
    pub open: bool,
    pub is_template: bool,
}

/// The sidebar tree: like [`tree_rows`], with the path to `current` open.
/// Rows below a closed page are still sent (hidden), so opening one
/// needs no request.
pub(crate) fn side_rows(pages: &[PageSummary], current: Option<i64>) -> Vec<SideRow> {
    use std::collections::{HashMap, HashSet};
    let ids: HashSet<i64> = pages.iter().map(|p| p.id).collect();
    let parent_of: HashMap<i64, Option<i64>> = pages.iter().map(|p| (p.id, p.parent_id.filter(|id| ids.contains(id)))).collect();
    let mut open: HashSet<i64> = HashSet::new();
    let mut at = current.and_then(|c| parent_of.get(&c).copied().flatten());
    while let Some(id) = at {
        if !open.insert(id) {
            break;
        }
        at = parent_of.get(&id).copied().flatten();
    }
    let has_children: HashSet<i64> = parent_of.values().filter_map(|p| *p).collect();
    let fmt = Fmt::new(tiny_core::i18n::Locale::En);
    let mut out: Vec<SideRow> = Vec::new();
    // Each row is visible when its parent is visible and open.
    let mut visible_open: Vec<bool> = Vec::new();
    for row in tree_rows(pages, &fmt) {
        let id = row.path.trim_start_matches("/p/").split('-').next().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
        visible_open.truncate(row.depth);
        let visible = visible_open.iter().all(|v| *v);
        let is_open = open.contains(&id);
        visible_open.push(visible && is_open);
        out.push(SideRow {
            id,
            title: row.title,
            path: row.path,
            depth: row.depth,
            has_children: has_children.contains(&id),
            is_current: Some(id) == current,
            visible,
            open: is_open,
            is_template: row.is_template,
        });
    }
    out
}

#[derive(Template)]
#[template(path = "_sidebar.html")]
pub(crate) struct SidebarTemplate {
    pub tr: Tr,
    pub rows: Vec<SideRow>,
}

#[derive(Clone)]
pub(crate) struct SelectOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// Parent choices: every page except `exclude` (the page itself).
pub(crate) fn parent_options(pages: &[PageSummary], exclude: Option<i64>, current: Option<i64>, tr: &Tr) -> Vec<SelectOption> {
    let fmt = Fmt::new(tr.locale());
    let mut out = vec![SelectOption { value: String::new(), label: tr.t("parent-none"), selected: current.is_none() }];
    for row in tree_rows(pages, &fmt) {
        let id = row.path.trim_start_matches("/p/").split('-').next().and_then(|s| s.parse::<i64>().ok());
        if id.is_none() || id == exclude {
            continue;
        }
        out.push(SelectOption {
            value: id.unwrap().to_string(),
            label: format!("{}{}", "  ".repeat(row.depth).replace(' ', "\u{a0}"), row.title),
            selected: id == current,
        });
    }
    out
}

/// One line of a diff.
pub(crate) struct DiffLine {
    /// `add`, `del` or `same`.
    pub kind: &'static str,
    pub text: String,
}

/// Line diff from `old` to `new`; long unchanged stretches are folded.
pub(crate) fn diff_lines(old: &str, new: &str) -> Vec<DiffLine> {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old, new);
    let mut out = Vec::new();
    for group in diff.grouped_ops(3) {
        if !out.is_empty() {
            out.push(DiffLine { kind: "fold", text: "…".into() });
        }
        for op in group {
            for change in diff.iter_changes(&op) {
                let kind = match change.tag() {
                    ChangeTag::Insert => "add",
                    ChangeTag::Delete => "del",
                    ChangeTag::Equal => "same",
                };
                out.push(DiffLine { kind, text: change.value().trim_end_matches('\n').to_string() });
            }
        }
    }
    out
}

// ---- Templates ----

#[derive(Template)]
#[template(path = "home.html")]
pub(crate) struct HomeTemplate {
    pub tr: Tr,
    pub recent: Vec<TreeRow>,
    pub tree: Vec<TreeRow>,
    pub missing: Vec<(String, i64)>,
}

#[derive(Template)]
#[template(path = "pages.html")]
pub(crate) struct PagesTemplate {
    pub tr: Tr,
    pub tree: Vec<TreeRow>,
}

#[derive(Template)]
#[template(path = "page.html")]
pub(crate) struct PageTemplate {
    pub tr: Tr,
    pub id: i64,
    pub title: String,
    pub path: String,
    pub html: String,
    pub is_template: bool,
    pub meta: String,
    pub crumbs: Vec<PageLink>,
    pub children: Vec<PageLink>,
    pub backlinks: Vec<PageLink>,
    /// `wiki.pages.delete` (plan permissions.md).
    pub can_delete: bool,
    pub share_count: usize,
    /// For editing in place: the Markdown and the revision it is.
    pub body: String,
    pub revision_id: i64,
    /// Kept when a conflict hands the text to the edit form.
    pub parent_id: String,
    /// Who sees the page, and the access form (ADR 37).
    pub access: AccessView,
    /// Set when the trash just refused the page.
    pub trash_blocked: Option<TrashBlockedView>,
    /// Why a change to the page was just refused; empty without one.
    pub error: String,
}

/// Why the trash refused a page: the subpages in the way that the
/// reader sees. Hidden ones are never named.
pub(crate) struct TrashBlockedView {
    pub live: Vec<PageLink>,
    /// Titles of subpages that are in the trash themselves (no page to
    /// link to).
    pub trashed: Vec<String>,
    pub hidden: bool,
}

impl TrashBlockedView {
    pub fn names_any(&self) -> bool {
        !self.live.is_empty() || !self.trashed.is_empty()
    }
}

pub(crate) struct GroupOption {
    pub id: i64,
    pub name: String,
    pub checked: bool,
}

/// A page's access, for its toolbar and meta line.
#[derive(Default)]
pub(crate) struct AccessView {
    /// Members and admins change access and share links; guests don't.
    pub is_member: bool,
    /// This page's own restriction, as group names ("" = none).
    pub restricted_to: String,
    /// "Restricted by page X: groups" when a page above restricts it.
    pub inherited: String,
    pub groups: Vec<GroupOption>,
    /// tiny-auth's group directory couldn't be read (dev mode, outage).
    pub directory_missing: bool,
}

impl AccessView {
    pub fn is_restricted(&self) -> bool {
        !self.restricted_to.is_empty() || !self.inherited.is_empty()
    }
}

impl PageTemplate {
    pub fn editor_config(&self) -> String {
        editor_config(&self.tr)
    }

    /// The page's Markdown for the in-place editor, safe inside <script>.
    pub fn source_json(&self) -> String {
        serde_json::json!({ "title": self.title, "body": self.body }).to_string().replace('<', "\\u003c")
    }
}

pub(crate) struct EditForm {
    pub action: String,
    pub heading: String,
    pub title: String,
    pub body: String,
    pub note: String,
    pub is_template: bool,
    pub parent_options: Vec<SelectOption>,
    pub base_revision_id: i64,
    pub cancel_url: String,
    pub error: String,
    /// Starting points for a new page (empty when editing).
    pub template_options: Vec<SelectOption>,
    /// Set when the save was refused because the page changed.
    pub conflict: Option<Conflict>,
}

pub(crate) struct Conflict {
    pub by: String,
    pub at: String,
    pub current_body: String,
    pub diff: Vec<DiffLine>,
}

#[derive(Template)]
#[template(path = "edit.html")]
pub(crate) struct EditTemplate {
    pub tr: Tr,
    pub form: EditForm,
}

/// Labels of the rich editor (Milkdown Crepe, ADR 34): Crepe's locale
/// keys and the wiki's own, with the wiki.ftl key for each.
const CREPE_LOCALE: &[(&str, &str)] = &[
    ("common.confirm", "rich-confirm"),
    ("placeholder.text", "rich-placeholder"),
    ("format.bold", "rich-bold"),
    ("format.italic", "rich-italic"),
    ("format.strikethrough", "rich-strikethrough"),
    ("format.inlineCode", "rich-inline-code"),
    ("format.link", "rich-link"),
    ("block.paragraph", "rich-paragraph"),
    ("block.heading1", "rich-heading1"),
    ("block.heading2", "rich-heading2"),
    ("block.heading3", "rich-heading3"),
    ("block.heading4", "rich-heading4"),
    ("block.heading5", "rich-heading5"),
    ("block.heading6", "rich-heading6"),
    ("block.quote", "rich-quote"),
    ("block.divider", "rich-divider"),
    ("block.bulletList", "rich-bullet-list"),
    ("block.orderedList", "rich-ordered-list"),
    ("block.taskList", "rich-task-list"),
    ("block.table", "rich-table"),
    ("block.codeBlock", "rich-code-block"),
    ("slashMenu.textGroup", "rich-group-text"),
    ("slashMenu.listGroup", "rich-group-list"),
    ("slashMenu.advancedGroup", "rich-group-advanced"),
    ("slashMenu.componentGroup", "rich-group-components"),
    ("slashMenu.text", "rich-text"),
    ("slashMenu.bulletList", "rich-bullet-list"),
    ("slashMenu.orderedList", "rich-ordered-list"),
    ("slashMenu.taskList", "rich-task-list"),
    ("slashMenu.codeBlock", "rich-code-block"),
    ("blockHandle.add", "rich-add-block"),
    ("link.placeholder", "rich-link-placeholder"),
    ("link.copy", "rich-link-copy"),
    ("link.edit", "rich-link-edit"),
    ("link.remove", "rich-link-remove"),
    ("code.noLanguage", "rich-code-plain"),
    ("table.addRow", "rich-table-add-row"),
    ("table.addColumn", "rich-table-add-column"),
    ("table.deleteRow", "rich-table-delete-row"),
    ("table.deleteColumn", "rich-table-delete-column"),
    ("table.alignLeft", "rich-table-align-left"),
    ("table.alignCenter", "rich-table-align-center"),
    ("table.alignRight", "rich-table-align-right"),
];
const EDITOR_TEXT: &[(&str, &str)] = &[
    ("bodyLabel", "field-body"),
    ("placeholder", "rich-placeholder"),
    ("slashGroup", "rich-group-suite"),
    ("slashLink", "rich-link-to"),
    ("pickerLabel", "rich-picker-label"),
    ("pickerPlaceholder", "rich-picker-placeholder"),
    ("pickerHint", "rich-picker-hint"),
    ("pickerPageByTitle", "rich-picker-page-by-title"),
    ("titleLabel", "field-title"),
    ("saving", "inline-saving"),
    ("saved", "inline-saved"),
    ("unsaved", "inline-unsaved"),
    ("saveFailed", "inline-save-failed"),
    ("conflict", "inline-conflict"),
    ("openFull", "inline-open-full"),
    ("done", "inline-done"),
];

/// JSON for `<script type="application/json" id="wiki-editor-config">`.
pub(crate) fn editor_config(tr: &Tr) -> String {
    let pick = |table: &[(&str, &str)]| -> serde_json::Map<String, serde_json::Value> {
        table.iter().map(|(k, ftl)| (k.to_string(), serde_json::Value::String(tr.t(ftl)))).collect()
    };
    let json = serde_json::json!({ "locale": pick(CREPE_LOCALE), "text": pick(EDITOR_TEXT) }).to_string();
    // Safe inside <script>: no "</script>" or "<!--" can appear.
    json.replace('<', "\\u003c")
}

impl EditTemplate {
    pub fn editor_config(&self) -> String {
        editor_config(&self.tr)
    }
}

#[derive(Template)]
#[template(path = "_preview.html")]
pub(crate) struct PreviewTemplate {
    pub tr: Tr,
    pub html: String,
}

pub(crate) struct RevisionRow {
    pub id: i64,
    pub author: String,
    pub note: String,
    pub at: String,
    pub current: bool,
}

#[derive(Template)]
#[template(path = "history.html")]
pub(crate) struct HistoryTemplate {
    pub tr: Tr,
    pub title: String,
    pub path: String,
    pub revisions: Vec<RevisionRow>,
}

#[derive(Template)]
#[template(path = "revision.html")]
pub(crate) struct RevisionTemplate {
    pub tr: Tr,
    pub title: String,
    pub path: String,
    pub rev: RevisionRow,
    pub html: String,
    pub diff: Vec<DiffLine>,
    pub has_previous: bool,
}

pub(crate) struct ShareRow {
    pub id: i64,
    pub by: String,
    pub created: String,
    pub expires: String,
}

#[derive(Template)]
#[template(path = "share.html")]
pub(crate) struct ShareTemplate {
    pub tr: Tr,
    pub id: i64,
    pub title: String,
    pub path: String,
    pub links: Vec<ShareRow>,
    /// The first day a link can expire on.
    pub today: String,
    /// The address of the link this request created, shown once.
    pub new_url: String,
    pub error: String,
}

pub(crate) struct TrashRow {
    pub id: i64,
    pub title: String,
    pub by: String,
    pub at: String,
}

#[derive(Template)]
#[template(path = "trash.html")]
pub(crate) struct TrashTemplate {
    pub tr: Tr,
    pub rows: Vec<TrashRow>,
    pub days: i64,
}

#[derive(Template)]
#[template(path = "public.html")]
pub(crate) struct PublicTemplate {
    pub tr: Tr,
    pub title: String,
    pub html: String,
    pub updated: String,
}
