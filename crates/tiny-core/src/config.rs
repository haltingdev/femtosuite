//! Configuration helpers.
//!
//! Suite convention: every app reads its settings from `TINY_*`
//! environment variables, and locates other suite apps via
//! `TINY_<APP>_URL` variables.
//!
//! The reading is fundament's (`fundament_core::config::Env`, ADR 73):
//! **an empty variable counts as unset**, so `TINY_X=` in an env file
//! or `${TINY_X:-}` in a compose file behaves like no `TINY_X` at all.
//! Callers pass the full name (`"TINY_DB"`), so a variable can be found
//! by searching for it. On/off switches are ours ([`flag`]): only `1`
//! turns one on.

use fundament_core::config::Env;

/// The value of `var`, if set and not empty.
pub fn get(var: &str) -> Option<String> {
    Env::new().get(var)
}

/// Read an environment variable, falling back to a default when it is
/// unset or empty.
pub fn env_or(var: &str, default: &str) -> String {
    Env::new().get_or(var, default)
}

/// Whether the switch `var` is on: exactly `1`. Stricter than
/// fundament's `Env::flag` (`true`, `yes`, `on`) on purpose: `TINY_DEV`
/// turns sign-in off, and nothing but the documented value may do that.
pub fn flag(var: &str) -> bool {
    get(var).as_deref() == Some("1")
}

/// Dev mode (`TINY_DEV=1`, ADR 21).
pub fn dev_mode() -> bool {
    flag("TINY_DEV")
}

/// `var` parsed, or `default` when it is unset, empty or unreadable
/// (logged without the value, which may be a secret).
pub fn parse_or<T: std::str::FromStr + Clone>(var: &str, default: T) -> T {
    Env::new().parse_or(var, default.clone()).unwrap_or_else(|problem| {
        tracing::warn!("{problem}; using the default");
        default
    })
}

/// Base URL of another suite app, with any trailing slash stripped.
///
/// Example: `service_url("TINY_CRM_URL", "http://127.0.0.1:3000")`.
pub fn service_url(var: &str, default: &str) -> String {
    env_or(var, default).trim_end_matches('/').to_string()
}

/// The stack secret for machine-to-machine inter-app calls
/// (`TINY_STACK_SECRET`), if set and non-empty (ADR 17). Inter-app
/// client wrappers apply it to all their requests; apps' auth
/// middleware accepts it as a bearer token.
pub fn stack_secret_from_env() -> Option<String> {
    get("TINY_STACK_SECRET")
}

/// The stack secret before the last change
/// (`TINY_STACK_SECRET_PREVIOUS`), if set (ADR 68): apps accept it
/// besides the current one, so the secret can be changed app by app.
/// Nothing sends it.
pub fn previous_stack_secret_from_env() -> Option<String> {
    get("TINY_STACK_SECRET_PREVIOUS").filter(|s| !s.trim().is_empty())
}

/// A Tiny suite app, as shown in the shared app picker (tiny-ui).
#[derive(Debug, Clone)]
pub struct SuiteApp {
    /// Short id, e.g. `crm` — also the `TINY_<ID>_URL` env suffix.
    pub id: &'static str,
    /// Display name, e.g. `CRM`.
    pub name: &'static str,
    /// Base URL of the app's web UI, for server-to-server calls.
    pub url: String,
    /// Base URL for browser links (app picker hrefs). Defaults to
    /// `url`; override with `TINY_<ID>_PUBLIC_URL` when the internal
    /// address (e.g. a compose service name) is not resolvable by the
    /// user's browser (ADR 14).
    pub public_url: String,
    /// Icon id in the shared sprite (`/static/icons.svg#i-…`), shown
    /// in the app picker and the navbar brand (ADR 20).
    pub icon: &'static str,
}

/// The suite's app registry: `(id, display name, default URL, icon)`.
///
/// Each app's URL can be overridden per process with the usual
/// `TINY_<ID>_URL` environment variable. New suite apps join the
/// picker by adding one line here. Icons are Feather glyphs in the
/// shared sprite (tiny-ui `styles/icons.svg`); the choice is locked
/// in by ADR 20 and guarded by a tiny-ui test that every registered
/// icon exists in the sprite.
pub const SUITE_APPS: &[(&str, &str, &str, &str)] = &[
    ("crm", "CRM", "http://127.0.0.1:3000", "i-users"),
    ("projects", "Projects", "http://127.0.0.1:3001", "i-trello"),
    ("orders", "Orders", "http://127.0.0.1:3002", "i-shopping-cart"),
    ("auth", "Auth", "http://127.0.0.1:3003", "i-lock"),
    ("wiki", "Wiki", "http://127.0.0.1:3005", "i-book-open"),
    ("files", "Files", "http://127.0.0.1:3006", "i-folder"),
    ("time", "Time", "http://127.0.0.1:3004", "i-clock"),
    ("mail", "Mail", "http://127.0.0.1:3007", "i-mail"),
    ("calendar", "Calendar", "http://127.0.0.1:3008", "i-calendar"),
    ("books", "Books", "http://127.0.0.1:3009", "i-archive"),
];

/// Each app's settings page (plan settings.md): `(app id, path, who may
/// change the settings, whether every member may read them)`. `None` as
/// the capability means admins only. The settings overview (tiny-auth
/// `/settings`) lists a page for whoever may change it, and, read-only,
/// for everyone when every member may read it. Apps without settings
/// are not listed. A test checks every capability exists in
/// [`crate::access::CAPABILITIES`] for its app.
pub const SETTINGS_PAGES: &[(&str, &str, Option<&str>, bool)] = &[
    ("crm", "/settings", Some("crm.settings.manage"), true),
    ("orders", "/settings", Some("orders.settings.manage"), true),
    ("time", "/settings", Some("time.settings.manage"), false),
    ("mail", "/domains", Some("mail.domains.manage"), false),
    ("books", "/settings", Some("books.receipts.manage"), false),
    ("calendar", "/settings", None, false),
];

/// Where an app's settings are and who may change them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsPage {
    pub path: &'static str,
    /// `None`: admins only.
    pub capability: Option<&'static str>,
    /// Every member may open the page (read-only without the capability).
    pub everyone_reads: bool,
}

impl SuiteApp {
    /// The app's settings page, if it has settings.
    pub fn settings_page(&self) -> Option<SettingsPage> {
        SETTINGS_PAGES.iter().find(|(id, ..)| *id == self.id).map(|(_, path, capability, everyone_reads)| SettingsPage {
            path,
            capability: *capability,
            everyone_reads: *everyone_reads,
        })
    }
}

/// The suite's apps the org uses ([`crate::features`]): for everything
/// that shows apps to people. What is about addresses or safety (allowed
/// origins, MCP host names, an app's own URL) takes [`suite_apps`].
pub fn visible_apps() -> Vec<SuiteApp> {
    suite_apps().into_iter().filter(|a| crate::features::on(a.id)).collect()
}

/// All suite apps, with env-overridden URLs, whether the org uses them
/// or not. To show apps to people, take [`visible_apps`].
pub fn suite_apps() -> Vec<SuiteApp> {
    SUITE_APPS
        .iter()
        .map(|(id, name, default_url, icon)| {
            let url = service_url(&format!("TINY_{}_URL", id.to_uppercase()), default_url);
            let public_url = service_url(&format!("TINY_{}_PUBLIC_URL", id.to_uppercase()), &url);
            SuiteApp { id, name, url, public_url, icon }
        })
        .collect()
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn an_empty_variable_counts_as_unset() {
        std::env::set_var("TINY_TEST_CONFIG_EMPTY", "");
        assert_eq!(get("TINY_TEST_CONFIG_EMPTY"), None);
        assert_eq!(env_or("TINY_TEST_CONFIG_EMPTY", "fallback"), "fallback");
        assert_eq!(service_url("TINY_TEST_CONFIG_EMPTY", "http://127.0.0.1:3000/"), "http://127.0.0.1:3000");
        assert_eq!(parse_or("TINY_TEST_CONFIG_EMPTY", 30i64), 30);
        assert_eq!(env_or("TINY_TEST_CONFIG_SURELY_UNSET", "fallback"), "fallback");
    }

    #[test]
    fn a_set_variable_is_read_and_an_unreadable_number_falls_back() {
        std::env::set_var("TINY_TEST_CONFIG_SET", "http://crm:3000/");
        assert_eq!(service_url("TINY_TEST_CONFIG_SET", "http://127.0.0.1:3000"), "http://crm:3000");
        std::env::set_var("TINY_TEST_CONFIG_NUMBER", "12");
        assert_eq!(parse_or("TINY_TEST_CONFIG_NUMBER", 30i64), 12);
        std::env::set_var("TINY_TEST_CONFIG_NUMBER_BAD", "soon");
        assert_eq!(parse_or("TINY_TEST_CONFIG_NUMBER_BAD", 30i64), 30);
    }

    #[test]
    fn only_1_turns_a_switch_on() {
        for (value, on) in [("1", true), ("true", false), ("yes", false), ("on", false), ("0", false), ("", false), (" 1", false)] {
            std::env::set_var("TINY_TEST_CONFIG_FLAG", value);
            assert_eq!(flag("TINY_TEST_CONFIG_FLAG"), on, "{value:?}");
        }
        assert!(!flag("TINY_TEST_CONFIG_FLAG_SURELY_UNSET"));
    }
}

#[cfg(test)]
mod settings_pages_tests {
    use super::*;

    #[test]
    fn settings_pages_name_known_apps_and_their_own_capabilities() {
        for (app, path, capability, _) in SETTINGS_PAGES {
            assert!(SUITE_APPS.iter().any(|(id, ..)| id == app), "{app} is not a suite app");
            assert!(path.starts_with('/'), "{app}: {path}");
            if let Some(cap) = capability {
                assert!(
                    crate::access::CAPABILITIES.iter().any(|(key, owner, _)| key == cap && owner == app),
                    "{app}: unknown capability {cap}"
                );
            }
        }
    }

    #[test]
    fn apps_without_settings_have_no_page() {
        let apps = suite_apps();
        let page = |id: &str| apps.iter().find(|a| a.id == id).unwrap().settings_page();
        assert_eq!(page("crm"), Some(SettingsPage { path: "/settings", capability: Some("crm.settings.manage"), everyone_reads: true }));
        assert_eq!(
            page("orders"),
            Some(SettingsPage { path: "/settings", capability: Some("orders.settings.manage"), everyone_reads: true })
        );
        assert_eq!(page("time").map(|p| (p.capability, p.everyone_reads)), Some((Some("time.settings.manage"), false)));
        assert_eq!(page("wiki"), None);
    }
}
