//! tiny-crm's embedded Fluent messages and validation-error rendering
//! (i18n plan steps 2–5). The shared chrome comes from tiny-ui's
//! suite.ftl via `tiny_ui::translator`.

use axum::http::HeaderMap;
use tiny_core::error::AppError;
use tiny_core::i18n::{resolve_locale, Locale, Tr};

pub const CRM_FTL_EN: &str = include_str!("../locales/en/crm.ftl");
pub const CRM_FTL_DE: &str = include_str!("../locales/de/crm.ftl");

/// Per-request translator for templates: the shared suite messages
/// plus the app's own, in the request's locale.
pub fn tr(headers: &HeaderMap) -> Tr {
    tiny_ui::translator(resolve_locale(headers), "crm", &[("en", CRM_FTL_EN), ("de", CRM_FTL_DE)])
}

/// Fixed-English translator for machine-facing surfaces (REST API
/// error messages, MCP): always English regardless of request locale.
pub fn tr_en() -> Tr {
    tiny_ui::translator(Locale::En, "crm", &[("en", CRM_FTL_EN), ("de", CRM_FTL_DE)])
}

/// Render a contract `ValidationError` as a 400 whose JSON body
/// carries both the English message and the stable code.
pub fn validation_err(e: tiny_crm_api::ValidationError) -> AppError {
    AppError::bad_request_code(e.code, tr_en().t_code(e.code, &e.args))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr_de() -> Tr {
        let mut headers = HeaderMap::new();
        headers.insert("accept-language", "de".parse().unwrap());
        tr(&headers)
    }

    /// Every validation code tiny-crm-api can return must render a
    /// real message in both locales — a missing or misspelled ftl key
    /// would silently fall back to the code itself (i18n step 5).
    #[test]
    fn validation_codes_render_in_en_and_de() {
        let cases: &[(&str, &[(&str, &str)])] = &[
            ("name-required", &[]),
            ("import-field-twice", &[("field", "Email")]),
            ("import-name-unmapped", &[]),
            ("import-too-many-rows", &[("max", "10000")]),
            ("title-required", &[]),
            ("subject-required", &[]),
            ("body-required", &[]),
            ("email-invalid", &[("value", "nope")]),
            ("status-invalid", &[("allowed", "open, pending, closed")]),
            ("stage-invalid", &[("allowed", "lead, qualified, proposal, won, lost")]),
            ("direction-invalid", &[("allowed", "inbound, outbound")]),
            ("currency-invalid", &[("value", "EU")]),
            ("amount-invalid", &[("value", "$48")]),
            ("ids-invalid", &[]),
            ("emails-limit", &[("max", "100")]),
            ("linked-task-exactly-one", &[]),
            ("linked-task-required", &[]),
            ("mailbox-triage-invalid", &[("allowed", "off, unknown_senders, all")]),
            ("inbox-status-invalid", &[("allowed", "waiting, accepted, dismissed")]),
            ("inbox-contact-invalid", &[("allowed", "create, link, none")]),
            ("inbox-contact-required", &[]),
            ("inbox-reason-invalid", &[("allowed", "marketing, newsletter, spam, other")]),
            ("inbox-ticket-invalid", &[]),
            ("inbox-block-no-address", &[]),
            ("inbox-bulk-size", &[("max", "500")]),
            ("consent-status-invalid", &[("allowed", "unknown, agreed, unsubscribed")]),
            ("consent-source-required", &[]),
            ("consent-source-too-long", &[("max", "200")]),
            ("consent-date-invalid", &[("value", "31.12.2026")]),
            ("consent-date-future", &[]),
            ("consent-email-required", &[]),
            ("consent-unsubscribe-stays", &[]),
            ("consent-person-required", &[]),
            ("import-consent-both", &[]),
        ];
        for (code, args) in cases {
            let args: Vec<(String, String)> = args.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            for t in [tr_en(), tr_de()] {
                let msg = t.t_code(code, &args);
                assert_ne!(msg, *code, "code {code} did not render");
                assert!(!msg.is_empty(), "code {code} rendered empty");
            }
        }
        // Spot-check the German wording actually comes from crm.ftl.
        assert_eq!(tr_de().t_code("subject-required", &[]), "Betreff darf nicht leer sein");
        assert_eq!(
            tr_de().t_code("stage-invalid", &[("allowed".to_string(), "lead".to_string())]),
            "Phase muss einer der folgenden Werte sein: lead"
        );
    }
}

#[cfg(test)]
mod step8_guards {
    //! i18n plan step 8 guards, built on the tiny-core::i18n guard
    //! tooling: ftl key parity, catalog + referenced-key resolution,
    //! validation-code resolution, and the no-bare-English template
    //! scan. `tr.t_enum` prefixes are dynamic (key = prefix-value) and
    //! intentionally skipped by the referenced-key scan; enum label
    //! keys are covered by the parity + catalog checks.

    use super::*;
    use std::path::{Path, PathBuf};
    use tiny_core::i18n::{ftl_keys, html_text_nodes, tr_key_references, Locale};

    const APP_ID: &str = "crm";
    const CONTRACT_SRC: &str = "../tiny-crm-api/src";

    /// Words that are deliberately NOT translated (brands, neutral
    /// tokens, technical identifiers) — the no-bare-English whitelist.
    /// Everything else visible in a template must come from the
    /// message catalog.
    const WHITELIST: &[&str] = &["tiny", "Tiny", "crm", "CRM", "API", "EN", "DE"];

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
        tiny_ui::translator(Locale::De, APP_ID, &[("en", CRM_FTL_EN), ("de", CRM_FTL_DE)])
    }

    /// Guard 1: the app's ftl files define exactly the same keys in
    /// every locale.
    #[test]
    fn ftl_key_parity() {
        let en = ftl_keys(CRM_FTL_EN);
        let de = ftl_keys(CRM_FTL_DE);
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
        let keys: std::collections::BTreeSet<String> = ftl_keys(CRM_FTL_EN).union(&ftl_keys(CRM_FTL_DE)).cloned().collect();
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
    /// exists as a message key in both locales (app ftl or suite.ftl).
    #[test]
    fn validation_codes_resolve() {
        let mut files = Vec::new();
        collect_files(&crate_file(CONTRACT_SRC), "rs", &mut files);
        assert!(!files.is_empty(), "no contract files scanned");
        let app_en = ftl_keys(CRM_FTL_EN);
        let app_de = ftl_keys(CRM_FTL_DE);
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

    /// Every form label in the templates names its control (`for`/`id`),
    /// instead of relying on nav.js's fallback.
    #[test]
    fn form_labels_name_their_control() {
        let mut files = Vec::new();
        collect_files(&crate_file("templates"), "html", &mut files);
        assert!(!files.is_empty(), "no templates scanned");
        let mut offenders = Vec::new();
        for f in files {
            let src = std::fs::read_to_string(&f).unwrap();
            for tag in tiny_ui::a11y::labels_without_for(&src) {
                offenders.push(format!("{tag} in {}", f.display()));
            }
        }
        assert!(offenders.is_empty(), "labels without for: {offenders:?}");
    }
}
