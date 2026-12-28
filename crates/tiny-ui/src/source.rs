//! The link to the source of the running version, at the foot of every
//! page (ADR 52). The suite is under the AGPL: whoever uses an instance
//! over the network can get the code it runs.
//!
//! Next to it: the licence texts of the libraries the app ships
//! (`/static/licences.txt`, `scripts/licences.mjs`).
//!
//! In a base template, after `</main>`: `{{ tiny_ui::source_footer(tr)|safe }}`.
//!
//! - `TINY_GIT_SHA`: the commit the binary was built from (the image
//!   sets it from the build argument `GIT_SHA`).
//! - `TINY_SOURCE_URL`: where the source is, for whoever runs a changed
//!   version. `{commit}` in it becomes the commit. Default: this
//!   project's repository at that commit.

use tiny_core::i18n::Tr;

const SOURCE_URL: &str = "https://github.com/haltingdev/femtosuite/tree/{commit}";

/// The address of the source: `own` if it is an http(s) address, else
/// the project's. Without a usable commit, `{commit}` becomes `HEAD`.
fn source_url(own: Option<&str>, commit: Option<&str>) -> String {
    let commit =
        commit.map(str::trim).filter(|c| (7..=64).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_hexdigit())).unwrap_or("HEAD");
    let base = own.map(str::trim).filter(|u| u.starts_with("https://") || u.starts_with("http://")).unwrap_or(SOURCE_URL);
    base.replace("{commit}", commit)
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn render(tr: &Tr, url: &str) -> String {
    format!(
        "<footer class=\"suite-source\"><a href=\"{}\" rel=\"noopener noreferrer\">{}</a> · {} · <a href=\"/static/licences.txt\" data-file>{}</a></footer>",
        escape(url),
        escape(&tr.t("source-link")),
        escape(&tr.t("source-licence")),
        escape(&tr.t("source-licences"))
    )
}

/// The footer with the source link, for every app's base template.
pub fn source_footer(tr: &Tr) -> String {
    let env = tiny_core::config::get;
    render(tr, &source_url(env("TINY_SOURCE_URL").as_deref(), env("TINY_GIT_SHA").as_deref()))
}

#[cfg(test)]
mod tests {
    use super::{render, source_url};
    use tiny_core::i18n::Locale;

    #[test]
    fn links_the_running_commit_or_the_operators_own_source() {
        let sha = "1660cb1f0a4be2d1c0f6f0a3a1b2c3d4e5f60718";
        assert_eq!(source_url(None, Some(sha)), format!("https://github.com/haltingdev/femtosuite/tree/{sha}"));
        assert_eq!(source_url(None, Some("unknown")), "https://github.com/haltingdev/femtosuite/tree/HEAD");
        assert_eq!(source_url(None, None), "https://github.com/haltingdev/femtosuite/tree/HEAD");
        assert_eq!(
            source_url(Some("https://git.example/suite/commit/{commit}"), Some(sha)),
            format!("https://git.example/suite/commit/{sha}")
        );
        assert_eq!(source_url(Some(" https://git.example/suite "), None), "https://git.example/suite");
        // Not an address a browser should follow: the default instead.
        assert_eq!(source_url(Some("javascript:alert(1)"), None), source_url(None, None));
        assert_eq!(source_url(Some(""), None), source_url(None, None));
    }

    #[test]
    fn footer_escapes_the_address_and_names_the_licence() {
        let html = render(&crate::suite_tr(Locale::En), "https://git.example/?a=1&b=\"2\"");
        assert!(html.contains("href=\"https://git.example/?a=1&amp;b=&quot;2&quot;\""), "{html}");
        assert!(html.contains(">Source code</a>") && html.contains("AGPL-3.0"), "{html}");
        assert!(html.contains("<a href=\"/static/licences.txt\" data-file>Licences of the libraries used</a>"), "{html}");
    }
}
