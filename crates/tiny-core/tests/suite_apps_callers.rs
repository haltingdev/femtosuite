//! Everything that shows apps to people has to leave out those the org
//! doesn't use (ADR 97): `visible_apps()`. What is about addresses or
//! safety takes the full list, `suite_apps()`. So that nobody picks the
//! wrong one by habit, each file that uses the full list stands here
//! with its reason.

use std::path::{Path, PathBuf};

const FULL_LIST: &[(&str, &str)] = &[
    ("tiny-auth/src/web.rs", "names the apps of the capabilities a group has; one that is off is marked"),
    ("tiny-auth/src/service.rs", "where a sign-in may lead back to"),
    ("tiny-books/src/web_reading.rs", "the address of tiny-auth"),
    ("tiny-calendar/src/lib.rs", "its own address; `suite` asks only apps that are on"),
    ("tiny-calendar/src/reminders.rs", "its own address"),
    ("tiny-core/src/availability.rs", "finds out whether an address belongs to an app that is off"),
    ("tiny-core/src/config.rs", "defines both lists"),
    ("tiny-core/src/integrations.rs", "addresses of settings pages; an integration of an app that is off isn't listed"),
    ("tiny-core/src/mcp.rs", "its own host names"),
    ("tiny-core/src/security.rs", "allowed origins"),
    ("tiny-files/src/access.rs", "addresses; an app that is off is answered before"),
    ("tiny-files/src/sync/mod.rs", "its own address"),
    ("tiny-files/src/web.rs", "allowed origins"),
    ("tiny-mail/src/addresses.rs", "its own address"),
    ("tiny-mail/src/service.rs", "its own address"),
    ("tiny-time/src/roster.rs", "its own address, for the link in a mail"),
    ("tiny-ui/src/commands.rs", "a unit test"),
    ("tiny-ui/src/features.rs", "the app's name and the address of tiny-auth"),
    ("tiny-ui/src/lang.rs", "allowed origins and the address of tiny-auth"),
    ("tiny-wiki/src/links.rs", "addresses; whether an app is there is asked through `availability`"),
    ("tiny-wiki/src/web/pages.rs", "its own address"),
];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn whoever_takes_the_full_list_of_apps_has_a_reason() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).unwrap() {
        let src = entry.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    let mut callers: Vec<String> = files
        .iter()
        .filter(|f| std::fs::read_to_string(f).unwrap().lines().any(|l| l.contains("suite_apps()") && !l.trim_start().starts_with("//")))
        .map(|f| f.strip_prefix(crates).unwrap().to_string_lossy().replace('\\', "/"))
        .collect();
    callers.sort();
    let mut known: Vec<&str> = FULL_LIST.iter().map(|(file, _)| *file).collect();
    known.sort();
    assert_eq!(callers, known, "show apps to people with visible_apps(); if this needs all of them, add the file with its reason");
}
