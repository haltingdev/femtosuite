//! Migrations only add things: no dropped or renamed tables or columns,
//! and a new `NOT NULL` column needs a `DEFAULT`. During a release the old
//! and the new version run against the same database, and a rollback
//! starts the old version against a database the new one migrated
//! (see `tiny_core::db::init_pool`). Both only work if the old code still
//! finds every table and column it uses.
//!
//! Dropping triggers and indexes is allowed: no query depends on them.
//! A migration that must break the rule says so on its own line:
//! `-- only-add: exempt, <reason>`. The table rebuilds below predate the
//! rule; applied migrations can't change (sqlx checks their checksums).

use std::path::{Path, PathBuf};

const PREDATE_THE_RULE: [&str; 4] = [
    "tiny-auth/migrations/0004_groups_and_guests.sql",
    "tiny-crm/migrations/0011_mail_triage.sql",
    "tiny-orders/migrations/0006_invoice_number_on_issue.sql",
    "tiny-orders/migrations/0008_invoice_lines.sql",
];

const MARKER: &str = "-- only-add: exempt";

fn migration_files() -> Vec<(String, PathBuf)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for krate in std::fs::read_dir(crates).unwrap() {
        let dir = krate.unwrap().path().join("migrations");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "sql") {
                let rel = path.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/");
                files.push((rel, path));
            }
        }
    }
    files.sort();
    files
}

/// The SQL without `--` comments, upper-cased, with whitespace collapsed.
fn normalise(sql: &str) -> String {
    let code: Vec<&str> = sql.lines().map(|l| l.split("--").next().unwrap()).collect();
    code.join(" ").to_uppercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a migration does that an older binary may not survive.
fn violations(sql: &str) -> Vec<String> {
    let mut found = Vec::new();
    for stmt in normalise(sql).split(';').map(str::trim).filter(|s| !s.is_empty()) {
        if stmt.starts_with("DROP TABLE") || stmt.starts_with("DROP VIEW") {
            found.push(format!("drops something: {stmt}"));
        }
        if stmt.starts_with("ALTER TABLE") {
            if stmt.contains(" DROP COLUMN ") || stmt.contains(" DROP ") {
                found.push(format!("drops a column: {stmt}"));
            }
            if stmt.contains(" RENAME ") {
                found.push(format!("renames something: {stmt}"));
            }
            if stmt.contains(" ADD COLUMN ") && stmt.contains("NOT NULL") && !stmt.contains(" DEFAULT ") {
                found.push(format!("a NOT NULL column needs a DEFAULT: {stmt}"));
            }
        }
    }
    found
}

#[test]
fn migrations_only_add() {
    let files = migration_files();
    assert!(files.len() > 20, "found only {} migrations", files.len());
    let mut problems = Vec::new();
    for (name, path) in &files {
        let sql = std::fs::read_to_string(path).unwrap();
        if PREDATE_THE_RULE.contains(&name.as_str()) || sql.lines().any(|l| l.trim().starts_with(MARKER)) {
            continue;
        }
        for v in violations(&sql) {
            problems.push(format!("{name}: {v}"));
        }
    }
    assert!(problems.is_empty(), "migrations must only add:\n{}", problems.join("\n"));
}

#[test]
fn the_exemptions_still_exist() {
    let names: Vec<String> = migration_files().into_iter().map(|(n, _)| n).collect();
    for exempt in PREDATE_THE_RULE {
        assert!(names.iter().any(|n| n == exempt), "{exempt} is listed but missing");
    }
}

#[test]
fn the_lint_catches_what_it_should() {
    assert!(violations("ALTER TABLE t ADD COLUMN c TEXT;").is_empty());
    assert!(violations("ALTER TABLE t ADD COLUMN c TEXT NOT NULL DEFAULT '';").is_empty());
    assert!(violations("DROP TRIGGER t_search; DROP INDEX i;").is_empty());
    assert!(violations("CREATE TRIGGER tags_search_rename AFTER UPDATE ON tags BEGIN SELECT 1; END;").is_empty());
    assert!(violations("-- we never DROP TABLE here\nSELECT 1;").is_empty());
    assert_eq!(violations("DROP TABLE t;").len(), 1);
    assert_eq!(violations("ALTER TABLE t DROP COLUMN c;").len(), 1);
    assert_eq!(violations("ALTER TABLE t RENAME COLUMN a TO b;").len(), 1);
    assert_eq!(violations("ALTER TABLE t_new RENAME TO t;").len(), 1);
    assert_eq!(violations("alter table t\n  add column c integer not null;").len(), 1);
}
