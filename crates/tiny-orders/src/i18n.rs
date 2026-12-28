//! tiny-orders' embedded Fluent messages and validation-error rendering
//! (i18n plan steps 2–5). The shared chrome comes from tiny-ui's
//! suite.ftl via `tiny_ui::translator`.

use axum::http::HeaderMap;
use tiny_core::error::AppError;
use tiny_core::i18n::{resolve_locale, Locale, Tr};

pub const ORDERS_FTL_EN: &str = include_str!("../locales/en/orders.ftl");
pub const ORDERS_FTL_DE: &str = include_str!("../locales/de/orders.ftl");

/// Per-request translator for templates: the shared suite messages
/// plus the app's own, in the request's locale.
pub fn tr(headers: &HeaderMap) -> Tr {
    tiny_ui::translator(resolve_locale(headers), "orders", &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)])
}

/// Fixed-English translator for machine-facing surfaces (REST API
/// error messages, MCP, SyncReport.errors): always English regardless
/// of request locale.
pub fn tr_en() -> Tr {
    tiny_ui::translator(Locale::En, "orders", &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)])
}

/// German translator for documents issued to customers: the e-invoice's
/// notes and reasons (ADR 41). The seller is German, so are its
/// documents.
pub fn tr_de() -> Tr {
    tiny_ui::translator(Locale::De, "orders", &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)])
}

/// Render a contract `ValidationError` as a 400 whose JSON body
/// carries both the English message and the stable code.
pub fn validation_err(e: tiny_orders_api::ValidationError) -> AppError {
    AppError::bad_request_code(e.code, tr_en().t_code(e.code, &e.args))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// App-local codes (orders.ftl) emitted by tiny-orders-api's
    /// `validate*` impls.
    const APP_CODES: &[&str] = &[
        "external-id-required",
        "total-cents-negative",
        "ordered-at-required",
        "line-name-required",
        "line-quantity-positive",
        "line-price-negative",
        "amount-cents-negative",
        "invoice-start-status",
        "mode-invalid",
        "base-url-required",
        "base-url-invalid",
        "fetch-token-other-server",
        "base-url-internal",
        "invoice-delete-not-draft",
        "invoice-transition-invalid",
        "invoice-issued-locked",
        "line-text-required",
        "line-text-too-long",
        "line-quantity-invalid",
        "line-unit-invalid",
        "line-price-invalid",
        "line-tax-invalid",
        "line-source-invalid",
        "line-exemption-reason-required",
        "currency-invalid",
        "tax-case-invalid",
        "service-period-invalid",
        "note-too-long",
        "lines-too-many",
        "receipt-line-invalid",
        "receipt-line-text",
        "invoice-recipient-required",
        "invoice-lines-required",
        "invoice-service-period-required",
        "invoice-issue-required",
        "invoice-recipient-unresolved",
        "order-has-invoice",
        "quote-locked",
        "quote-no-new-version",
        "quote-text-too-long",
        "quote-valid-until-invalid",
        "quote-valid-until-past",
        "quote-valid-days-invalid",
        "quote-recipient-required",
        "quote-recipient-unresolved",
        "quote-lines-required",
        "quote-changed",
        "quote-replaces-accepted",
        "quote-send-expired",
        "quote-send-status",
        "quote-send-failed",
        "quote-not-open",
        "quote-answer-date-invalid",
        "quote-answer-date-range",
        "quote-accept-expired",
        "quote-not-answered",
        "quote-not-accepted",
        "quote-has-invoice",
        "quote-project-not-accepted",
        "quote-has-project",
        "quote-project-forbidden",
        "quote-project-failed",
        "field-too-long",
        "footer-too-long",
        "country-invalid",
        "vat-id-invalid",
        "iban-invalid",
        "bic-invalid",
        "payment-terms-invalid",
        "seller-name-missing",
        "seller-address-missing",
        "seller-tax-id-missing",
        "seller-email-missing",
        "seller-bank-missing",
        "seller-phone-missing",
        "seller-vat-id-missing",
        "invoice-send-not-issued",
        "invoice-send-no-mailbox",
        "invoice-send-no-einvoice",
        "invoice-send-failed",
        "reminder-not-overdue",
        "reminder-all-sent",
        "reminder-level-changed",
        "reminder-too-early",
        "reminder-in-progress",
        "bank-file-missing",
        "bank-file-too-large",
        "bank-file-zip",
        "bank-csv-unknown",
        "bank-csv-row-unreadable",
        "bank-match-empty",
        "bank-split-twice",
        "bank-split-too-much",
        "bank-split-nothing-left",
        "bank-refund-settled",
        "bank-not-assigned",
        "bank-view-unknown",
        "bank-file-excel",
        "bank-file-pdf",
        "bank-csv-one-file",
        "bank-csv-no-date",
        "bank-csv-no-amount",
        "bank-csv-two-amounts",
        "bank-csv-field-twice",
        "bank-csv-no-rows",
        "bank-csv-date-order",
        "bank-file-not-camt",
        "bank-file-invalid",
        "bank-file-too-many",
        "bank-set-aside-done",
        "bank-already-assigned",
        "bank-match-stale",
        "bank-currency-differs",
        "bank-invoice-settled",
        "bank-invoice-unknown",
        "recurring-interval-invalid",
        "recurring-timing-invalid",
        "recurring-from-credit-note",
        "recurring-schedule-locked",
        "seller-small-business",
        "seller-not-small-business",
        "buyer-address-missing",
        "buyer-email-missing",
        "buyer-vat-id-missing",
    ];

    /// Shared codes from tiny-ui's suite.ftl used by the same impls
    /// (plus `amount-invalid` from tiny_core::money::parse_decimal).
    const SUITE_CODES: &[&str] = &["email-invalid", "status-invalid", "due-date-invalid", "name-required", "amount-invalid"];

    fn args() -> Vec<(String, String)> {
        ["value", "allowed", "number", "status", "from", "to", "line", "max"].iter().map(|k| (k.to_string(), format!("<{k}>"))).collect()
    }

    #[test]
    fn all_validation_codes_resolve_in_en_and_de() {
        let en = tiny_ui::translator(Locale::En, "orders", &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)]);
        let de = tiny_ui::translator(Locale::De, "orders", &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)]);
        for code in APP_CODES.iter().chain(SUITE_CODES) {
            let en_msg = en.t_code(code, &args());
            let de_msg = de.t_code(code, &args());
            assert_ne!(en_msg, *code, "en: no ftl key for {code}");
            assert_ne!(de_msg, *code, "de: no ftl key for {code}");
        }
        // App-local codes must be genuinely translated, not silently
        // falling back to the English text.
        for code in APP_CODES {
            assert_ne!(en.t_code(code, &args()), de.t_code(code, &args()), "de: {code} falls back to English");
        }
        // Args actually interpolate into the Fluent placeholders.
        let rendered = en.t_code("invoice-delete-not-draft", &args());
        assert!(rendered.contains("<number>") && rendered.contains("<status>"), "args not interpolated: {rendered}");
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

    const APP_ID: &str = "orders";
    const CONTRACT_SRC: &str = "../tiny-orders-api/src";

    /// Words that are deliberately NOT translated (brands, neutral
    /// tokens, technical identifiers) — the no-bare-English whitelist.
    /// Everything else visible in a template must come from the
    /// message catalog.
    const WHITELIST: &[&str] = &["tiny", "Tiny", "orders", "Orders", "API", "EN", "DE"];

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
        tiny_ui::translator(Locale::De, APP_ID, &[("en", ORDERS_FTL_EN), ("de", ORDERS_FTL_DE)])
    }

    /// Guard 1: the app's ftl files define exactly the same keys in
    /// every locale.
    #[test]
    fn ftl_key_parity() {
        let en = ftl_keys(ORDERS_FTL_EN);
        let de = ftl_keys(ORDERS_FTL_DE);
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
        let keys: std::collections::BTreeSet<String> = ftl_keys(ORDERS_FTL_EN).union(&ftl_keys(ORDERS_FTL_DE)).cloned().collect();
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
        let app_en = ftl_keys(ORDERS_FTL_EN);
        let app_de = ftl_keys(ORDERS_FTL_DE);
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
