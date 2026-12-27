//! Names in a folder are unique (ADR 80): across files and folders,
//! ignoring upper and lower case and the Unicode form, so that a path
//! means one thing and the folder can exist on macOS and Windows.

use std::collections::HashSet;

use tiny_files_api::MAX_NAME;
use unicode_normalization::UnicodeNormalization;

/// The longest file extension kept behind the number, in characters.
/// Anything longer is part of the name ("Offer no. 7 for Smith").
const MAX_EXTENSION: usize = 10;

/// Two names with the same key can't be in one folder. macOS writes
/// "ü" as two characters, others as one; both are the same name.
pub fn key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase().nfc().collect()
}

/// Whether a name is a file's (the number goes before the extension) or
/// a folder's (it goes to the end).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
}

/// `name` if its key is not in `taken`, else the first free one of
/// "offer (2).pdf", "offer (3).pdf", … at most [`MAX_NAME`] characters.
pub fn free(name: &str, kind: Kind, taken: &HashSet<String>) -> String {
    if !taken.contains(&key(name)) {
        return name.to_string();
    }
    let (stem, ext) = match kind {
        Kind::File => split_extension(name),
        Kind::Folder => (name, ""),
    };
    // One of the first `taken.len() + 1` numbers is free.
    let mut number = 2;
    loop {
        let tail = format!(" ({number}){ext}");
        let room = MAX_NAME.saturating_sub(tail.chars().count());
        let candidate = format!("{}{tail}", stem.chars().take(room).collect::<String>().trim_end());
        if !taken.contains(&key(&candidate)) {
            return candidate;
        }
        number += 1;
    }
}

/// "offer.pdf" as "offer" and ".pdf"; no extension for ".env", "README"
/// and what doesn't look like one.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 => {
            let ext = &name[at + 1..];
            if !ext.is_empty() && ext.chars().count() <= MAX_EXTENSION && ext.chars().all(char::is_alphanumeric) {
                name.split_at(at)
            } else {
                (name, "")
            }
        }
        _ => (name, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn taken(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| key(n)).collect()
    }

    #[test]
    fn case_and_unicode_form_make_no_difference() {
        assert_eq!(key("Offer.PDF"), key("offer.pdf"));
        assert_eq!(key("Mu\u{308}ller"), key("M\u{fc}ller"));
        assert_eq!(key("M\u{dc}LLER"), key("mu\u{308}ller"));
        assert_ne!(key("offer.pdf"), key("offer (2).pdf"));
    }

    #[test]
    fn a_taken_name_gets_the_next_free_number() {
        let file = |name: &str, t: &[&str]| free(name, Kind::File, &taken(t));
        assert_eq!(file("offer.pdf", &[]), "offer.pdf");
        assert_eq!(file("offer.pdf", &["OFFER.pdf"]), "offer (2).pdf");
        assert_eq!(file("offer.pdf", &["offer.pdf", "Offer (2).pdf"]), "offer (3).pdf");
        assert_eq!(file(".env", &[".env"]), ".env (2)");
        assert_eq!(file("README", &["readme"]), "README (2)");
        assert_eq!(file("Offer no. 7 for Smith", &["Offer no. 7 for Smith"]), "Offer no. 7 for Smith (2)");
        assert_eq!(free("Year 20.27", Kind::Folder, &taken(&["year 20.27"])), "Year 20.27 (2)");
    }

    #[test]
    fn a_numbered_name_stays_within_the_limit() {
        let long = format!("{}.pdf", "\u{e4}".repeat(MAX_NAME - 4));
        let numbered = free(&long, Kind::File, &taken(&[&long]));
        assert_eq!(numbered.chars().count(), MAX_NAME);
        assert!(numbered.ends_with(" (2).pdf"));
    }
}
