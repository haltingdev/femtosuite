//! # Tiny UI — the suite's shared design language
//!
//! Every Tiny suite app serves the same stylesheet, embedded in this
//! crate, so all apps look and feel identical *by construction* — there
//! is no per-app CSS to drift apart.
//!
//! - **Framework**: [Bulma](https://bulma.io) v1.0.4 (MIT, vendored in
//!   `styles/bulma.min.css`, license in `styles/BULMA-LICENSE.md`) — a
//!   large, pure-CSS component catalog: navbar, card, box, field,
//!   table, tag, message, button, modal, tabs, ... No build step, no JS
//!   required for our usage.
//! - **Suite theme layer** (`styles/suite.css`): the suite brand (Bulma
//!   HSL channel overrides), the semantic state→color palette for tags,
//!   and a few layout glues. Everything else comes from Bulma.
//!
//! ## Usage in an app
//!
//! ```no_run
//! # use axum::{Router, routing::get};
//! let app: Router = Router::new()
//!     .route("/static/suite.css", get(tiny_ui::stylesheet));
//! # let _ = app;
//! ```
//!
//! And in the app's base template:
//!
//! ```html
//! <html lang="en" data-theme="light">  <!-- pin the light theme -->
//! <link rel="stylesheet" href="/static/suite.css">
//! ```
//!
//! ## The design language
//!
//! - **Visual style** "Daylight" (ADR 31): a light bar, one signal
//!   colour per app (set from `<html data-app="crm|projects|orders|auth">`
//!   in the base template), monospace figures, status lamps. Links and
//!   the focus ring are `#1f5fbf`, themed into Bulma via its
//!   `--bulma-link-*` / `--bulma-primary-*` HSL channels.
//! - **Components**: Bulma's — `navbar`, `card`/`card-content`, `box`,
//!   `field is-grouped`, `table is-striped`, `tag`, `message`,
//!   `button is-link`, `columns`, plus Bulma helper classes
//!   (`has-text-grey`, `is-size-7`, spacing helpers).
//! - **Semantic states**: templates write `class="tag is-{{ state }}"`;
//!   `suite.css` draws them as a lamp (a dot) plus the word:
//!   - blue — open, active, todo, lead, normal
//!   - amber — pending, doing, qualified, proposal
//!   - green — done, won
//!   - off (hollow dot) — closed, lost, low, archived
//!   - red — high (urgent)
//! - **Switches**: whatever is on or off is a `suite-toggle`, a link or a
//!   button that is green with `is-on` and red without, instead of a tag
//!   and a button next to each other. Its `aria-label` says what it does.
//!
//! New apps get the whole language by mounting one route and linking one
//! stylesheet — and new states join the palette here, in one place.
//!
//! ## Shared components
//!
//! Beyond the stylesheet, this crate also serves shared interactive
//! components so they stay identical across apps:
//!
//! - **App picker** (`picker` module): the suite app-switcher in the
//!   navbar's right corner. Apps mount `app_picker` +
//!   `app_picker_close` and add the button markup to their base
//!   template; the app list comes from `tiny_core::config::suite_apps()`.
//! - **Mobile nav** (`nav_js` handler): the shared burger-menu toggle
//!   script, mounted at `/static/nav.js` (ADR 12).
//!
//! ## Mobile friendly by default
//!
//! Bulma is mobile-first; these conventions keep every suite app usable
//! on a phone. They are part of the design language, so new apps follow
//! them from day one:
//!
//! 1. **Viewport meta** in the base template:
//!    `<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">`
//!    (suite.css keeps the page clear of the notch and the home bar).
//! 2. **Tables**: always wrap in `<div class="table-container">`
//!    (horizontal scroll fallback) and hide secondary columns on phones
//!    with Bulma's `is-hidden-mobile` on both the `<th>` and the `<td>`
//!    (hiding only the header leaves an empty column).
//! 3. **Stat grids**: `columns is-multiline` with
//!    `column is-half-mobile` — two cards per row on phones, auto on
//!    desktop.
//! 4. **Forms**: `field is-grouped is-grouped-multiline` so controls
//!    wrap instead of overflowing.
//! 5. **Navbar**: burger menu on mobile — collapsed by default,
//!    toggled by the shared `/static/nav.js` (`nav_js` handler); a
//!    `<noscript>` fallback in the base template keeps the menu
//!    visible without JavaScript (ADR 12).
//! 6. **Touch targets**: row-action buttons use `button is-small`;
//!    primary actions use full-size `button is-link`.
//! 7. **No browser around it**: an installed app on an iPhone has no
//!    back button, and a file it opens has no way out. The base template
//!    carries `phone_bar`, and every link to a file on the app's own
//!    address says so: `data-file`, or `data-file="image"` for a picture
//!    (ADR 106).

use axum::http::header;
use axum::response::{IntoResponse, Response};

mod features;
pub use features::{area_name, features_mw};
mod org;
mod source;
pub use source::source_footer;
mod install;
mod phone;
mod picker;
pub use install::install_head;
pub use org::{org_mark, org_sign_in};
pub use phone::phone_bar;
pub use picker::{app_picker, app_picker_close, AppPickerQuery};

mod toolbar;
pub use toolbar::{dev_toolbar_mw, DevToolbar, DevToolbarItem};

mod i18n;
pub use i18n::{suite_tr, translator, SUITE_FTL_DE, SUITE_FTL_EN};

mod lang;
pub use lang::{lang_picker, lang_picker_close, set_locale, SetLocaleQuery};

pub mod commands;
pub use commands::{command_list, command_pick, CommandSpec};

pub mod linked_events;
pub mod search;
pub use search::{search_bar, search_dropdown, wiki_mentions};

pub mod hours;
pub use hours::time_hours;

pub mod a11y;
pub mod attachments;
pub use attachments::attachments_panel;
pub mod settings;
pub use settings::{settings_head, SettingsSection};

/// Bulma v1.0.4 (MIT) — vendored; see `styles/BULMA-LICENSE.md`.
pub const BULMA_CSS: &str = include_str!("../styles/bulma.min.css");

/// The Tiny suite theme layer on top of Bulma.
pub const SUITE_CSS: &str = include_str!("../styles/suite.css");

/// The suite's icon sprite (Feather Icons, MIT — see the file header).
/// Templates reference glyphs as
/// `<svg class="suite-icon"><use href="/static/icons.svg#i-edit"/></svg>`.
pub const ICONS_SVG: &str = include_str!("../styles/icons.svg");

/// The shared mobile-nav toggle script (burger menu). Progressive
/// enhancement only — without it, each app's `<noscript>` fallback
/// keeps the menu visible.
pub const NAV_JS: &str = include_str!("../assets/nav.js");

/// htmx v2.0.4 (0BSD), vendored; see `assets/HTMX-LICENSE.md`. Served
/// from the app's own origin so that no page loads script from
/// elsewhere (ADR 74).
pub const HTMX_JS: &str = include_str!("../assets/htmx.min.js");

/// The licence texts of everything an app ships: the Rust crates, the
/// wiki editor's packages and the vendored assets. Written by
/// `scripts/licences.mjs`; `scripts/ci.sh licences` fails when it is out
/// of date. Linked from the foot of every page.
pub const LICENCES_TXT: &str = include_str!("../assets/licences.txt");

/// The shared routes every suite app mounts (ADRs 3 and 8): the suite
/// stylesheet, icon sprite and nav script, the app picker, and the
/// language switch (i18n plan step 2).
/// `.merge(tiny_ui::suite_routes())` replaces seven per-app routes.
///
/// For an app whose router is behind its sign-in check as a whole.
/// One that also serves pages to people who are not signed in
/// (tiny-auth) mounts the two halves itself and guards the second.
pub fn suite_routes<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    suite_public_routes().merge(suite_signed_in_routes())
}

/// The shared routes a page needs before anyone is signed in: the
/// static files, the app picker and the language switch.
pub fn suite_public_routes<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    use axum::routing::get;
    axum::Router::new()
        .route("/static/suite.css", get(stylesheet))
        .route("/static/icons.svg", get(icons))
        .route("/static/nav.js", get(nav_js))
        .route("/static/htmx.js", get(htmx_js))
        .route("/static/licences.txt", get(licences_txt))
        .route("/static/app/{file}", get(install::install_file))
        .route("/web/app-picker", get(app_picker))
        .route("/web/app-picker/close", get(app_picker_close))
        .route("/web/lang-picker", get(lang_picker))
        .route("/web/lang-picker/close", get(lang_picker_close))
        .route("/web/lang/{tag}", axum::routing::post(set_locale))
}

/// The shared routes that ask other apps on the user's behalf (search,
/// commands, the panels of a record): only for a signed-in user.
pub fn suite_signed_in_routes<S: Clone + Send + Sync + 'static>() -> axum::Router<S> {
    use axum::routing::get;
    axum::Router::new()
        .route("/web/search", get(search_dropdown))
        .route("/web/commands/pick", get(command_pick))
        .route("/web/wiki-mentions", get(wiki_mentions))
        .route("/web/time-hours", get(time_hours))
        .route("/web/attachments", get(attachments_panel))
        .route("/web/linked-events", get(linked_events::linked_events))
}

/// HTTP handler serving the complete suite stylesheet (Bulma + theme
/// layer). Mount it in every app at `/static/suite.css`.
pub async fn stylesheet() -> Response {
    let css = format!("{BULMA_CSS}\n{SUITE_CSS}");
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], css).into_response()
}

/// HTTP handler serving the suite icon sprite. Mount it in every app
/// at `/static/icons.svg`.
pub async fn icons() -> Response {
    ([(header::CONTENT_TYPE, "image/svg+xml")], ICONS_SVG).into_response()
}

/// HTTP handler serving the shared mobile-nav toggle script. Mount it
/// in every app at `/static/nav.js` and include it from the base
/// template with `<script src="/static/nav.js" defer></script>` plus
/// the `<noscript>` menu fallback (see ADR 12).
pub async fn nav_js() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], NAV_JS).into_response()
}

/// HTTP handler serving the licence texts at `/static/licences.txt`.
pub async fn licences_txt() -> Response {
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], LICENCES_TXT).into_response()
}

/// HTTP handler serving the vendored htmx at `/static/htmx.js`.
pub async fn htmx_js() -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], HTMX_JS).into_response()
}
