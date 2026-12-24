//! The org's name and logo in every app's bar (plan settings.md,
//! step 5). They come from tiny-auth through [`tiny_core::org`]; until
//! an app has read them (or when there are none) nothing is shown.
//!
//! In a base template, inside `.navbar-brand` after the app's own link:
//! `{{ tiny_ui::org_mark()|safe }}`. The sign-in page shows them larger
//! above its heading: `{{ tiny_ui::org_sign_in()|safe }}`.

use askama::Template;

#[derive(Template)]
#[template(path = "org_mark.html")]
struct OrgMarkTemplate {
    big: bool,
    name: Option<String>,
    logo_url: Option<String>,
}

/// The org's logo and name for the navbar; empty when neither is known.
pub fn org_mark() -> String {
    let Some(org) = tiny_core::org::get() else { return String::new() };
    render(false, org.name, org.logo_url)
}

/// The org's logo and name above the sign-in form; empty when neither
/// is known.
pub fn org_sign_in() -> String {
    let Some(org) = tiny_core::org::get() else { return String::new() };
    render(true, org.name, org.logo_url)
}

fn render(big: bool, name: Option<String>, logo_url: Option<String>) -> String {
    if name.is_none() && logo_url.is_none() {
        return String::new();
    }
    OrgMarkTemplate { big, name, logo_url }.render().unwrap_or_default()
}

#[cfg(test)]
fn mark(name: Option<String>, logo_url: Option<String>) -> String {
    render(false, name, logo_url)
}

#[cfg(test)]
mod tests {
    use super::mark;

    #[test]
    fn shows_what_is_known_escaped() {
        assert_eq!(mark(None, None), "");
        let html = mark(Some("Kollektiv <e.V.>".into()), Some("https://auth.example/api/v1/org/logo?v=1&x".into()));
        assert!(
            html.contains("<span class=\"suite-org-name\">Kollektiv &#60;e.V.&#62;</span>") || html.contains("Kollektiv &lt;e.V.&gt;"),
            "{html}"
        );
        assert!(html.contains("src=\"https://auth.example/api/v1/org/logo?v=1&#38;x\"") || html.contains("v=1&amp;x"), "{html}");
        assert!(html.contains("alt=\"\""), "the name next to it says it: {html}");
        let html = mark(None, Some("/logo".into()));
        assert!(html.contains("<img") && !html.contains("suite-org-name"), "{html}");
        let html = super::render(true, Some("Kollektiv".into()), None);
        assert!(html.contains("suite-org-signin-name\">Kollektiv</p>") && !html.contains("<img"), "{html}");
    }
}
