//! Org settings (plan settings.md, step 2): the organisation's name,
//! default language, time zone and currency, and its logo. One set per
//! tiny-auth instance (one instance per org). Read by every app over
//! `GET /api/v1/org`; changed by admins only.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{is_plausible_locale_tag, ValidationError};

pub const MAX_ORG_NAME: usize = 100;
/// The logo is shown small (navbar, invoice head): 256 KB is plenty.
pub const MAX_LOGO_BYTES: usize = 256 * 1024;

/// `GET /api/v1/org`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OrgSettings {
    /// The organisation's name in the suite; may be empty.
    pub display_name: String,
    /// BCP-47 tag of a supported language (`en`, `de`): the language
    /// when neither the user nor the browser picks one.
    pub default_locale: String,
    /// IANA name, e.g. `Europe/Berlin`: dates for users without their
    /// own time zone, and for background work.
    pub time_zone: String,
    /// ISO 4217, e.g. `EUR`: new deals and invoices.
    pub default_currency: String,
    /// Path of the logo on tiny-auth (`/api/v1/org/logo?v=<version>`),
    /// `None` without a logo. The `v` changes with the image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo_path: Option<String>,
    /// Ids of the integrations an admin switched on (plan
    /// integrations.md), e.g. `meeting_links`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub integrations: Vec<String>,
    /// Ids of the apps and areas an admin switched off (ADR 97), e.g.
    /// `books` or `crm.deals`. An area is off as well while its app is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switched_off: Vec<String>,
}

/// `PUT /api/v1/org/features/{id}`: use an app or not.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct FeatureInput {
    pub enabled: bool,
    /// Switch the apps along that this one needs, or that need this one.
    /// Without it such a change is refused (409) and names them.
    #[serde(default)]
    pub with_related: bool,
}

/// `PUT /api/v1/org/integrations/{id}`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct IntegrationInput {
    pub enabled: bool,
}

/// Longest meeting link.
pub const MAX_MEETING_URL: usize = 500;

/// Checks a person's meeting link and returns it trimmed; `None` when
/// empty. Any provider is fine, but only `https`, with a real host and
/// without a user name, since the link is opened from a button and
/// mailed to contacts.
pub fn check_meeting_url(input: &str) -> Result<Option<String>, ValidationError> {
    let url = input.trim();
    if url.is_empty() {
        return Ok(None);
    }
    if url.chars().count() > MAX_MEETING_URL {
        return Err(ValidationError::new("meeting-url-too-long").arg("max", MAX_MEETING_URL.to_string()));
    }
    let invalid = || ValidationError::new("meeting-url-invalid");
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\' | '`')) {
        return Err(invalid());
    }
    let rest = match url.get(..8) {
        Some(scheme) if scheme.eq_ignore_ascii_case("https://") => &url[8..],
        _ => return Err(invalid()),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    if host.contains('@') || !name.contains('.') || name.starts_with('.') || name.ends_with('.') {
        return Err(invalid());
    }
    Ok(Some(url.to_string()))
}

/// `PUT /api/v1/org`. Every field is set; the form sends them all.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OrgSettingsInput {
    #[serde(default)]
    pub display_name: String,
    pub default_locale: String,
    pub time_zone: String,
    pub default_currency: String,
}

impl OrgSettingsInput {
    /// Shape checks. Whether the language is supported and the time
    /// zone exists is checked by tiny-auth, which knows both lists.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.display_name.trim().chars().count() > MAX_ORG_NAME {
            return Err(ValidationError::new("org-name-too-long").arg("max", MAX_ORG_NAME.to_string()));
        }
        if !is_plausible_locale_tag(self.default_locale.trim()) {
            return Err(ValidationError::new("locale-invalid").arg("value", self.default_locale.trim()));
        }
        if self.time_zone.trim().is_empty() {
            return Err(ValidationError::new("org-time-zone-required"));
        }
        if !is_currency(self.default_currency.trim()) {
            return Err(ValidationError::new("org-currency-invalid").arg("value", self.default_currency.trim()));
        }
        Ok(())
    }
}

/// Three upper-case letters (ISO 4217 shape).
pub fn is_currency(c: &str) -> bool {
    c.len() == 3 && c.chars().all(|ch| ch.is_ascii_uppercase())
}

/// Checks an uploaded logo and returns its content type. PNG by its
/// signature; SVG only without anything that could run or load: no
/// scripts, event handlers, foreign objects, embedded documents,
/// entity declarations, and links only to `#fragments` or embedded
/// images. A suspicious SVG is refused, never rewritten.
pub fn check_logo(bytes: &[u8]) -> Result<&'static str, ValidationError> {
    if bytes.is_empty() {
        return Err(ValidationError::new("logo-empty"));
    }
    if bytes.len() > MAX_LOGO_BYTES {
        return Err(ValidationError::new("logo-too-large").arg("max", (MAX_LOGO_BYTES / 1024).to_string()));
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok("image/png");
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(ValidationError::new("logo-type"));
    };
    let lower = text.to_ascii_lowercase();
    if !lower.contains("<svg") {
        return Err(ValidationError::new("logo-type"));
    }
    if svg_is_unsafe(&lower) {
        return Err(ValidationError::new("logo-svg-unsafe"));
    }
    Ok("image/svg+xml")
}

/// `lower` is the SVG in ASCII lower case.
fn svg_is_unsafe(lower: &str) -> bool {
    // `<use>` and `<image>` may stay: their links are checked below.
    const TAGS: &[&str] = &["<script", "<foreignobject", "<iframe", "<embed", "<object", "<!doctype", "<!entity", "<?xml-stylesheet"];
    if TAGS.iter().any(|t| lower.contains(t)) {
        return true;
    }
    if lower.contains("javascript:") || lower.contains("@import") || (lower.contains("url(") && !only_fragment_urls(lower)) {
        return true;
    }
    // Event handlers: ` onload=`, `\nonclick =` …
    let bytes = lower.as_bytes();
    for (i, _) in lower.match_indices("on") {
        let before = if i == 0 { b' ' } else { bytes[i - 1] };
        if !(before.is_ascii_whitespace() || before == b'/' || before == b'"' || before == b'\'') {
            continue;
        }
        let rest = &lower[i + 2..];
        let name_len = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
        if name_len > 0 && rest[name_len..].trim_start().starts_with('=') {
            return true;
        }
    }
    // Links: only `#fragment` and embedded raster images.
    for attr in ["href=", "src="] {
        for (i, _) in lower.match_indices(attr) {
            let value = lower[i + attr.len()..].trim_start().trim_start_matches(['"', '\'']);
            if !(value.starts_with('#') || value.starts_with("data:image/png") || value.starts_with("data:image/jpeg")) {
                return true;
            }
        }
    }
    false
}

/// `url(#gradient)` is how SVG fills reference gradients; anything else
/// in `url(…)` would load from elsewhere.
fn only_fragment_urls(lower: &str) -> bool {
    lower.match_indices("url(").all(|(i, _)| lower[i + 4..].trim_start().trim_start_matches(['"', '\'']).starts_with('#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_links_are_https_with_a_host() {
        for ok in
            ["https://zoom.us/j/123?pwd=a.b", " HTTPS://meet.google.com/abc-defg-hij ", "https://teams.microsoft.com/l/meetup-join/19%3a"]
        {
            assert_eq!(check_meeting_url(ok).unwrap().as_deref(), Some(ok.trim()));
        }
        assert_eq!(check_meeting_url("  ").unwrap(), None);
        for bad in [
            "http://zoom.us/j/1",
            "javascript:alert(1)",
            "zoom.us/j/1",
            "https://",
            "https://localhost/x",
            "https://zoom.us@evil.example/j/1",
            "https://zoom.us/j/1 2",
            "https://zoom.us/\"onclick=",
        ] {
            assert_eq!(check_meeting_url(bad).unwrap_err().code, "meeting-url-invalid", "{bad}");
        }
        assert_eq!(check_meeting_url(&format!("https://a.b/{}", "x".repeat(MAX_MEETING_URL))).unwrap_err().code, "meeting-url-too-long");
    }

    fn input() -> OrgSettingsInput {
        OrgSettingsInput {
            display_name: "Beispielverein e.V.".into(),
            default_locale: "de".into(),
            time_zone: "Europe/Berlin".into(),
            default_currency: "EUR".into(),
        }
    }

    #[test]
    fn input_checks() {
        assert!(input().validate().is_ok());
        let long = OrgSettingsInput { display_name: "x".repeat(MAX_ORG_NAME + 1), ..input() };
        assert_eq!(long.validate().unwrap_err().code, "org-name-too-long");
        let cur = OrgSettingsInput { default_currency: "eur".into(), ..input() };
        assert_eq!(cur.validate().unwrap_err().code, "org-currency-invalid");
        let tz = OrgSettingsInput { time_zone: " ".into(), ..input() };
        assert_eq!(tz.validate().unwrap_err().code, "org-time-zone-required");
        let empty_name = OrgSettingsInput { display_name: String::new(), ..input() };
        assert!(empty_name.validate().is_ok(), "the name may stay empty");
    }

    const SAFE_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><defs><linearGradient id="g"/></defs><rect width="10" height="10" fill="url(#g)"/><use href="#g"/><text font-family="Iosevka">on = off</text></svg>"##;

    #[test]
    fn png_and_safe_svg_pass() {
        assert_eq!(check_logo(b"\x89PNG\r\n\x1a\n....").unwrap(), "image/png");
        assert_eq!(check_logo(SAFE_SVG.as_bytes()).unwrap(), "image/svg+xml");
    }

    #[test]
    fn other_files_are_refused() {
        assert_eq!(check_logo(b"").unwrap_err().code, "logo-empty");
        assert_eq!(check_logo(b"GIF89a....").unwrap_err().code, "logo-type");
        assert_eq!(check_logo(b"\xff\xd8\xff\xe0 jpeg").unwrap_err().code, "logo-type");
        assert_eq!(check_logo(&vec![b'a'; MAX_LOGO_BYTES + 1]).unwrap_err().code, "logo-too-large");
    }

    #[test]
    fn svgs_that_could_run_or_load_are_refused() {
        for bad in [
            r#"<svg><script>alert(1)</script></svg>"#,
            r#"<svg><SCRIPT>alert(1)</SCRIPT></svg>"#,
            r#"<svg onload="alert(1)"></svg>"#,
            "<svg><rect\nonclick = 'x'/></svg>",
            r#"<svg><a href="javascript:alert(1)"><text>x</text></a></svg>"#,
            r#"<svg><foreignObject><iframe src="https://evil.example"/></foreignObject></svg>"#,
            r#"<svg><image href="https://tracker.example/p.png"/></svg>"#,
            r#"<svg><use xlink:href="https://evil.example/s.svg#x"/></svg>"#,
            r#"<svg><style>@import url(https://evil.example/a.css);</style></svg>"#,
            r#"<svg><rect fill="url(https://evil.example/x)"/></svg>"#,
            r#"<!DOCTYPE svg [<!ENTITY a "aaaa">]><svg>&a;</svg>"#,
        ] {
            assert_eq!(check_logo(bad.as_bytes()).unwrap_err().code, "logo-svg-unsafe", "{bad}");
        }
    }
}
