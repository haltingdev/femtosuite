//! tiny-calendar's embedded Fluent messages and validation-error rendering
//! (ADR 30).

use axum::http::HeaderMap;
use tiny_core::error::AppError;
use tiny_core::i18n::{resolve_locale, Locale, Tr};

pub const CALENDAR_FTL_EN: &str = include_str!("../locales/en/calendar.ftl");
pub const CALENDAR_FTL_DE: &str = include_str!("../locales/de/calendar.ftl");

/// Per-request translator for templates.
pub fn tr(headers: &HeaderMap) -> Tr {
    tr_for(resolve_locale(headers))
}

pub fn tr_for(locale: Locale) -> Tr {
    tiny_ui::translator(locale, "calendar", &[("en", CALENDAR_FTL_EN), ("de", CALENDAR_FTL_DE)])
}

/// Fixed-English translator for machine-facing surfaces (REST, MCP).
pub fn tr_en() -> Tr {
    tr_for(Locale::En)
}

/// A contract `ValidationError` as a 400 with message and code.
pub fn validation_err(e: tiny_calendar_api::ValidationError) -> AppError {
    let message = tr_en().t_code(e.code, &e.args);
    AppError::bad_request_coded(e.code, e.args, message)
}

#[cfg(test)]
mod step8_guards {
    //! i18n plan step 8 guards, built on the tiny-core::i18n guard
    //! tooling: ftl key parity, catalog + referenced-key resolution and
    //! validation-code resolution. `tr.t_enum` prefixes are dynamic (key = prefix-value) and
    //! intentionally skipped by the referenced-key scan; enum label
    //! keys are covered by the parity + catalog checks.

    use super::*;
    use std::path::{Path, PathBuf};
    use tiny_core::i18n::{ftl_keys, html_text_nodes, tr_key_references, Locale};

    /// The codes tiny-ical answers with; `ical-occurrence-unknown` is a 404.
    const ICAL_CODES: &[&str] = &[
        "ical-no-event",
        "ical-several-series",
        "ical-too-large",
        "ical-too-many-exceptions",
        "ical-date-invalid",
        "ical-zone-unknown",
        "ical-rule-invalid",
        "ical-rule-unsupported",
        "ical-start-outside-rule",
        "ical-end-before-start",
        "ical-not-repeating",
        "ical-no-series",
        "ical-range-unsupported",
        "ical-address-invalid",
    ];

    const CONTRACT_SRC: &str = "../tiny-calendar-api/src";

    /// Words that are deliberately NOT translated (brands, neutral
    /// tokens, technical identifiers) — the no-bare-English whitelist.
    /// Everything else visible in a template must come from the
    /// message catalog.
    const WHITELIST: &[&str] = &["tiny", "Tiny", "calendar", "Calendar", "EN", "DE", "·"];

    fn collect_files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    collect_files(&p, ext, out);
                } else if p.extension().map(|x| x == ext).unwrap_or(false) {
                    out.push(p);
                }
            }
        }
    }

    fn crate_file(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
    }

    fn de_tr() -> Tr {
        tr_for(Locale::De)
    }

    /// Guard 1: the app's ftl files define exactly the same keys in
    /// every locale.
    #[test]
    fn ftl_key_parity() {
        let en = ftl_keys(CALENDAR_FTL_EN);
        let de = ftl_keys(CALENDAR_FTL_DE);
        assert!(!en.is_empty(), "app ftl must define keys");
        let only_en: Vec<_> = en.difference(&de).collect();
        let only_de: Vec<_> = de.difference(&en).collect();
        assert!(only_en.is_empty() && only_de.is_empty(), "ftl key mismatch: only in en: {only_en:?}, only in de: {only_de:?}");
    }

    /// Guard 1b: every catalog key resolves in both locales through
    /// the real translator (no fallback to the raw key).
    #[test]
    fn catalog_keys_resolve() {
        let en_tr = tr_en();
        let de_tr = de_tr();
        let keys: std::collections::BTreeSet<String> = ftl_keys(CALENDAR_FTL_EN).union(&ftl_keys(CALENDAR_FTL_DE)).cloned().collect();
        for key in keys {
            assert_ne!(en_tr.t(&key), key, "key {key:?} missing in en");
            assert_ne!(de_tr.t(&key), key, "key {key:?} missing in de");
        }
    }

    /// Guard 1c: every static key referenced from templates or Rust
    /// code (tr.t / tr.t_var / tr.t_args / tr.t_code) resolves in both
    /// locales — catches keys used but never defined.
    #[test]
    fn referenced_keys_resolve() {
        let mut files = Vec::new();
        collect_files(&crate_file("templates"), "html", &mut files);
        collect_files(&crate_file("src"), "rs", &mut files);
        assert!(!files.is_empty(), "no files scanned");
        let en_tr = tr_en();
        let de_tr = de_tr();
        let mut missing = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for key in tr_key_references(&src) {
                if key.ends_with(':') {
                    continue; // t_enum prefix — dynamic, see module docs
                }
                if en_tr.t(&key) == key || de_tr.t(&key) == key {
                    missing.push(format!("{key} ({})", f.display()));
                }
            }
        }
        assert!(missing.is_empty(), "unresolvable keys: {missing:?}");
    }

    /// Guard 1d: every validation code emitted by the contract crate
    /// or the server exists as a message key in both locales (app ftl or suite.ftl).
    #[test]
    fn validation_codes_resolve() {
        let mut files = Vec::new();
        collect_files(&crate_file(CONTRACT_SRC), "rs", &mut files);
        collect_files(&crate_file("src"), "rs", &mut files);
        files.retain(|f| !f.ends_with("i18n.rs"));
        for code in ICAL_CODES {
            assert!(ftl_keys(CALENDAR_FTL_EN).contains(*code), "{code}");
        }
        assert!(!files.is_empty(), "no contract files scanned");
        let app_en = ftl_keys(CALENDAR_FTL_EN);
        let app_de = ftl_keys(CALENDAR_FTL_DE);
        let suite_en = ftl_keys(tiny_ui::SUITE_FTL_EN);
        let suite_de = ftl_keys(tiny_ui::SUITE_FTL_DE);
        let mut missing = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            let mut rest = src.as_str();
            while let Some(idx) = rest.find("ValidationError::new(\"") {
                let after = &rest[idx + "ValidationError::new(\"".len()..];
                let end = after.find('"').unwrap();
                let code = &after[..end];
                let in_en = app_en.contains(code) || suite_en.contains(code);
                let in_de = app_de.contains(code) || suite_de.contains(code);
                if !in_en || !in_de {
                    missing.push(format!("{code} (en={in_en}, de={in_de})"));
                }
                rest = &after[end..];
            }
        }
        assert!(missing.is_empty(), "codes without messages: {missing:?}");
    }

    /// Guard 3: templates contain no bare user-visible text outside
    /// the message catalog (whitelist = deliberate exceptions).
    #[test]
    fn no_bare_english_in_templates() {
        let mut files = Vec::new();
        collect_files(&crate_file("templates"), "html", &mut files);
        assert!(!files.is_empty(), "no templates scanned");
        let mut offenders = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for word in html_text_nodes(&src) {
                if !WHITELIST.contains(&word.as_str()) {
                    offenders.push(format!("{word:?} in {}", f.display()));
                }
            }
        }
        assert!(offenders.is_empty(), "bare text in templates (add to WHITELIST only if deliberate): {offenders:?}");
    }
}
