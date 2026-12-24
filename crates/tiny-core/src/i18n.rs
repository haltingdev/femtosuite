//! Locale resolution and Fluent message bundles (i18n plan, step 2).
//!
//! **Resolution order** (plan decision 3):
//!
//! 1. the choice cookie `tiny_lang`, this browser's latest explicit
//!    choice: set by the language switch and by tiny-auth's settings
//!    page, on the suite's shared cookie domain (`TINY_COOKIE_DOMAIN`)
//!    so one switch covers every app
//! 2. the authenticated user's saved setting, travelling as the
//!    internal `x-tiny-user-locale` header (set by tiny-auth-client's
//!    auth middleware from the validated session user). It applies on
//!    devices without a cookie and picks the language of mails. The
//!    switch saves it too when the user is signed in (ADR 30)
//! 3. `Accept-Language` header (q-value aware)
//! 4. `TINY_DEFAULT_LOCALE` env, else English
//!
//! **Messages** are Fluent (`.ftl`) files, embedded at compile time:
//! each app ships `locales/<lang>/<app>.ftl`, tiny-ui ships the shared
//! `suite.ftl`. Bundles are built once per (app, locale) and cached;
//! [`Tr`] is the per-request helper templates call (`{{ tr.t("key") }}`).
//! Missing keys fall back to English, then to the key itself (visible,
//! and caught by the step-8 guards).
//!
//! Machine interfaces (REST, MCP, JSON, DB enums, logs) stay English —
//! this module only serves human-facing web UI and (step 6) mails.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::HeaderMap;
use fluent_bundle::concurrent::FluentBundle;
pub use fluent_bundle::FluentArgs;
use fluent_bundle::{FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

/// A supported display locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Locale {
    #[default]
    En,
    De,
    /// Dev/test tooling (i18n plan step 8): the pseudo-locale wraps
    /// every message in `[!! … !!]` so untranslated text stands out
    /// when clicking through the UI. Activated only via the
    /// `TINY_PSEUDO_LOCALE` env var, in dev mode, in [`resolve_locale`] — never
    /// selectable by users (not in [`Locale::ALL`], not accepted by
    /// [`Locale::supported`]).
    Pseudo,
}

impl Locale {
    /// All supported locales, for pickers and parity tests.
    pub const ALL: [Locale; 2] = [Locale::En, Locale::De];

    /// Map a BCP-47 tag to a supported locale by primary subtag:
    /// "de", "de-DE", "de-AT" → `De`; "en", "en-US" → `En`;
    /// anything unknown → `En` (the suite default).
    pub fn from_tag(tag: &str) -> Locale {
        supported(tag).unwrap_or_default()
    }

    /// Strict parse: `Some` only for actually-supported languages
    /// (`None` for "fr" etc.) — for validating user input like the
    /// language-switch route.
    pub fn supported(tag: &str) -> Option<Locale> {
        supported(tag)
    }

    /// BCP-47 tag for `<html lang>`, cookies and message lookup.
    pub fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::De => "de",
            Locale::Pseudo => "x-pseudo",
        }
    }

    /// The language's own name (autonym) — never translated: the
    /// language switch shows "Deutsch" even in the English UI.
    pub fn name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::De => "Deutsch",
            Locale::Pseudo => "[!! Pseudo !!]",
        }
    }

    /// Flag symbol in the suite icon sprite, shown next to the
    /// language name in the language switch (ADR 30). The pseudo-locale
    /// renders the English sources, so it shows the English flag.
    pub fn flag_icon(self) -> &'static str {
        match self {
            Locale::En | Locale::Pseudo => "flag-en",
            Locale::De => "flag-de",
        }
    }

    fn language_identifier(self) -> LanguageIdentifier {
        match self {
            // The pseudo-locale wraps the English sources, so it
            // formats with English plural rules.
            Locale::Pseudo => Locale::En.language_identifier(),
            _ => self.tag().parse().expect("valid language tag"),
        }
    }
}

/// Like [`Locale::from_tag`], but `None` for unsupported languages so
/// negotiation can skip them instead of treating them as English.
fn supported(tag: &str) -> Option<Locale> {
    let primary = tag.trim().split(['-', '_', ';']).next().unwrap_or("").to_ascii_lowercase();
    match primary.as_str() {
        "en" => Some(Locale::En),
        "de" => Some(Locale::De),
        _ => None,
    }
}

/// Server default locale: the org's language (set in tiny-auth,
/// [`crate::org`]), else [`env_default_locale`].
pub fn default_locale() -> Locale {
    crate::org::get().and_then(|d| d.locale).unwrap_or_else(env_default_locale)
}

/// `TINY_DEFAULT_LOCALE` (e.g. "de"), else English.
pub fn env_default_locale() -> Locale {
    crate::config::get("TINY_DEFAULT_LOCALE").map(|v| Locale::from_tag(&v)).unwrap_or_default()
}

/// Resolve the locale from `Accept-Language` alone (q-value aware,
/// first supported language wins), falling back to the server default.
pub fn locale_from_headers(headers: &HeaderMap) -> Locale {
    let Some(value) = headers.get(axum::http::header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()) else {
        return default_locale();
    };

    let mut entries: Vec<(&str, f32)> = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut segs = part.split(';');
        let tag = segs.next().unwrap_or("").trim();
        if tag.is_empty() || tag == "*" {
            continue;
        }
        let mut q = 1.0f32;
        for seg in segs {
            if let Some(raw) = seg.trim().strip_prefix("q=") {
                q = raw.parse().unwrap_or(1.0);
            }
        }
        entries.push((tag, q));
    }
    // Highest q first; sort_by is stable so equal q keeps header order.
    entries.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    for (tag, q) in entries {
        if q <= 0.0 {
            continue;
        }
        if let Some(locale) = supported(tag) {
            return locale;
        }
    }
    default_locale()
}

/// Name of the cookie holding this browser's language choice. It
/// ranks first in [`resolve_locale`] (ADR 30).
pub const LOCALE_COOKIE: &str = "tiny_lang";

/// The `Set-Cookie` value storing `locale` as this browser's choice.
/// `None` deletes the cookie (the user cleared their preference).
///
/// The cookie goes on the suite's shared domain (`TINY_COOKIE_DOMAIN`,
/// the same variable tiny-auth uses for the session cookie, ADR 23),
/// so switching in one app switches every app. `secure` adds `Secure`
/// (the request arrived over https).
pub fn locale_cookie(locale: Option<Locale>, secure: bool) -> String {
    let mut cookie = match locale {
        Some(l) => format!("{LOCALE_COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Lax", l.tag()),
        None => format!("{LOCALE_COOKIE}=; Path=/; Max-Age=0; SameSite=Lax"),
    };
    if let Some(domain) = cookie_domain() {
        cookie.push_str(&format!("; Domain={domain}"));
    }
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

/// `TINY_COOKIE_DOMAIN`, normalized like tiny-auth does; `None` when
/// unset (host-only cookies, fine on localhost).
fn cookie_domain() -> Option<String> {
    crate::config::get("TINY_COOKIE_DOMAIN").map(|d| d.trim().trim_start_matches('.').to_ascii_lowercase()).filter(|d| !d.is_empty())
}

/// Internal header carrying the authenticated user's locale setting.
/// Set by tiny-auth-client's auth middleware (and tiny-auth's own web
/// middleware) from the validated session user; client-sent copies are
/// stripped at that trust boundary. Read first in [`resolve_locale`].
pub const USER_LOCALE_HEADER: &str = "x-tiny-user-locale";

/// Full locale resolution for a request: choice cookie → user setting
/// header → `Accept-Language` → server default. Unsupported values
/// (cookie or header) are ignored, not treated as English.
pub fn resolve_locale(headers: &HeaderMap) -> Locale {
    // Dev/test tooling (i18n plan step 8): TINY_PSEUDO_LOCALE=1 renders
    // every message wrapped in `[!! … !!]` so untranslated text stands
    // out. Checked first so it wins over every user preference. Only in
    // dev mode (ADR 21: TINY_DEV is the one dev switch), so a stray
    // variable can't garble a production UI.
    if pseudo_locale_enabled() {
        return Locale::Pseudo;
    }
    if let Some(tag) = crate::web::cookie_value(headers, LOCALE_COOKIE) {
        if let Some(locale) = supported(&tag) {
            return locale;
        }
    }
    if let Some(tag) = headers.get(USER_LOCALE_HEADER).and_then(|v| v.to_str().ok()) {
        if let Some(locale) = supported(tag) {
            return locale;
        }
    }
    locale_from_headers(headers)
}

/// Whether the pseudo-locale is on: `TINY_PSEUDO_LOCALE=1` together
/// with dev mode (`TINY_DEV=1`).
fn pseudo_locale_enabled() -> bool {
    let on = crate::config::flag;
    on("TINY_PSEUDO_LOCALE") && on("TINY_DEV")
}

/// axum extractor resolving the request locale:
/// `async fn handler(locale: Locale, …)`.
impl<S> FromRequestParts<S> for Locale
where
    S: Send + Sync,
{
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(resolve_locale(&parts.headers))
    }
}

/// A compiled Fluent bundle for one locale (thread-safe variant, so
/// bundles can be cached globally and shared across requests).
pub type Bundle = FluentBundle<FluentResource>;

fn build_bundle(locale: Locale, sources: &[&str]) -> Bundle {
    let mut bundle = Bundle::new_concurrent(vec![locale.language_identifier()]);
    // No bidi-isolation marks around interpolated values: our
    // interpolations are ids, counts and emails rendered into HTML,
    // where the marks would only add invisible characters.
    bundle.set_use_isolating(false);
    for source in sources {
        if source.trim().is_empty() {
            continue;
        }
        let resource = FluentResource::try_new((*source).to_string()).expect("embedded .ftl must parse");
        // Later sources override earlier ones (app over suite).
        bundle.add_resource_overriding(resource);
    }
    bundle
}

/// Bundles by (catalog, language), built on first use.
type BundleCache = Mutex<HashMap<(&'static str, Locale), Arc<Bundle>>>;
static BUNDLES: OnceLock<BundleCache> = OnceLock::new();

/// The cached bundle for `app` + `locale`, built on first use.
///
/// `app` must be a unique per-crate id (e.g. `"crm"`, `"suite"`) — it
/// is the cache key, so two callers must never pass the same id with
/// different sources. `sources` are `.ftl` contents for that locale,
/// lowest precedence first (shared suite messages, then app messages).
pub fn bundle(app: &'static str, locale: Locale, sources: &[&'static str]) -> Arc<Bundle> {
    let cache = BUNDLES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().expect("bundle cache poisoned");
    map.entry((app, locale)).or_insert_with(|| Arc::new(build_bundle(locale, sources))).clone()
}

/// Per-request translator passed into Askama templates as `tr`:
/// `{{ tr.t("nav-contacts") }}`, `<html lang="{{ tr.lang() }}">`.
///
/// Lookup order: the request locale, then English, then the key
/// itself (a missing key is visible in the UI and logged).
#[derive(Clone)]
pub struct Tr {
    locale: Locale,
    primary: Arc<Bundle>,
    english: Arc<Bundle>,
}

impl Tr {
    pub fn new(locale: Locale, primary: Arc<Bundle>, english: Arc<Bundle>) -> Tr {
        Tr { locale, primary, english }
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    /// BCP-47 tag for `<html lang>`.
    pub fn lang(&self) -> &'static str {
        self.locale.tag()
    }

    /// Whether a message id exists (in this locale or in English).
    pub fn has(&self, id: &str) -> bool {
        has_message(&self.primary, id) || has_message(&self.english, id)
    }

    /// Resolve a message id without arguments.
    pub fn t(&self, id: &str) -> String {
        self.t_args(id, None)
    }

    /// Resolve a message id with Fluent arguments (`{ $count }` etc.).
    pub fn t_args(&self, id: &str, args: Option<&FluentArgs>) -> String {
        if let Some(out) = format_message(&self.primary, id, args) {
            return out;
        }
        if self.locale != Locale::En {
            if let Some(out) = format_message(&self.english, id, args) {
                return out;
            }
        }
        tracing::warn!(%id, locale = self.locale.tag(), "missing i18n message key");
        id.to_string()
    }

    /// Resolve a message with a single variable:
    /// `tr.t_var("edit-contact-heading", "id", contact.id)` for
    /// `edit-contact-heading = Edit contact #{$id}`.
    pub fn t_var<'a>(&self, id: &str, var: &'a str, value: impl Into<FluentValue<'a>>) -> String {
        let mut args = FluentArgs::new();
        args.set(var, value);
        self.t_args(id, Some(&args))
    }

    /// Resolve an enum label `"{prefix}-{value}"` (e.g. `status-open`
    /// for the value `open`). Falls back to the **raw value** when no
    /// locale defines the key — enum values are stable English
    /// identifiers, so an untranslated label still reads correctly
    /// (unlike a bare message key).
    pub fn t_enum(&self, prefix: &str, value: &str) -> String {
        let key = format!("{prefix}-{value}");
        let known = has_message(&self.primary, &key) || (self.locale != Locale::En && has_message(&self.english, &key));
        if known {
            self.t(&key)
        } else {
            value.to_string()
        }
    }

    /// Render a coded error in this locale: the `code` is the Fluent
    /// message key, `args` its variables. Works for both
    /// [`crate::error::CodeError`] and the contract crates'
    /// `ValidationError` — identical shape by design (i18n step 5).
    pub fn t_code(&self, code: &str, args: &[(String, String)]) -> String {
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            fa.set(k.as_str(), v.as_str());
        }
        self.t_args(code, Some(&fa))
    }
}

fn format_message(bundle: &Bundle, id: &str, args: Option<&FluentArgs>) -> Option<String> {
    let message = bundle.get_message(id)?;
    let pattern = message.value()?;
    let mut errors = Vec::new();
    let out = bundle.format_pattern(pattern, args, &mut errors);
    if !errors.is_empty() {
        tracing::warn!(%id, ?errors, "i18n format errors");
    }
    Some(out.into_owned())
}

fn has_message(bundle: &Bundle, id: &str) -> bool {
    bundle.get_message(id).and_then(|m| m.value()).is_some()
}

// ---- Guard tooling (i18n plan step 8) ------------------------------------
// Helpers shared by the per-crate guard tests: ftl key extraction, the
// pseudo-locale source transform, static `tr.t*` reference scanning and
// HTML text-node extraction for the no-bare-English check. `doc(hidden)`
// dev tooling — not part of the runtime API.

/// Extract the message ids of an ftl source (lines of the form
/// `key = value`; comments and blank lines skipped). Guard tests use
/// this for en/de key-parity checks.
#[doc(hidden)]
pub fn ftl_keys(source: &str) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    for line in source.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, _)) = line.split_once(" = ") {
            let key = key.trim();
            if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                keys.insert(key.to_string());
            }
        }
    }
    keys
}

/// The pseudo-locale transform (i18n plan step 8): wrap every message
/// value in `[!! … !!]`, keeping placeables (`{ $var }`) intact, so a
/// rendered page shows exactly which strings come from the message
/// catalog — anything unwrapped is untranslated.
///
/// Select expressions (plurals) stay valid: the `{ $count ->` opener
/// and the closing `}` are kept as they are, and each variant's text
/// is wrapped (`[one] [!! { $count } minute !!]`). Other continuation
/// lines are wrapped in place.
#[doc(hidden)]
pub fn pseudo_source(source: &str) -> String {
    let mut out = String::with_capacity(source.len() + 256);
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "}" {
            out.push_str(line);
        } else if let Some((key, value)) = line.split_once(" = ") {
            out.push_str(key);
            if value.trim_end().ends_with("->") {
                // Opens a select expression: the variants get wrapped.
                out.push_str(" = ");
                out.push_str(value);
            } else {
                out.push_str(" = [!! ");
                out.push_str(value);
                out.push_str(" !!]");
            }
        } else if let Some((selector, text)) = variant(line) {
            out.push_str(selector);
            out.push_str(" [!! ");
            out.push_str(text);
            out.push_str(" !!]");
        } else {
            // Continuation line of a multi-line message: wrap in place.
            out.push_str("[!! ");
            out.push_str(line);
            out.push_str(" !!]");
        }
        out.push('\n');
    }
    out
}

/// Remove the dev toolbar (ADR 19) from a page, for the pseudo-locale
/// guard: the pseudo-locale only runs in dev mode, where the toolbar is
/// shown, and its labels are deliberately untranslated dev tooling.
#[doc(hidden)]
pub fn strip_dev_toolbar(html: &str) -> String {
    let Some(start) = html.find("<div class=\"dev-toolbar\"") else {
        return html.to_string();
    };
    match html[start..].find("</div>") {
        Some(end) => format!("{}{}", &html[..start], &html[start + end + "</div>".len()..]),
        None => html[..start].to_string(),
    }
}

/// Split a select-expression variant line (`   *[other] { $n } days`)
/// into its selector part (`   *[other]`) and its text.
fn variant(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    if !(trimmed.starts_with('[') || trimmed.starts_with("*[")) {
        return None;
    }
    let end = line.find(']')? + 1;
    Some((&line[..end], line[end..].trim_start()))
}

/// Extract static message-key references from template or Rust source:
/// `tr.t("key")`, `tr.t_var("key", …)`, `tr.t_args("key", …)` and
/// `tr.t_code("key", …)`. `tr.t_enum("prefix", value)` references are
/// dynamic (the key is `prefix-value`) and returned with a `:` suffix
/// marker so callers can skip or handle them separately.
#[doc(hidden)]
pub fn tr_key_references(source: &str) -> Vec<String> {
    let mut keys = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            // find the preceding call: tr.t("…", tr.t_var("…" etc.
            let start = i + 1;
            let mut j = start;
            while j < bytes.len() && bytes[j] != b'"' {
                j += 1;
            }
            if j < bytes.len() {
                let candidate = &source[start..j];
                // look back for the call pattern within 24 chars
                let lookback_start = i.saturating_sub(24);
                let lookback = &source[lookback_start..i];
                for call in ["tr.t(", "tr.t_var(", "tr.t_args(", "tr.t_code("] {
                    if lookback.ends_with(call) {
                        keys.push(candidate.to_string());
                        break;
                    }
                }
                if lookback.ends_with("tr.t_enum(") {
                    keys.push(format!("{candidate}:"));
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    keys
}

/// Extract the visible text nodes of an HTML fragment: tags, comments,
/// `{{ … }}`/`{% … %}` template markers, <script>/<style>/<pre>/<code>
/// contents and HTML entities are removed; what remains is candidate
/// user-visible text for the no-bare-English scan (step 8).
#[doc(hidden)]
pub fn html_text_nodes(html: &str) -> Vec<String> {
    let mut text = String::with_capacity(html.len());
    let mut chars = html.chars().peekable();
    let mut skip_depth = 0usize; // inside <script>/<style>/<pre>/<code>
    while let Some(c) = chars.next() {
        match c {
            '<' => {
                // comment?
                if chars.peek() == Some(&'!') {
                    for c2 in chars.by_ref() {
                        if c2 == '>' {
                            break;
                        }
                    }
                    continue;
                }
                let mut tag = String::new();
                for c2 in chars.by_ref() {
                    if c2 == '>' {
                        break;
                    }
                    tag.push(c2);
                }
                let name = tag.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
                if matches!(name.as_str(), "script" | "style" | "pre" | "code") {
                    if tag.starts_with('/') {
                        skip_depth = skip_depth.saturating_sub(1);
                    } else if !tag.ends_with('/') {
                        skip_depth += 1;
                    }
                }
                text.push(' ');
            }
            '{' if chars.peek() == Some(&'{') || chars.peek() == Some(&'%') => {
                // Askama marker: skip to the closing }} or %}
                let close = if chars.peek() == Some(&'{') { "}}" } else { "%}" };
                let mut prev = '\0';
                for c2 in chars.by_ref() {
                    if prev == close.chars().next().unwrap() && c2 == close.chars().nth(1).unwrap() {
                        break;
                    }
                    prev = c2;
                }
                text.push(' ');
            }
            '&' => {
                // entity: skip to ';' (keep a space so words don't merge)
                for c2 in chars.by_ref() {
                    if c2 == ';' {
                        break;
                    }
                }
                text.push(' ');
            }
            _ => {
                if skip_depth == 0 {
                    text.push(c);
                }
            }
        }
    }
    text.split_whitespace().map(str::to_string).filter(|w| w.chars().any(|c| c.is_alphabetic())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN: &str = "hello = Hello\nbye = Goodbye\nedit-item = Edit item #{$id}\nstatus-open = Open\nemail-invalid = { $value } is not a valid email address\n";
    const DE: &str = "hello = Hallo\nedit-item = Element #{$id} bearbeiten\nstatus-open = Offen\nemail-invalid = { $value } ist keine gueltige E-Mail-Adresse\n";
    const SUITE_EN: &str = "suite-key = Suite EN\n";
    const SUITE_DE: &str = "suite-key = Suite DE\n";

    fn tr_for(locale: Locale) -> Tr {
        let english = bundle("test-app", Locale::En, &[SUITE_EN, EN]);
        let primary = if locale == Locale::En { english.clone() } else { bundle("test-app", locale, &[SUITE_DE, DE]) };
        Tr::new(locale, primary, english)
    }

    #[test]
    fn locale_tags_and_names() {
        assert_eq!(Locale::from_tag("de-AT"), Locale::De);
        assert_eq!(Locale::from_tag("fr"), Locale::En);
        assert_eq!(Locale::De.tag(), "de");
        assert_eq!(Locale::De.name(), "Deutsch");
        assert_eq!(Locale::En.name(), "English");
        assert_eq!(Locale::ALL.len(), 2);
    }

    #[test]
    fn cookie_beats_accept_language() {
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::ACCEPT_LANGUAGE, "en".parse().unwrap());
        headers.insert(axum::http::header::COOKIE, format!("{LOCALE_COOKIE}=de").parse().unwrap());
        assert_eq!(resolve_locale(&headers), Locale::De);
        // Unsupported cookie values are ignored, not forced to English.
        headers.insert(axum::http::header::COOKIE, format!("{LOCALE_COOKIE}=fr").parse().unwrap());
        assert_eq!(resolve_locale(&headers), Locale::En);
        // No cookie → Accept-Language.
        headers.remove(axum::http::header::COOKIE);
        headers.insert(axum::http::header::ACCEPT_LANGUAGE, "de-DE,de;q=0.9".parse().unwrap());
        assert_eq!(resolve_locale(&headers), Locale::De);
    }

    #[test]
    fn cookie_beats_user_setting_header() {
        let mut headers = HeaderMap::new();
        headers.insert(axum::http::header::COOKIE, format!("{LOCALE_COOKIE}=en").parse().unwrap());
        headers.insert(USER_LOCALE_HEADER, "de".parse().unwrap());
        // This browser's explicit choice wins over the saved setting.
        assert_eq!(resolve_locale(&headers), Locale::En);
        // Without a cookie (a new device), the saved setting applies,
        // even against Accept-Language.
        headers.remove(axum::http::header::COOKIE);
        headers.insert(axum::http::header::ACCEPT_LANGUAGE, "en".parse().unwrap());
        assert_eq!(resolve_locale(&headers), Locale::De);
        // An unsupported user header value is ignored.
        headers.insert(USER_LOCALE_HEADER, "fr".parse().unwrap());
        assert_eq!(resolve_locale(&headers), Locale::En);
    }

    #[test]
    fn locale_cookie_sets_and_clears() {
        let set = locale_cookie(Some(Locale::De), true);
        assert!(set.starts_with("tiny_lang=de; Path=/; Max-Age=31536000"));
        assert!(set.ends_with("; Secure"));
        let clear = locale_cookie(None, false);
        assert!(clear.starts_with("tiny_lang=; Path=/; Max-Age=0"));
        assert!(!clear.contains("Secure"));
    }

    #[test]
    fn tr_resolves_with_english_fallback() {
        let de = tr_for(Locale::De);
        assert_eq!(de.t("hello"), "Hallo");
        assert_eq!(de.lang(), "de");
        // Missing in German → English fallback.
        assert_eq!(de.t("bye"), "Goodbye");
        // Missing everywhere → the key itself.
        assert_eq!(de.t("no-such-key"), "no-such-key");
        // Shared suite messages resolve too.
        assert_eq!(de.t("suite-key"), "Suite DE");

        let en = tr_for(Locale::En);
        assert_eq!(en.t("hello"), "Hello");
        assert_eq!(en.t("suite-key"), "Suite EN");
    }

    #[test]
    fn pseudo_source_keeps_plurals_valid() {
        let src = "plain = Hello { $name }\nexpiry = { $count ->\n    [one] { $count } minute\n   *[other] { $count } minutes\n}\n";
        let pseudo = pseudo_source(src);
        let bundle = bundle("pseudo-plural-test", Locale::Pseudo, &[Box::leak(pseudo.into_boxed_str())]);
        let mut args = FluentArgs::new();
        args.set("count", 1);
        assert_eq!(format_message(&bundle, "expiry", Some(&args)).unwrap(), "[!! 1 minute !!]");
        args.set("count", 15);
        assert_eq!(format_message(&bundle, "expiry", Some(&args)).unwrap(), "[!! 15 minutes !!]");
        let mut args = FluentArgs::new();
        args.set("name", "Ada");
        assert_eq!(format_message(&bundle, "plain", Some(&args)).unwrap(), "[!! Hello Ada !!]");
    }

    #[test]
    fn bundles_are_cached_per_app_and_locale() {
        let a = bundle("cache-app", Locale::En, &[EN]);
        let b = bundle("cache-app", Locale::En, &[EN]);
        assert!(Arc::ptr_eq(&a, &b));
        let c = bundle("cache-app", Locale::De, &[DE]);
        assert!(!Arc::ptr_eq(&a, &c));
        let d = bundle("other-app", Locale::En, &[EN]);
        assert!(!Arc::ptr_eq(&a, &d));
    }

    #[test]
    fn t_var_interpolates_and_t_enum_falls_back_to_raw_value() {
        let de = tr_for(Locale::De);
        assert_eq!(de.t_var("edit-item", "id", 42i64), "Element #42 bearbeiten");
        let en = tr_for(Locale::En);
        assert_eq!(en.t_var("edit-item", "id", 7i64), "Edit item #7");
        // Enum label translated…
        assert_eq!(de.t_enum("status", "open"), "Offen");
        assert_eq!(en.t_enum("status", "open"), "Open");
        // …and unknown values fall back to the raw value, not a key.
        assert_eq!(de.t_enum("status", "weird"), "weird");
        assert_eq!(en.t_enum("status", "weird"), "weird");
    }

    #[test]
    fn t_code_renders_coded_errors_with_args() {
        let de = tr_for(Locale::De);
        let args = vec![("value".to_string(), "nope".to_string())];
        assert_eq!(de.t_code("email-invalid", &args), "nope ist keine gueltige E-Mail-Adresse");
        let en = tr_for(Locale::En);
        assert_eq!(en.t_code("email-invalid", &args), "nope is not a valid email address");
        // Unknown code → the code itself (visible, warn-logged).
        assert_eq!(de.t_code("no-such-code", &[]), "no-such-code");
        // Core CodeError shape renders identically.
        let err = crate::error::CodeError::new("email-invalid").arg("value", "nope");
        assert_eq!(de.t_code(err.code, &err.args), "nope ist keine gueltige E-Mail-Adresse");
    }
}
