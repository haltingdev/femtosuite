//! Log lines don't show their target (ADR 73), so an event logged to a
//! named target (`audit`, `mail`) says so in a field of its own:
//! `target: "audit", log = "audit", log = "audit", …`. Without it nobody could tell an
//! audit line from any other.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target" && n != "node_modules") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn events_with_a_target_carry_it_as_a_field() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut files = Vec::new();
    rust_files(&crates, &mut files);
    assert!(files.len() > 50, "found the workspace's sources");
    let marker = ["target", ": \""].concat();
    let mut seen = 0;
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (at, _) in text.match_indices(&marker) {
            let rest = &text[at + marker.len()..];
            let Some((name, after)) = rest.split_once('"') else { continue };
            let after = after.trim_start_matches(',').trim_start();
            let line = text[..at].lines().count();
            assert!(
                after.starts_with(&format!("log = \"{name}\"")),
                "{}:{line}: an event with target \"{name}\" needs the field log = \"{name}\" right after it",
                file.display()
            );
            seen += 1;
        }
    }
    assert!(seen > 100, "found the audit events ({seen})");
}
