//! Markdown: rendering (pulldown-cmark, sanitised by ammonia) and the
//! wiki's link syntax.
//!
//! Links in double brackets, outside code:
//! - `[[crm:contact:12]]`, `[[projects:task:7|the launch task]]`:
//!   records in the other apps (see `tiny_wiki_api::LINK_KINDS`);
//! - `[[wiki:page:5]]` and `[[Page title]]`: other wiki pages.
//!
//! Plain Markdown links to suite pages (`[x](https://crm.example.com/contacts/12)`)
//! count as suite links too, for backlinks.

use std::collections::BTreeSet;

use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};
use tiny_core::web::html_escape;
use tiny_wiki_api::SuiteRef;

/// A `[[…]]` link as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    pub target: LinkTarget,
    /// The text after `|`, if any.
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LinkTarget {
    /// A record in an app, including `wiki:page:N`.
    Ref(SuiteRef),
    /// A wiki page by title.
    Title(String),
}

impl LinkTarget {
    /// How the target is stored in the `links` table.
    pub fn key(&self) -> String {
        match self {
            LinkTarget::Ref(r) => r.to_string(),
            LinkTarget::Title(t) => format!("wiki:title:{}", t.trim().to_lowercase()),
        }
    }
}

/// How a link is drawn, decided by the caller (resolved name, a page
/// that does not exist yet, an app that is down, a public page).
#[derive(Debug, Clone)]
pub struct DrawnLink {
    pub href: Option<String>,
    pub text: String,
    /// CSS modifier: `suite`, `wiki`, `missing`, `unresolved`, `internal`.
    pub class: &'static str,
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES
}

fn parse_link(inner: &str) -> Option<WikiLink> {
    let (target, label) = match inner.split_once('|') {
        Some((t, l)) => (t.trim(), Some(l.trim().to_string()).filter(|l| !l.is_empty())),
        None => (inner.trim(), None),
    };
    if target.is_empty() || target.len() > 200 || target.contains(['[', ']', '\n']) {
        return None;
    }
    let target = match SuiteRef::parse(target) {
        Some(r) => LinkTarget::Ref(r),
        None if target.contains(':')
            && target.split(':').count() == 3
            && target.split(':').next().is_some_and(|a| ["crm", "projects", "orders", "wiki"].contains(&a)) =>
        {
            // Looks like a suite ref but is not a valid one: leave as text.
            return None;
        }
        None => LinkTarget::Title(target.to_string()),
    };
    Some(WikiLink { target, label })
}

/// Pieces of a text run: plain text and `[[…]]` links.
enum Piece<'a> {
    Text(&'a str),
    Link(WikiLink),
}

fn split_links(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        match after.find("]]") {
            Some(end) => match parse_link(&after[..end]) {
                Some(link) => {
                    if start > 0 {
                        out.push(Piece::Text(&rest[..start]));
                    }
                    out.push(Piece::Link(link));
                    rest = &after[end + 2..];
                }
                None => {
                    out.push(Piece::Text(&rest[..start + 2]));
                    rest = after;
                }
            },
            None => break,
        }
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

/// Events with consecutive text merged (pulldown-cmark splits `[[x]]`
/// into several text events), and a flag for "inside code".
fn merged_events(src: &str) -> Vec<(Event<'_>, bool)> {
    let mut out: Vec<(Event, bool)> = Vec::new();
    let mut in_code = 0usize;
    for ev in Parser::new_ext(src, options()) {
        match &ev {
            Event::Start(Tag::CodeBlock(_)) => in_code += 1,
            Event::End(TagEnd::CodeBlock) => in_code = in_code.saturating_sub(1),
            _ => {}
        }
        if let Event::Text(t) = &ev {
            if let Some((Event::Text(prev), false)) = out.last_mut() {
                if in_code == 0 {
                    let joined = format!("{prev}{t}");
                    *prev = CowStr::from(joined);
                    continue;
                }
            }
        }
        out.push((ev, in_code > 0));
    }
    out
}

/// Every link in a page's text: `[[…]]` links and Markdown links whose
/// URL is a suite page (`suite_url` maps a URL to its record).
pub fn extract_links(src: &str, suite_url: impl Fn(&str) -> Option<SuiteRef>) -> Vec<WikiLink> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (ev, in_code) in merged_events(src) {
        match ev {
            Event::Text(t) if !in_code => {
                for piece in split_links(&t) {
                    if let Piece::Link(l) = piece {
                        if seen.insert(l.target.clone()) {
                            out.push(l);
                        }
                    }
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                if let Some(r) = suite_url(&dest_url) {
                    let target = LinkTarget::Ref(r);
                    if seen.insert(target.clone()) {
                        out.push(WikiLink { target, label: None });
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Render Markdown to sanitised HTML; `draw` decides how each `[[…]]`
/// link looks. Raw HTML in the source is sanitised like the rest.
pub fn render(src: &str, draw: impl Fn(&WikiLink) -> DrawnLink) -> String {
    let mut events: Vec<Event> = Vec::new();
    for (ev, in_code) in merged_events(src) {
        match ev {
            Event::Text(t) if !in_code => {
                for piece in split_links(&t) {
                    match piece {
                        Piece::Text(s) => events.push(Event::Text(CowStr::from(s.to_string()))),
                        Piece::Link(l) => {
                            let d = draw(&l);
                            let html = match d.href {
                                Some(href) => format!(
                                    r#"<a class="wiki-link is-{}" href="{}">{}</a>"#,
                                    d.class,
                                    html_escape(&href),
                                    html_escape(&d.text)
                                ),
                                None => format!(r#"<span class="wiki-link is-{}">{}</span>"#, d.class, html_escape(&d.text)),
                            };
                            events.push(Event::InlineHtml(CowStr::from(html)));
                        }
                    }
                }
            }
            // Fenced code keeps its language as a class only.
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(lang))) => {
                let lang: String = lang.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
                events.push(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(CowStr::from(lang)))));
            }
            other => events.push(other),
        }
    }
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events.into_iter());
    sanitize(&html)
}

/// Classes the renderer itself puts on `[[…]]` links (see [`DrawnLink`]).
/// The editor's own classes (`wiki-chip`) exist only in its DOM, never
/// in stored Markdown.
const LINK_CLASSES: &[&str] = &["wiki-link", "is-suite", "is-wiki", "is-missing", "is-unresolved", "is-internal"];

/// Whether `class` may stay on `element`. Authors write raw HTML, so
/// anything else would let a page draw the suite's own buttons, notices
/// and navigation (a fake "Sign in again").
fn class_allowed(element: &str, class: &str) -> bool {
    match element {
        "a" | "span" => LINK_CLASSES.contains(&class),
        // A fenced block's language, as `render` writes it.
        "code" => class
            .strip_prefix("language-")
            .is_some_and(|lang| !lang.is_empty() && lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')),
        _ => false,
    }
}

/// The allow-list: Markdown's own output plus the classes the wiki
/// sets (other class names are dropped, the element stays). Scripts,
/// styles, event handlers and `javascript:` URLs go.
pub fn sanitize(html: &str) -> String {
    ammonia::Builder::default()
        .add_tag_attributes("a", &["class"])
        .add_tag_attributes("span", &["class"])
        .add_tag_attributes("code", &["class"])
        .attribute_filter(|element, attribute, value| {
            if attribute != "class" {
                return Some(value.into());
            }
            let kept: Vec<&str> = value.split_ascii_whitespace().filter(|c| class_allowed(element, c)).collect();
            (!kept.is_empty()).then(|| kept.join(" ").into())
        })
        .add_tags(&["input"])
        .add_tag_attributes("input", &["type", "checked", "disabled"])
        .add_tag_attributes("th", &["style"])
        .add_tag_attributes("td", &["style"])
        .filter_style_properties(["text-align"].into())
        .link_rel(Some("noopener noreferrer"))
        .clean(html)
        .to_string()
}

/// Plain text of a page for previews: Markdown removed, links as their
/// labels.
pub fn plain_text(src: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (ev, _) in merged_events(src) {
        match ev {
            Event::Text(t) | Event::Code(t) => {
                for piece in split_links(&t) {
                    match piece {
                        Piece::Text(s) => out.push_str(s),
                        Piece::Link(l) => out.push_str(&l.label.unwrap_or_else(|| match l.target {
                            LinkTarget::Title(t) => t,
                            LinkTarget::Ref(r) => r.to_string(),
                        })),
                    }
                }
            }
            Event::SoftBreak | Event::HardBreak | Event::End(_) if !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
        if out.chars().count() > max_chars {
            break;
        }
    }
    let t: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max_chars {
        format!("{}…", t.chars().take(max_chars).collect::<String>().trim_end())
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(l: &WikiLink) -> DrawnLink {
        DrawnLink { href: Some(format!("/x/{}", l.target.key())), text: l.label.clone().unwrap_or_else(|| "NAME".into()), class: "suite" }
    }

    #[test]
    fn links_are_found_outside_code() {
        let src = "See [[crm:contact:12]] and [[Onboarding|our onboarding]].\n\n`[[crm:deal:1]]`\n\n```\n[[projects:task:1]]\n```\n\n[CRM](https://crm.example.com/contacts/3) [[crm:user:1]]";
        let links = extract_links(src, |u| {
            u.strip_prefix("https://crm.example.com/contacts/").and_then(|id| id.parse().ok()).map(|id| SuiteRef::new("crm", "contact", id))
        });
        let keys: Vec<String> = links.iter().map(|l| l.target.key()).collect();
        assert_eq!(keys, vec!["crm:contact:12", "wiki:title:onboarding", "crm:contact:3"]);
    }

    #[test]
    fn render_draws_links_and_sanitises() {
        let html = render("Hi [[crm:contact:12|Jane & Co]] <script>alert(1)</script> [x](javascript:alert(1))\n\n- [x] done", draw);
        assert!(
            html.contains(r#"<a class="wiki-link is-suite" href="/x/crm:contact:12" rel="noopener noreferrer">Jane &amp; Co</a>"#),
            "{html}"
        );
        assert!(!html.contains("<script"), "{html}");
        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains(r#"<input"#) && html.contains("checked"), "{html}");
    }

    #[test]
    fn raw_html_keeps_only_the_wikis_own_classes() {
        let html = render(
            concat!(
                r#"<a class="button is-primary" href="https://example.com/login">Sign in again</a> "#,
                r#"<span class="suite-notice tag is-danger">Session expired</span> "#,
                r#"<a class="wiki-link is-suite navbar-item" href="/x">kept</a> "#,
                r#"<code class="language-rust button">x</code> <code class="language-">y</code> "#,
                r#"<span class="language-rust">z</span>"#,
                "\n\n<div class=\"notification is-warning\">Careful</div>\n\n<p class=\"box\">Boxed</p>\n",
            ),
            draw,
        );
        for gone in ["button", "is-primary", "suite-", "tag", "is-danger", "navbar-item", "notification", "is-warning", "box"] {
            assert!(!html.contains(gone), "{gone}: {html}");
        }
        // The elements and their text stay.
        assert!(html.contains(r#"href="https://example.com/login">Sign in again</a>"#), "{html}");
        assert!(html.contains("<span>Session expired</span>"), "{html}");
        assert!(html.contains("<div>Careful</div>") && html.contains("<p>Boxed</p>"), "{html}");
        assert!(html.contains(r#"<a class="wiki-link is-suite" href="/x" rel="noopener noreferrer">kept</a>"#), "{html}");
        assert!(html.contains(r#"<code class="language-rust">x</code>"#) && html.contains("<code>y</code>"), "{html}");
        assert!(html.contains("<span>z</span>"), "{html}");
    }

    #[test]
    fn the_renderers_own_classes_survive() {
        let html =
            render("[[crm:contact:1]] [[Some page]]\n\n```rust\nfn main() {}\n```\n\n| a |\n|:-:|\n| b |\n\n- [ ] open", |l| {
                match &l.target {
                    LinkTarget::Ref(_) => DrawnLink { href: Some("/c/1".into()), text: "Jane".into(), class: "unresolved" },
                    LinkTarget::Title(t) => DrawnLink { href: None, text: t.clone(), class: "internal" },
                }
            });
        assert!(html.contains(r#"<a class="wiki-link is-unresolved" href="/c/1""#), "{html}");
        assert!(html.contains(r#"<span class="wiki-link is-internal">Some page</span>"#), "{html}");
        assert!(html.contains(r#"<code class="language-rust">"#), "{html}");
        assert!(html.contains(r#"style="text-align:center""#), "{html}");
        assert!(html.contains(r#"type="checkbox""#), "{html}");
    }

    /// Every class a link can be drawn with is on the allow-list.
    #[test]
    fn every_link_class_is_allowed() {
        for class in ["suite", "wiki", "missing", "unresolved", "internal"] {
            let html = render("[[Page]]", |_| DrawnLink { href: None, text: "x".into(), class });
            assert!(html.contains(&format!(r#"class="wiki-link is-{class}""#)), "{html}");
        }
    }

    #[test]
    fn invalid_refs_stay_text() {
        let html = render("[[crm:contact:abc]] [[ ]]", draw);
        assert!(html.contains("[[crm:contact:abc]]"), "{html}");
        assert!(!html.contains("wiki-link"), "{html}");
    }

    #[test]
    fn plain_text_previews() {
        assert_eq!(plain_text("# Title\n\nSome **bold** [[crm:contact:1|Jane]].", 100), "Title Some bold Jane.");
        assert_eq!(plain_text("abcdefghij", 4), "abcd…");
    }
}
