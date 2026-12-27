//! Suite-wide search (plan `docs/plans/search.md`): the shapes every
//! app's `GET /api/v1/search` answers with, and the SQLite FTS5 helper
//! the apps share.
//!
//! Each app keeps one FTS5 table, `search_index`, created by its own
//! migration with exactly these columns:
//!
//! ```sql
//! CREATE VIRTUAL TABLE search_index USING fts5(
//!     kind UNINDEXED,      -- 'contact', 'ticket', 'page', ...
//!     record_id UNINDEXED, -- the record a hit links to
//!     source_id UNINDEXED, -- the row that produced the text (a message id, say)
//!     title,
//!     body,
//!     tokenize = 'unicode61 remove_diacritics 2'
//! );
//! ```
//!
//! Triggers on the source tables keep it current, so no write path has
//! to remember the index. [`search`] runs a query against it with the
//! caller's own extra filter (the CRM uses that for per-mailbox ticket
//! visibility).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

/// Longest query accepted, in words; the rest is ignored.
pub const MAX_WORDS: usize = 8;
/// Upper bound for `limit`.
pub const MAX_LIMIT: i64 = 50;
/// Default `limit` when the caller gives none.
pub const DEFAULT_LIMIT: i64 = 20;

/// Query parameters of `GET /api/v1/search`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SearchParams {
    /// What to look for. Every word must match (as a word prefix).
    pub q: String,
    /// Most hits to return (default 20, at most 50).
    #[serde(default)]
    pub limit: Option<i64>,
    /// Only these record types, separated by commas, such as
    /// `contact,deal`. All of them without it.
    #[serde(default)]
    pub kinds: Option<String>,
}

impl SearchParams {
    pub fn limit(&self) -> i64 {
        self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
    }

    /// The condition on `s.kind`. A kind stands for its parts too, as
    /// `ticket` for `ticket_message`. Only letters get into the SQL.
    fn kinds_sql(&self) -> String {
        let Some(kinds) = &self.kinds else { return "1".into() };
        let known = |k: &&str| !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase());
        let list: Vec<String> = kinds.split(',').map(str::trim).filter(known).map(|k| format!("'{k}'")).collect();
        format!("substr(s.kind, 1, instr(s.kind || '_', '_') - 1) IN ({})", list.join(", "))
    }
}

/// One app's answer to a search.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResponse {
    /// The app's registry id (`crm`, `projects`, `orders`, `wiki`).
    pub app: String,
    pub hits: Vec<SearchHit>,
}

/// A record that matched.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    /// Record type, e.g. `contact`, `ticket`, `task`, `invoice`, `page`.
    pub kind: String,
    /// The record's id in its app.
    pub id: i64,
    /// Display title, plain text.
    pub title: String,
    /// The title with the matched words marked.
    pub title_parts: Vec<SnippetPart>,
    /// A short piece of the matching text with the matched words
    /// marked; empty when only the title matched.
    pub snippet: Vec<SnippetPart>,
    /// Path of the record's page, relative to the app's base URL.
    pub path: String,
}

/// A piece of text in a snippet; `hit` marks a matched word. Structured
/// text instead of HTML, so the aggregator never inserts another app's
/// markup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SnippetPart {
    pub text: String,
    pub hit: bool,
}

/// Turn user input into a safe FTS5 query: words only (letters, digits,
/// and `@ . - _` inside a word), each as a quoted prefix term, all
/// required. `None` when nothing searchable is left.
pub fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '@' | '.' | '-' | '_')))
        .map(|w| w.trim_matches(|c: char| matches!(c, '.' | '-' | '_')))
        .filter(|w| !w.is_empty())
        .take(MAX_WORDS)
        .map(|w| format!("\"{}\"*", w.replace('"', "")))
        .collect();
    if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    }
}

const MARK_OPEN: char = '\u{2}';
const MARK_CLOSE: char = '\u{3}';

/// Split FTS5 `snippet()`/`highlight()` output (marked with STX/ETX)
/// into parts.
pub fn parse_marked(s: &str) -> Vec<SnippetPart> {
    let mut parts = Vec::new();
    let mut buf = String::new();
    let mut hit = false;
    let flush = |buf: &mut String, hit: bool, parts: &mut Vec<SnippetPart>| {
        if !buf.is_empty() {
            parts.push(SnippetPart { text: std::mem::take(buf), hit });
        }
    };
    for c in s.chars() {
        match c {
            MARK_OPEN => {
                flush(&mut buf, hit, &mut parts);
                hit = true;
            }
            MARK_CLOSE => {
                flush(&mut buf, hit, &mut parts);
                hit = false;
            }
            c => buf.push(c),
        }
    }
    flush(&mut buf, hit, &mut parts);
    parts
}

/// A raw row from `search_index`.
#[derive(Debug, sqlx::FromRow)]
pub struct IndexRow {
    pub kind: String,
    pub record_id: i64,
    pub title: String,
    pub title_marked: String,
    pub snippet: String,
    pub body_hit: i64,
}

/// Run the query of `params` against the app's `search_index`.
///
/// `filter` is extra SQL ANDed into the WHERE clause, written against
/// the alias `s` (e.g. the CRM's ticket visibility); pass `"1"` for
/// none. It is the app's own code, never user input. Hits for the same
/// record (a ticket and three of its messages) are merged: the first,
/// best-ranked one wins. `path` maps a hit to its page.
pub async fn search(
    pool: &SqlitePool,
    params: &SearchParams,
    filter: &str,
    path: impl Fn(&str, i64) -> Option<String>,
) -> Result<Vec<SearchHit>, sqlx::Error> {
    let Some(fts) = fts_query(&params.q) else {
        return Ok(Vec::new());
    };
    let (limit, kinds) = (params.limit(), params.kinds_sql());
    // Fetch more than `limit`: merging duplicates can shrink the list.
    let sql = format!(
        "SELECT s.kind AS kind, CAST(s.record_id AS INTEGER) AS record_id, s.title AS title,
                highlight(search_index, 3, char(2), char(3)) AS title_marked,
                snippet(search_index, 4, char(2), char(3), '…', 16) AS snippet,
                (SELECT COUNT(*) FROM search_index b WHERE b.rowid = s.rowid AND b.body MATCH ?1) AS body_hit
         FROM search_index s
         WHERE search_index MATCH ?1 AND ({filter}) AND {kinds}
         ORDER BY bm25(search_index, 0, 0, 0, 10.0, 1.0)
         LIMIT ?2"
    );
    let rows: Vec<IndexRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql)).bind(&fts).bind(limit * 3).fetch_all(pool).await?;
    let mut seen = std::collections::HashSet::new();
    let mut hits = Vec::new();
    for row in rows {
        // A message hit is reported as its ticket, and so on: the kind
        // a record is shown as is the one before the first '_'.
        let shown_kind = row.kind.split('_').next().unwrap_or(&row.kind).to_string();
        if !seen.insert((shown_kind.clone(), row.record_id)) {
            continue;
        }
        let Some(p) = path(&shown_kind, row.record_id) else {
            continue;
        };
        hits.push(SearchHit {
            kind: shown_kind,
            id: row.record_id,
            title: row.title,
            title_parts: parse_marked(&row.title_marked),
            snippet: if row.body_hit > 0 { parse_marked(&row.snippet) } else { Vec::new() },
            path: p,
        });
        if hits.len() as i64 >= limit {
            break;
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_is_sanitised_to_prefix_words() {
        assert_eq!(fts_query("  "), None);
        assert_eq!(fts_query("\"OR\" NOT *"), Some("\"OR\"* \"NOT\"*".into()));
        assert_eq!(fts_query("jane@example.com"), Some("\"jane@example.com\"*".into()));
        assert_eq!(fts_query("RE-2026-0001"), Some("\"RE-2026-0001\"*".into()));
        assert_eq!(fts_query("Müller, Anna"), Some("\"Müller\"* \"Anna\"*".into()));
        assert_eq!(fts_query("a b c d e f g h i j").unwrap().matches('*').count(), MAX_WORDS);
    }

    #[test]
    fn marked_text_splits_into_parts() {
        assert_eq!(
            parse_marked("Hello \u{2}Jane\u{3} Doe"),
            vec![
                SnippetPart { text: "Hello ".into(), hit: false },
                SnippetPart { text: "Jane".into(), hit: true },
                SnippetPart { text: " Doe".into(), hit: false },
            ]
        );
        assert!(parse_marked("").is_empty());
    }

    #[tokio::test]
    async fn fts5_search_ranks_titles_and_merges_records() {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        sqlx::query(
            "CREATE VIRTUAL TABLE search_index USING fts5(kind UNINDEXED, record_id UNINDEXED, source_id UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2')",
        )
        .execute(&pool)
        .await
        .unwrap();
        for (kind, rid, sid, title, body) in [
            ("ticket", 1, 1, "Login link expired", ""),
            ("ticket_message", 1, 10, "Login link expired", "The login link from today expired"),
            ("ticket_message", 1, 11, "Login link expired", "Still expired"),
            ("contact", 7, 7, "Jane Doe", "notes about the login page"),
            ("contact", 8, 8, "Jürgen Müller", ""),
        ] {
            sqlx::query("INSERT INTO search_index (kind, record_id, source_id, title, body) VALUES (?, ?, ?, ?, ?)")
                .bind(kind)
                .bind(rid)
                .bind(sid)
                .bind(title)
                .bind(body)
                .execute(&pool)
                .await
                .unwrap();
        }
        let path = |k: &str, id: i64| Some(format!("/{k}s/{id}"));
        let q = |q: &str| SearchParams { q: q.into(), ..Default::default() };
        let hits = search(&pool, &q("logi"), "1", path).await.unwrap();
        assert_eq!(hits.len(), 2, "ticket and its messages merge: {hits:?}");
        assert_eq!((hits[0].kind.as_str(), hits[0].id), ("ticket", 1), "title match ranks first");
        assert_eq!(hits[0].path, "/tickets/1");
        assert!(hits[0].title_parts.iter().any(|p| p.hit && p.text == "Login"));
        assert_eq!(hits[1].kind, "contact");
        assert!(hits[1].snippet.iter().any(|p| p.hit && p.text == "login"));

        let hits = search(&pool, &q("muller"), "1", path).await.unwrap();
        assert_eq!(hits.len(), 1, "diacritics are folded");

        let hits = search(&pool, &q("login"), "s.kind = 'contact'", path).await.unwrap();
        assert_eq!(hits.len(), 1, "the app's filter applies");

        assert!(search(&pool, &q("\""), "1", path).await.unwrap().is_empty());

        for (kinds, found) in [("ticket", 1), ("contact, ticket", 2), ("deal", 0), ("", 0), ("x') OR ('1", 0)] {
            let params = SearchParams { kinds: Some(kinds.into()), ..q("login") };
            assert_eq!(search(&pool, &params, "1", path).await.unwrap().len(), found, "{kinds}");
        }
    }
}
