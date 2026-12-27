//! Someone who isn't there to ask: whom a reminder goes to, or whose
//! subscription a program fetches, or for whom a phone asks. What they may read is decided anew each
//! time, with their present role and groups.

use jiff::tz::TimeZone;
use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::{parse_time_zone, tz};
use tiny_core::http::ApiError;
use tiny_core::i18n::{default_locale, Locale, Tr};

use crate::access::Reader;
use crate::i18n::tr_for;
use crate::AppState;

pub struct Person {
    pub id: i64,
    pub name: String,
    pub caller: Caller,
    pub reader: Reader,
    pub zone: TimeZone,
    pub tr: Tr,
}

impl Person {
    /// `None` when the account is gone.
    pub async fn ask(state: &AppState, id: i64) -> AppResult<Option<Person>> {
        if id == 0 && !state.auth.is_enabled() {
            // Development without sign-in.
            let caller = Caller::AuthDisabled;
            let reader = Reader::new(&state.pool, Some(&caller)).await?;
            return Ok(Some(Person { id, name: String::new(), caller, reader, zone: tz(), tr: tr_for(default_locale()) }));
        }
        let user = match state.auth.user(id).await {
            Ok(Some(user)) => user,
            Ok(None) => return Err(AppError::Unavailable("there is no tiny-auth to ask".into())),
            // A 404 without these words comes from a tiny-auth that is too
            // old to have the call.
            Err(ApiError::Status { status: 404, body }) if body.contains("user not found") => return Ok(None),
            Err(e) => return Err(AppError::Unavailable(format!("asking tiny-auth for a person failed: {e}"))),
        };
        Self::of(state, user).await.map(Some)
    }

    /// Someone tiny-auth has just told us about.
    pub async fn of(state: &AppState, user: tiny_auth_client::api::User) -> AppResult<Person> {
        let id = user.id;
        let zone = user.time_zone.as_deref().and_then(parse_time_zone).unwrap_or_else(tz);
        let locale = user.locale.as_deref().and_then(Locale::supported).unwrap_or_else(default_locale);
        let name = user.name.trim().to_string();
        let caller = Caller::User(user);
        let reader = Reader::new(&state.pool, Some(&caller)).await?;
        Ok(Person { id, name, caller, reader, zone, tr: tr_for(locale) })
    }
}
