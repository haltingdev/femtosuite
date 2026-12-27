//! Permissions (plan permissions.md): the capability registry and the
//! record-access rule every app uses.
//!
//! - **Capabilities** are named rights (`app.action`) that admins grant
//!   to groups in tiny-auth. Admins have all of them. An app asks only
//!   for keys declared in [`CAPABILITIES`] (a test checks the sources).
//! - **Restricted records**: a record is open to every member unless it
//!   has rows in its `<record>_groups` table; then only members of those
//!   groups see it. Guests see nothing but restricted records of their
//!   own groups. Admins and the stack secret see everything.

/// Every capability in the suite: key, the app it belongs to, and
/// what it allows (English; the admin page shows the translation
/// `cap-<key with dots as dashes>` from suite.ftl).
pub const CAPABILITIES: &[(&str, &str, &str)] = &[
    ("crm.mailboxes.manage", "crm", "Set up and change mailboxes"),
    ("crm.settings.manage", "crm", "Manage ticket categories and tags"),
    ("orders.sources.manage", "orders", "Set up and change order sources"),
    ("orders.invoices.issue", "orders", "Create, change and delete invoices"),
    ("orders.quotes.manage", "orders", "Create, change, finalise and delete quotes"),
    ("orders.payments.record", "orders", "Record and delete payments and refunds on invoices"),
    ("orders.rates.manage", "orders", "Change service types, bill rates and the rounding of hours"),
    ("orders.settings.manage", "orders", "Change the seller details and how invoices are sent"),
    ("wiki.pages.delete", "wiki", "Delete wiki pages and restore them from the trash"),
    ("files.delete", "files", "Delete files"),
    ("time.entries.approve", "time", "See everyone's hours and approve submitted weeks"),
    ("time.pay.read", "time", "See everyone's pay models, absences and monthly statements"),
    ("time.roster.manage", "time", "Plan and publish the shift roster"),
    ("time.settings.manage", "time", "Change week approval, rounding and who sees the roster"),
    ("mail.domains.manage", "mail", "Set up mail domains and check their DNS records"),
    ("mail.addresses.manage", "mail", "Create, give away, reset and delete email addresses"),
    ("books.receipts.manage", "books", "See and check everyone's receipts and change the categories"),
];

/// Whether `key` is a declared capability.
pub fn is_capability(key: &str) -> bool {
    CAPABILITIES.iter().any(|(k, _, _)| *k == key)
}

/// The translation key of a capability's label (`cap-files-delete`).
pub fn capability_label_key(key: &str) -> String {
    format!("cap-{}", key.replace('.', "-"))
}

/// Who is reading, for record access. Built from the request's caller
/// (`tiny_auth_client::Caller::viewer`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Viewer {
    /// Admins, the stack secret and dev mode: every record.
    All,
    /// A member: open records and restricted records of their groups.
    Member { groups: Vec<i64> },
    /// A guest: only restricted records of their groups.
    Guest { groups: Vec<i64> },
}

impl Viewer {
    pub fn groups(&self) -> &[i64] {
        match self {
            Viewer::All => &[],
            Viewer::Member { groups } | Viewer::Guest { groups } => groups,
        }
    }

    /// Whether a record with this group list (empty: open to members)
    /// is visible. The in-memory twin of [`Viewer::sql_visible`].
    pub fn sees(&self, record_groups: &[i64]) -> bool {
        match self {
            Viewer::All => true,
            Viewer::Member { groups } => record_groups.is_empty() || record_groups.iter().any(|g| groups.contains(g)),
            Viewer::Guest { groups } => record_groups.iter().any(|g| groups.contains(g)),
        }
    }

    /// An SQL condition: the record whose id is `id_expr` is visible,
    /// given its link table `table (<record_col>, group_id)`.
    ///
    /// Only integers and the caller's own identifiers go into the SQL,
    /// so formatting it in is safe; `table`, `record_col` and `id_expr`
    /// must be literals from the app's code.
    pub fn sql_visible(&self, table: &str, record_col: &str, id_expr: &str) -> String {
        let ids = |groups: &[i64]| groups.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let in_group = |groups: &[i64]| {
            if groups.is_empty() {
                "0".to_string()
            } else {
                format!("EXISTS (SELECT 1 FROM {table} WHERE {table}.{record_col} = {id_expr} AND {table}.group_id IN ({}))", ids(groups))
            }
        };
        match self {
            Viewer::All => "1".to_string(),
            Viewer::Member { groups } => {
                format!("(NOT EXISTS (SELECT 1 FROM {table} WHERE {table}.{record_col} = {id_expr}) OR {})", in_group(groups))
            }
            Viewer::Guest { groups } => format!("({})", in_group(groups)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_keys_are_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for (key, app, what) in CAPABILITIES {
            assert!(seen.insert(*key), "duplicate {key}");
            assert!(key.starts_with(&format!("{app}.")), "{key} must start with its app");
            assert!(key.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_'), "{key}");
            assert!(crate::config::SUITE_APPS.iter().any(|(id, ..)| id == app), "{key}: unknown app {app}");
            assert!(!what.is_empty());
        }
        assert_eq!(capability_label_key("files.delete"), "cap-files-delete");
    }

    /// Every capability an app asks for (`require_capability(…, "x")`,
    /// `.can("x")`) is declared, and every declared one is used.
    #[test]
    fn apps_use_declared_capabilities_only() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut sources = Vec::new();
        for e in std::fs::read_dir(&crates).unwrap().flatten() {
            let src = e.path().join("src");
            if src.is_dir() {
                walk(&src, &mut sources);
            }
        }
        let mut used = std::collections::HashSet::new();
        for text in &sources {
            for marker in ["require_capability(", ".can("] {
                for (i, _) in text.match_indices(marker) {
                    let rest = &text[i + marker.len()..];
                    let call = &rest[..rest.find(')').unwrap_or(rest.len())];
                    if let Some(start) = call.find('"') {
                        let key = &call[start + 1..];
                        let Some(end) = key.find('"') else { continue };
                        let key = &key[..end];
                        if key.contains('.') && key.chars().all(|c| c.is_ascii_lowercase() || c == '.' || c == '_') {
                            assert!(is_capability(key), "undeclared capability \"{key}\"");
                            used.insert(key.to_string());
                        }
                    }
                }
            }
        }
        for (key, ..) in CAPABILITIES {
            assert!(used.contains(*key), "capability {key} is declared but no app checks it");
        }
    }

    #[test]
    fn who_sees_what() {
        let member = Viewer::Member { groups: vec![2] };
        let guest = Viewer::Guest { groups: vec![2] };
        assert!(Viewer::All.sees(&[9]));
        assert!(member.sees(&[]) && member.sees(&[1, 2]) && !member.sees(&[3]));
        assert!(!guest.sees(&[]) && guest.sees(&[2]) && !guest.sees(&[3]));
        assert!(!Viewer::Guest { groups: vec![] }.sees(&[]));
    }

    #[tokio::test]
    async fn sql_matches_sees() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().connect("sqlite::memory:").await.unwrap();
        sqlx::raw_sql(
            "CREATE TABLE docs (id INTEGER PRIMARY KEY);
             CREATE TABLE doc_groups (doc_id INTEGER, group_id INTEGER);
             INSERT INTO docs VALUES (1), (2), (3);
             INSERT INTO doc_groups VALUES (2, 10), (3, 20), (3, 30);",
        )
        .execute(&pool)
        .await
        .unwrap();
        let groups_of = |id: i64| match id {
            2 => vec![10],
            3 => vec![20, 30],
            _ => vec![],
        };
        for viewer in [
            Viewer::All,
            Viewer::Member { groups: vec![] },
            Viewer::Member { groups: vec![10] },
            Viewer::Member { groups: vec![30, 99] },
            Viewer::Guest { groups: vec![] },
            Viewer::Guest { groups: vec![20] },
        ] {
            let sql = format!("SELECT id FROM docs WHERE {} ORDER BY id", viewer.sql_visible("doc_groups", "doc_id", "docs.id"));
            let got: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql)).fetch_all(&pool).await.unwrap();
            let want: Vec<i64> = (1..=3).filter(|id| viewer.sees(&groups_of(*id))).collect();
            assert_eq!(got, want, "{viewer:?}");
        }
    }
}

// ---- Records in a tree (folders, pages) ----
//
// A record may be restricted to groups; a caller sees it when they pass
// **every** restricted record on its path (the record and its
// ancestors): a child can narrow access, never widen it. Members see
// unrestricted records and the top level; guests see only records with
// at least one restriction on the path naming one of their groups.
// Admins, the stack secret and dev mode see everything. Apps load the
// whole tree per request (two small queries) and keep the rule here.

use std::collections::HashMap;

pub struct Tree {
    parent: HashMap<i64, Option<i64>>,
    groups: HashMap<i64, Vec<i64>>,
}

impl Tree {
    /// A tree from `(id, parent)` rows and `(record, group)` grants.
    pub fn new(rows: impl IntoIterator<Item = (i64, Option<i64>)>, grants: impl IntoIterator<Item = (i64, i64)>) -> Self {
        let mut groups: HashMap<i64, Vec<i64>> = HashMap::new();
        for (record, group) in grants {
            groups.entry(record).or_default().push(group);
        }
        for g in groups.values_mut() {
            g.sort_unstable();
            g.dedup();
        }
        Self { parent: rows.into_iter().collect(), groups }
    }

    pub fn exists(&self, id: i64) -> bool {
        self.parent.contains_key(&id)
    }

    /// The folder's own restriction (empty: none).
    pub fn own_groups(&self, id: i64) -> Vec<i64> {
        self.groups.get(&id).cloned().unwrap_or_default()
    }

    /// `id` and its ancestors, nearest first. Stops at a cycle.
    fn path(&self, id: i64) -> Vec<i64> {
        let mut out = vec![id];
        let mut cur = id;
        while let Some(Some(p)) = self.parent.get(&cur) {
            if out.contains(p) {
                break;
            }
            out.push(*p);
            cur = *p;
        }
        out
    }

    /// Whether `viewer` sees the folder (`None`: the top level).
    pub fn visible(&self, viewer: &Viewer, folder: Option<i64>) -> bool {
        let groups = match viewer {
            Viewer::All => return true,
            Viewer::Member { groups } | Viewer::Guest { groups } => groups,
        };
        let Some(id) = folder else {
            return matches!(viewer, Viewer::Member { .. });
        };
        if !self.exists(id) {
            return false;
        }
        let mut shared = false;
        for f in self.path(id) {
            if let Some(gs) = self.groups.get(&f) {
                if !gs.iter().any(|g| groups.contains(g)) {
                    return false;
                }
                shared = true;
            }
        }
        matches!(viewer, Viewer::Member { .. }) || shared
    }

    /// The nearest restricted folder on the path above `id` (not `id`
    /// itself) and its groups: "restricted by …" in the UI.
    pub fn inherited(&self, id: i64) -> Option<(i64, Vec<i64>)> {
        self.path(id).into_iter().skip(1).find_map(|f| self.groups.get(&f).map(|g| (f, g.clone())))
    }

    /// Folders a viewer reaches from the top: their visible folders whose
    /// parent they can't see (for members that is the top level; for a
    /// guest, the folders shared with them).
    pub fn roots(&self, viewer: &Viewer) -> Vec<i64> {
        let mut out: Vec<i64> = self
            .parent
            .iter()
            // A member who sees a folder sees its parent too (the parent's
            // restrictions are on the path), so for them this is the top
            // level; for a guest it is what was shared with them.
            .filter(|(id, parent)| self.visible(viewer, Some(**id)) && !parent.is_some_and(|p| self.visible(viewer, Some(p))))
            .map(|(id, _)| *id)
            .collect();
        out.sort_unstable();
        out
    }
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    fn tree() -> Tree {
        // 1 Kunden (open) ── 2 Müller [g10] ── 3 Verträge [g20]
        //                └─ 4 Schmidt (open)
        // 5 Intern [g20]
        Tree {
            parent: [(1, None), (2, Some(1)), (3, Some(2)), (4, Some(1)), (5, None)].into_iter().collect(),
            groups: [(2, vec![10]), (3, vec![20]), (5, vec![20])].into_iter().collect(),
        }
    }

    #[test]
    fn restrictions_add_up_along_the_path() {
        let t = tree();
        let sees = |v: &Viewer| (1..=5).filter(|id| t.visible(v, Some(*id))).collect::<Vec<_>>();
        assert_eq!(sees(&Viewer::All), [1, 2, 3, 4, 5]);
        assert_eq!(sees(&Viewer::Member { groups: vec![] }), [1, 4]);
        assert_eq!(sees(&Viewer::Member { groups: vec![10] }), [1, 2, 4]);
        // In g20 but not g10: Verträge is below Müller, so out of reach.
        assert_eq!(sees(&Viewer::Member { groups: vec![20] }), [1, 4, 5]);
        assert_eq!(sees(&Viewer::Member { groups: vec![10, 20] }), [1, 2, 3, 4, 5]);
        assert_eq!(sees(&Viewer::Guest { groups: vec![10] }), [2]);
        assert_eq!(sees(&Viewer::Guest { groups: vec![] }), Vec::<i64>::new());
        assert!(!t.visible(&Viewer::Guest { groups: vec![10] }, None));
        assert!(t.visible(&Viewer::Member { groups: vec![] }, None));
        assert!(!t.visible(&Viewer::Member { groups: vec![] }, Some(99)), "unknown folder");
    }

    #[test]
    fn roots_and_inheritance() {
        let t = tree();
        assert_eq!(t.roots(&Viewer::Member { groups: vec![10] }), [1]);
        assert_eq!(t.roots(&Viewer::Member { groups: vec![20] }), [1, 5]);
        assert_eq!(t.roots(&Viewer::Guest { groups: vec![10, 20] }), [2, 5]);
        assert_eq!(t.inherited(3), Some((2, vec![10])));
        assert_eq!(t.inherited(2), None);
    }
}
