//! Message bundles for the suite's shared UI (i18n plan, step 2).
//!
//! tiny-ui embeds the shared `suite.ftl` (nav chrome, pickers, common
//! buttons — keys join as strings are extracted in plan step 4). Apps
//! combine it with their own `locales/<lang>/<app>.ftl` via
//! [`translator`]; tiny-ui's own components use [`suite_tr`].

use tiny_core::i18n::{Locale, Tr};

/// Shared suite messages, embedded at compile time.
pub const SUITE_FTL_EN: &str = include_str!("../locales/en/suite.ftl");
pub const SUITE_FTL_DE: &str = include_str!("../locales/de/suite.ftl");

fn suite_source(locale: Locale) -> &'static str {
    match locale {
        Locale::En => SUITE_FTL_EN,
        Locale::De => SUITE_FTL_DE,
        // Only reached for Pseudo, which translator() handles before
        // calling this; fall back to English so the match stays total.
        Locale::Pseudo => SUITE_FTL_EN,
    }
}

/// Build the request's translator: the shared suite messages plus the
/// app's own. `app` is a unique per-crate id (bundle cache key, e.g.
/// `"crm"`); `app_ftl` maps locale tag → the app's embedded `.ftl`
/// source. Bundles are built once per (app, locale) and cached.
pub fn translator(locale: Locale, app: &'static str, app_ftl: &[(&'static str, &'static str)]) -> Tr {
    let pick = |l: Locale| -> &'static str { app_ftl.iter().find(|(tag, _)| *tag == l.tag()).map(|(_, src)| *src).unwrap_or("") };
    let english = tiny_core::i18n::bundle(app, Locale::En, &[SUITE_FTL_EN, pick(Locale::En)]);
    let primary = if locale == Locale::En {
        english.clone()
    } else if locale == Locale::Pseudo {
        // Dev/test tooling (i18n plan step 8): the pseudo-locale wraps
        // the English sources in `[!! … !!]`. The transformed sources
        // are leaked to 'static — the bundle cache holds them for the
        // process lifetime anyway, and this path is dev-only.
        let wrap = |src: &'static str| -> &'static str { Box::leak(tiny_core::i18n::pseudo_source(src).into_boxed_str()) };
        tiny_core::i18n::bundle(app, Locale::Pseudo, &[wrap(SUITE_FTL_EN), wrap(pick(Locale::En))])
    } else {
        tiny_core::i18n::bundle(app, locale, &[suite_source(locale), pick(locale)])
    };
    Tr::new(locale, primary, english)
}

/// The translator for tiny-ui's own shared components (suite messages
/// only, cached under the `"suite"` app id).
pub fn suite_tr(locale: Locale) -> Tr {
    translator(locale, "suite", &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_core::i18n::{ftl_keys, html_text_nodes, pseudo_source, tr_key_references};

    /// i18n plan step 8, guard 1: every suite key exists in every
    /// locale (en/de parity).
    #[test]
    fn suite_ftl_key_parity() {
        let en = ftl_keys(SUITE_FTL_EN);
        let de = ftl_keys(SUITE_FTL_DE);
        assert!(!en.is_empty(), "suite.ftl must define keys");
        let missing_in_de: Vec<_> = en.difference(&de).collect();
        let missing_in_en: Vec<_> = de.difference(&en).collect();
        assert!(
            missing_in_de.is_empty() && missing_in_en.is_empty(),
            "suite.ftl key mismatch: only in en: {missing_in_de:?}, only in de: {missing_in_en:?}"
        );
    }

    /// Guard 1b: every suite key resolves in both locales through the
    /// real translator (no fallback to the raw key).
    #[test]
    fn suite_keys_resolve_in_every_locale() {
        for locale in [Locale::En, Locale::De] {
            let tr = suite_tr(locale);
            for key in ftl_keys(SUITE_FTL_EN) {
                assert_ne!(tr.t(&key), key, "suite key {key:?} does not resolve in {locale:?}");
            }
        }
    }

    /// Guard 2 (mechanism): the pseudo-locale wraps every message so
    /// untranslated text stands out; placeables keep working.
    #[test]
    fn pseudo_locale_wraps_every_message() {
        let tr = suite_tr(Locale::Pseudo);
        let rendered = tr.t("button-save");
        assert!(rendered.starts_with("[!! ") && rendered.ends_with(" !!]"), "pseudo render not wrapped: {rendered:?}");
        assert!(rendered.contains("Save"), "pseudo keeps the text: {rendered:?}");
        // Placeables still interpolate inside the markers.
        let tr = translator(Locale::Pseudo, "suite", &[]);
        let with_var = tr.t_var("lang-picker-title", "x", "y");
        assert!(with_var.starts_with("[!! "), "{with_var:?}");
        // A key missing from the catalog still falls back visibly.
        assert_eq!(tr.t("no-such-key"), "no-such-key");
    }

    /// Guard 3 helpers: the scanners behave on representative input.
    #[test]
    fn guard_scanners_behave() {
        // ftl_keys ignores comments and blank lines.
        let keys = ftl_keys("# comment\n\nfoo = Bar\nbar-baz = Q { $x }\n");
        assert_eq!(keys.len(), 2);
        assert!(keys.contains("foo") && keys.contains("bar-baz"));

        // tr_key_references finds static calls and marks t_enum prefixes.
        let refs = tr_key_references("{{ tr.t(\"nav-contacts\") }} {{ tr.t_var(\"edit\", \"id\", x) }} {{ tr.t_enum(\"status\", s) }}");
        assert!(refs.contains(&"nav-contacts".to_string()), "{refs:?}");
        assert!(refs.contains(&"edit".to_string()), "{refs:?}");
        assert!(refs.contains(&"status:".to_string()), "{refs:?}");

        // html_text_nodes strips tags, Askama markers, entities and
        // code blocks, keeping visible words.
        let nodes = html_text_nodes("<p class=\"x\">Hello {{ name }} &amp; bye</p><pre>code words</pre><!-- c -->");
        assert_eq!(nodes, vec!["Hello".to_string(), "bye".to_string()], "{nodes:?}");

        // pseudo_source wraps values, keeps comments and placeables.
        let pseudo = pseudo_source("# c\nfoo = Hi { $name }\n");
        assert!(pseudo.contains("foo = [!! Hi { $name } !!]"), "{pseudo:?}");
        assert!(pseudo.contains("# c"), "{pseudo:?}");
    }
}
