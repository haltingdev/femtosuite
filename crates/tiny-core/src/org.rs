//! The org's defaults as this process knows them (plan settings.md,
//! step 3): language, time zone and currency, set by admins in
//! tiny-auth (Admin → Organisation); and its name and logo, which every
//! app shows in its bar (step 5, `tiny_ui::org_mark`).
//!
//! The apps learn them from tiny-auth (`tiny_auth_client::spawn_org_refresh`,
//! every 60 s) and tiny-auth sets them itself when they change. The
//! fallbacks [`crate::i18n::default_locale`], [`crate::fmt::tz`] and
//! [`default_currency`] read them first and use the environment only
//! when nothing is known yet (tiny-auth unreachable since start, auth
//! off in development).
//!
//! The business calendar of tiny-orders (`TINY_INVOICE_TZ`, ADR 26) is
//! deliberately not one of them: invoice numbers and dates must not
//! move because someone changed a setting mid-year.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;

use jiff::tz::TimeZone;

use crate::i18n::Locale;

/// What is known about the org's defaults; each part on its own, so one
/// unusable value doesn't drop the others.
#[derive(Debug, Clone, Default)]
pub struct OrgDefaults {
    pub locale: Option<Locale>,
    pub time_zone: Option<TimeZone>,
    pub currency: Option<String>,
    /// The org's display name; `None` when empty.
    pub name: Option<String>,
    /// Where browsers load the logo from (tiny-auth's public URL plus
    /// `/api/v1/org/logo?v=…`); `None` without a logo.
    pub logo_url: Option<String>,
    /// The integrations an admin switched on ([`crate::integrations`]).
    pub integrations: Vec<String>,
    /// The apps an admin switched off ([`crate::features`]).
    pub switched_off: Vec<String>,
}

impl OrgDefaults {
    /// From the values tiny-auth reports; unknown languages, zones and
    /// malformed currencies are left out (the environment's apply).
    pub fn parse(locale: &str, time_zone: &str, currency: &str) -> Self {
        let currency = currency.trim();
        Self {
            locale: Locale::supported(locale.trim()),
            time_zone: crate::fmt::parse_time_zone(time_zone),
            currency: (currency.len() == 3 && currency.chars().all(|c| c.is_ascii_uppercase())).then(|| currency.to_string()),
            name: None,
            logo_url: None,
            integrations: Vec::new(),
            switched_off: Vec::new(),
        }
    }

    /// Adds the name and logo; empty values count as none.
    pub fn with_brand(mut self, name: &str, logo_url: Option<String>) -> Self {
        let name = name.trim();
        self.name = (!name.is_empty()).then(|| name.to_string());
        self.logo_url = logo_url.filter(|u| !u.trim().is_empty());
        self
    }

    /// Adds the integrations that are switched on.
    pub fn with_integrations(mut self, ids: Vec<String>) -> Self {
        self.integrations = ids;
        self
    }

    /// Adds the apps that are switched off.
    pub fn with_switched_off(mut self, ids: Vec<String>) -> Self {
        self.switched_off = ids;
        self
    }
}

static CURRENT: RwLock<Option<OrgDefaults>> = RwLock::new(None);

/// Whether this process reads the org settings from tiny-auth.
static EXPECTED: AtomicBool = AtomicBool::new(false);

/// Says that the org settings will arrive (`spawn_org_refresh`).
pub fn expect() {
    EXPECTED.store(true, Ordering::Relaxed);
}

/// Whether they are expected and haven't arrived once.
pub fn is_awaited() -> bool {
    EXPECTED.load(Ordering::Relaxed) && CURRENT.read().is_ok_and(|c| c.is_none())
}

/// Replaces what this process knows. `None`: back to the environment.
pub fn set(defaults: Option<OrgDefaults>) {
    if let Ok(mut current) = CURRENT.write() {
        *current = defaults;
    }
}

pub fn get() -> Option<OrgDefaults> {
    CURRENT.read().ok().and_then(|c| c.clone())
}

/// Currency for new deals and invoices: the org's, else
/// `TINY_DEFAULT_CURRENCY`, else EUR.
pub fn default_currency() -> String {
    get().and_then(|d| d.currency).unwrap_or_else(env_default_currency)
}

/// `TINY_DEFAULT_CURRENCY` (three upper-case letters), else EUR.
pub fn env_default_currency() -> String {
    crate::config::get("TINY_DEFAULT_CURRENCY")
        .map(|c| c.trim().to_uppercase())
        .filter(|c| c.len() == 3 && c.chars().all(|ch| ch.is_ascii_uppercase()))
        .unwrap_or_else(|| "EUR".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_the_usable_parts() {
        let d = OrgDefaults::parse("de", "Europe/Berlin", "CHF");
        assert_eq!(d.locale, Some(Locale::De));
        assert_eq!(d.time_zone.as_ref().and_then(|z| z.iana_name()), Some("Europe/Berlin"));
        assert_eq!(d.currency.as_deref(), Some("CHF"));

        let d = OrgDefaults::parse("fr", "Mars/Olympus", "euro");
        assert!(d.locale.is_none() && d.time_zone.is_none() && d.currency.is_none());

        let d = OrgDefaults::parse("de", "UTC", "EUR").with_brand("  Kollektiv ", Some("/logo".into()));
        assert_eq!((d.name.as_deref(), d.logo_url.as_deref()), (Some("Kollektiv"), Some("/logo")));
        let d = OrgDefaults::parse("de", "UTC", "EUR").with_brand(" ", None);
        assert!(d.name.is_none() && d.logo_url.is_none());
    }
}
