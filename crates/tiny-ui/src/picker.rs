//! # App picker — the suite's shared app-switcher component
//!
//! Every suite app shows the same picker button in the right corner of
//! its navbar. It is served by this crate (like the stylesheet), so the
//! component cannot drift between apps:
//!
//! - `app_picker` renders the open menu (HTMX swaps it into
//!   `#app-picker-menu`); a full-screen transparent backdrop closes it
//!   again via `app_picker_close` — the same pattern as the edit modals.
//! - The app list comes from `tiny_core::config::suite_apps()`; the
//!   requesting app marks itself via the `?current=<id>` query param.
//!   Apps that fail their health check (down or not deployed) are
//!   hidden — see `tiny_core::availability` (ADRs 6 and 11).
//!
//! Mount in every app:
//!
//! ```no_run
//! # use axum::{Router, routing::get};
//! let app: Router = Router::new()
//!     .route("/web/app-picker", get(tiny_ui::app_picker))
//!     .route("/web/app-picker/close", get(tiny_ui::app_picker_close));
//! # let _ = app;
//! ```
//!
//! And in the app's base template, in the navbar's right corner:
//!
//! ```html
//! <div class="navbar-item app-picker">
//!   <button type="button" class="button is-small is-light"
//!           hx-get="/web/app-picker?current=crm"
//!           hx-target="#app-picker-menu" hx-swap="innerHTML">apps</button>
//!   <div id="app-picker-menu"></div>
//! </div>
//! ```

use askama::Template;
use axum::extract::Query;
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;

/// Query params for the picker menu: which app is asking (to mark it
/// as the current one).
#[derive(Deserialize)]
pub struct AppPickerQuery {
    current: Option<String>,
}

struct PickerEntry {
    id: String,
    name: String,
    url: String,
    icon: String,
    current: bool,
}

#[derive(Template)]
#[template(path = "app_picker.html")]
struct AppPickerTemplate {
    apps: Vec<PickerEntry>,
    /// tiny-auth's settings overview (plan settings.md, step 5), when
    /// tiny-auth is up.
    settings_url: Option<String>,
    settings_label: String,
}

/// Render the open app-picker menu. Mount at `/web/app-picker`.
///
/// Only available apps are listed: each registry app's health endpoint
/// is checked (cached per URL for a few seconds, via
/// `tiny_core::availability`), so an app that is down — or simply not
/// deployed — is hidden rather than linking to a dead URL. The current
/// app is always listed and never health-checked (it is serving this
/// request by definition).
pub async fn app_picker(locale: tiny_core::i18n::Locale, Query(query): Query<AppPickerQuery>) -> Response {
    let current = query.current.unwrap_or_default();
    let mut apps = Vec::new();
    let mut settings_url = None;
    for app in tiny_core::config::visible_apps() {
        let is_current = app.id == current;
        if !is_current && !tiny_core::availability::is_available(&app.url).await {
            continue;
        }
        if app.id == "auth" {
            settings_url = Some(format!("{}/settings", app.public_url.trim_end_matches('/')));
        }
        apps.push(PickerEntry {
            current: is_current,
            id: app.id.to_string(),
            name: app.name.to_string(),
            // Browser-facing link: the public URL (may differ from the
            // internal service-to-service URL, e.g. in docker compose).
            url: app.public_url,
            icon: app.icon.to_string(),
        });
    }
    let settings_label = crate::suite_tr(locale).t("suite-settings-heading");
    match (AppPickerTemplate { apps, settings_url, settings_label }).render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, format!("app picker template error: {e}")).into_response(),
    }
}

/// Close the app picker: returns an empty body, which HTMX swaps into
/// `#app-picker-menu`, clearing it. Mount at `/web/app-picker/close`.
pub async fn app_picker_close() -> &'static str {
    ""
}
