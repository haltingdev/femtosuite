//! The head of every app's settings page (plan settings.md, step 1):
//! the heading, jump links to the page's sections, and the notices for
//! "saved" and "you can only look". The sections themselves are the
//! app's own `suite-panel`s, each with an `id` the links point to.
//!
//! ```html
//! {{ tiny_ui::settings_head(tr, sections, saved, !can_manage)|safe }}
//! <section class="suite-panel" id="categories" aria-labelledby="sec-categories">…</section>
//! ```

use askama::Template;
use tiny_core::i18n::Tr;

/// One section of a settings page: `#id` on the same page, or a page of
/// its own (`/mailboxes`).
#[derive(Debug, Clone)]
pub struct SettingsSection {
    pub label: String,
    pub href: String,
}

impl SettingsSection {
    pub fn new(label: impl Into<String>, href: impl Into<String>) -> Self {
        Self { label: label.into(), href: href.into() }
    }
}

#[derive(Template)]
#[template(path = "settings_head.html")]
struct SettingsHeadTemplate<'a> {
    tr: &'a Tr,
    sections: &'a [SettingsSection],
    saved: bool,
    read_only: bool,
}

/// The settings page head. Jump links appear from two sections on.
pub fn settings_head(tr: &Tr, sections: &[SettingsSection], saved: bool, read_only: bool) -> String {
    SettingsHeadTemplate { tr, sections, saved, read_only }.render().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr() -> Tr {
        crate::suite_tr(tiny_core::i18n::Locale::En)
    }

    #[test]
    fn one_section_needs_no_jump_links() {
        let html = settings_head(&tr(), &[SettingsSection::new("Weeks", "#weeks")], false, false);
        assert!(html.contains("<h1") && html.contains("Settings"), "{html}");
        assert!(!html.contains("<nav"), "{html}");
        assert!(!html.contains("role=\"status\""), "{html}");
    }

    #[test]
    fn sections_saved_and_read_only() {
        let sections = [SettingsSection::new("Categories", "#categories"), SettingsSection::new("Mailboxes", "/mailboxes")];
        let html = settings_head(&tr(), &sections, true, true);
        assert!(html.contains("<nav class=\"suite-settings-nav\" aria-label=\"Sections\">"), "{html}");
        assert!(html.contains("<a href=\"#categories\">Categories</a>") && html.contains("<a href=\"/mailboxes\">Mailboxes</a>"), "{html}");
        assert!(html.contains("role=\"status\">Saved.</p>"), "{html}");
        assert!(html.contains("but not change them"), "{html}");
    }

    #[test]
    fn labels_are_escaped() {
        let html = settings_head(&tr(), &[SettingsSection::new("<b>", "#a"), SettingsSection::new("x", "#b")], false, false);
        assert!(!html.contains("<b>") && html.contains("&lt;b&gt;"), "{html}");
    }
}
