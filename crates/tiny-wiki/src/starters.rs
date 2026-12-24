//! Built-in page templates ("starters"), one Markdown file per language
//! in `starters/<lang>/`. Pages marked as templates join them in the
//! "New page" picker.

use tiny_core::i18n::Locale;

/// A built-in template: a stable id (form value), the ftl key of its
/// name, and its Markdown per language.
pub struct Starter {
    pub id: &'static str,
    pub name_key: &'static str,
    en: &'static str,
    de: &'static str,
}

impl Starter {
    pub fn body(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::De => self.de,
            _ => self.en,
        }
    }
}

pub const STARTERS: &[Starter] = &[
    Starter {
        id: "meeting-notes",
        name_key: "starter-meeting-notes",
        en: include_str!("../starters/en/meeting-notes.md"),
        de: include_str!("../starters/de/meeting-notes.md"),
    },
    Starter {
        id: "customer-onboarding",
        name_key: "starter-customer-onboarding",
        en: include_str!("../starters/en/customer-onboarding.md"),
        de: include_str!("../starters/de/customer-onboarding.md"),
    },
];

pub fn find(id: &str) -> Option<&'static Starter> {
    STARTERS.iter().find(|s| s.id == id)
}
