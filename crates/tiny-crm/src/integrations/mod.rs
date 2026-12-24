//! The suite integrations this app runs, as modules compiled into it
//! (ADR 58, plan integrations.md). The rest of the app only knows
//! [`Integrations`]; what belongs to one tool stays in its folder.
//!
//! To add one:
//! 1. its id in `tiny_core::integrations` (`INTEGRATIONS`, `SETUP_PAGES`)
//!    and its name and description in tiny-auth's messages;
//! 2. a folder here with a type that implements [`Integration`];
//! 3. a line in [`Integrations::from_env`].
//!
//! Its tables are ordinary migrations of the app, its texts are in the
//! app's messages. An integration without a setup page of its own, like
//! the meeting links, needs no module.

pub mod brevo;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use sqlx::SqlitePool;

use crate::mail::MailSettings;
use crate::AppState;
use tiny_core::integrations::{enabled, setup_path, SetupState};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How the setup stands, apart from the switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Not set up completely.
    Incomplete,
    Working,
    /// Something only a person can solve.
    NeedsAttention,
}

/// One integration. Its value holds its own configuration.
pub trait Integration: Send + Sync {
    /// The id in `tiny_core::integrations`.
    fn id(&self) -> &'static str;

    /// Message keys of its name and one line of explanation, for the
    /// link on the settings page.
    fn link_keys(&self) -> (&'static str, &'static str);

    /// Its pages, at and below its path in `SETUP_PAGES`. They are always
    /// mounted, so they check the switch and the capability themselves.
    fn routes(&self) -> Router<AppState>;

    fn health<'a>(&'a self, pool: &'a SqlitePool) -> BoxFuture<'a, Result<Health, sqlx::Error>>;

    /// What has to be right before the app may start; the message ends it.
    fn startup_check<'a>(&'a self, _pool: &'a SqlitePool) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    /// Start its background job. It has to do nothing while the
    /// integration is off, and be safe when two processes run it.
    fn spawn_worker(&self, _pool: SqlitePool) {}
}

/// A link on the settings page.
pub struct SettingsLink {
    pub path: &'static str,
    pub name_key: &'static str,
    pub help_key: &'static str,
}

#[derive(Clone)]
pub struct Integrations(Arc<[Arc<dyn Integration>]>);

impl Integrations {
    pub fn new(modules: Vec<Arc<dyn Integration>>) -> Self {
        Self(modules.into())
    }

    /// All of them, configured from the environment. `mail` has what they
    /// share with the mailboxes: the secret key and dev mode.
    pub fn from_env(mail: &MailSettings) -> Self {
        Self::new(vec![Arc::new(brevo::Brevo::from_env(mail))])
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Integration> {
        self.0.iter().map(|i| &**i)
    }

    pub fn routes(&self) -> Router<AppState> {
        self.iter().fold(Router::new(), |r, i| r.merge(i.routes()))
    }

    pub async fn startup_checks(&self, pool: &SqlitePool) -> Result<(), String> {
        for i in self.iter() {
            i.startup_check(pool).await?;
        }
        Ok(())
    }

    pub fn spawn_workers(&self, pool: &SqlitePool) {
        for i in self.iter() {
            i.spawn_worker(pool.clone());
        }
    }

    /// Links to the setup of those that are switched on.
    pub fn settings_links(&self) -> Vec<SettingsLink> {
        self.iter()
            .filter(|i| enabled(i.id()))
            .filter_map(|i| {
                let (name_key, help_key) = i.link_keys();
                Some(SettingsLink { path: setup_path(i.id())?, name_key, help_key })
            })
            .collect()
    }

    /// How `id` stands, for tiny-auth's overview. `None`: not one of ours.
    pub async fn state(&self, id: &str, pool: &SqlitePool) -> Result<Option<SetupState>, sqlx::Error> {
        let Some(i) = self.iter().find(|i| i.id() == id) else { return Ok(None) };
        let state = if !enabled(id) {
            SetupState::OFF
        } else {
            match i.health(pool).await? {
                Health::Incomplete => SetupState::SETUP,
                Health::Working => SetupState::ON,
                Health::NeedsAttention => SetupState::ATTENTION,
            }
        };
        Ok(Some(SetupState { state: state.to_string() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_core::i18n::ftl_keys;
    use tiny_core::integrations::SETUP_PAGES;

    /// The shared registry and the modules here have to name the same
    /// integrations, or the overview links to nothing.
    #[tokio::test]
    async fn every_setup_page_in_this_app_has_its_module() {
        let all = Integrations::from_env(&MailSettings::for_tests("unused"));
        let mut here: Vec<_> = all.iter().map(|i| i.id()).collect();
        let mut registered: Vec<_> = SETUP_PAGES.iter().filter(|(_, app, _)| *app == "crm").map(|(id, ..)| *id).collect();
        here.sort_unstable();
        registered.sort_unstable();
        assert_eq!(here, registered);
        for i in all.iter() {
            assert!(setup_path(i.id()).unwrap().starts_with("/settings/"), "{}", i.id());
            // The pages are there: merging a route at the same path panics.
            let path = setup_path(i.id()).unwrap();
            let clash = || i.routes().route(path, axum::routing::get(|| async {}));
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(clash)).is_err(), "{path} isn't served");
            let (name, help) = i.link_keys();
            for ftl in [crate::i18n::CRM_FTL_EN, include_str!("../../locales/de/crm.ftl")] {
                let keys = ftl_keys(ftl);
                for key in [name, help] {
                    assert!(keys.contains(key), "{key}");
                }
            }
        }
    }
}
