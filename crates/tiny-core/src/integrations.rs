//! The suite's optional integrations with outside tools (plan
//! integrations.md). Every one is off until an admin switches it on
//! under tiny-auth's `/admin/integrations`. Apps learn which are on
//! with the org settings ([`crate::org`], at most 60 s later).

/// Each person's own Zoom, Teams or Google Meet link, used by the call
/// button on contacts.
pub const MEETING_LINKS: &str = "meeting_links";

/// Newsletters: contacts who agreed to marketing go to a Brevo list.
/// Set up in tiny-crm.
pub const BREVO: &str = "brevo";

/// When people are busy in their calendar at Google or at Microsoft, for
/// their calendar here. Set up in tiny-calendar.
pub const GOOGLE_CALENDAR: &str = "google_calendar";
pub const MICROSOFT_CALENDAR: &str = "microsoft_calendar";

/// Photos and PDFs of receipts are read by a provider's model, with the org's own
/// key. Set up in tiny-books.
pub const RECEIPT_READING: &str = "receipt_reading";

/// Every integration, in the order the overview lists them. Its texts
/// are `integration-name-<id>` and `integration-about-<id>` in
/// tiny-auth's messages.
pub const INTEGRATIONS: &[&str] = &[MEETING_LINKS, BREVO, GOOGLE_CALENDAR, MICROSOFT_CALENDAR, RECEIPT_READING];

/// Where an integration that needs more than the switch is set up:
/// `(integration id, app id, path)`. The overview links it once the
/// integration is on.
pub const SETUP_PAGES: &[(&str, &str, &str)] = &[
    (BREVO, "crm", "/settings/brevo"),
    (GOOGLE_CALENDAR, "calendar", "/settings/google"),
    (MICROSOFT_CALENDAR, "calendar", "/settings/microsoft"),
    (RECEIPT_READING, "books", "/settings/reading"),
];

/// Whether `id` is a known integration.
pub fn is_integration(id: &str) -> bool {
    INTEGRATIONS.contains(&id)
}

/// Whether the org uses the integration. Off while nothing is known
/// (tiny-auth unreachable since start, auth off in development).
pub fn enabled(id: &str) -> bool {
    crate::org::get().is_some_and(|o| o.integrations.iter().any(|i| i == id))
}

/// The path of an integration's setup page in its app, if it has one.
pub fn setup_path(id: &str) -> Option<&'static str> {
    SETUP_PAGES.iter().find(|(i, ..)| *i == id).map(|(.., path)| *path)
}

/// The browser link to an integration's setup page, if it has one.
pub fn setup_url(id: &str) -> Option<String> {
    let (_, app, path) = SETUP_PAGES.iter().find(|(i, ..)| *i == id)?;
    let app = crate::config::suite_apps().into_iter().find(|a| a.id == *app)?;
    Some(format!("{}{path}", app.public_url))
}

/// How an integration with a setup page stands. Its app answers this at
/// `GET /api/v1/integrations/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SetupState {
    pub state: String,
}

impl SetupState {
    pub const OFF: &'static str = "off";
    /// Switched on, but its setup isn't finished.
    pub const SETUP: &'static str = "setup";
    pub const ON: &'static str = "on";
    /// Something only a person can solve.
    pub const ATTENTION: &'static str = "attention";
}

/// Ask the app that runs the integration how it stands, with the stack
/// secret. `None` when there is no setup page or no usable answer.
pub async fn setup_state(id: &str, stack_secret: &str) -> Option<String> {
    let (_, app, _) = SETUP_PAGES.iter().find(|(i, ..)| *i == id)?;
    let app = crate::config::suite_apps().into_iter().find(|a| a.id == *app)?;
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(2)).build().ok()?;
    let answer = client.get(format!("{}/api/v1/integrations/{id}", app.url)).bearer_auth(stack_secret).send().await.ok()?;
    let answer: SetupState = answer.error_for_status().ok()?.json().await.ok()?;
    Some(answer.state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_pages_name_known_integrations_and_apps() {
        for (id, ..) in SETUP_PAGES {
            assert!(is_integration(id), "{id}");
            assert!(setup_url(id).is_some(), "{id}: unknown app");
        }
        assert_eq!(setup_url(MEETING_LINKS), None);
    }
}
