//! Who sees which receipts (ADR 85): whoever holds
//! `books.receipts.manage` all of them, every other member the ones they
//! handed in. Other apps see none.
//!
//! Guests in the group chosen in the settings are the tax adviser
//! (ADR 88): they read checked receipts and their files, and nothing
//! else. [`guests_mw`] turns every other guest away, and a handler lets
//! the adviser in only by asking for a [`Reader`]; a [`Person`] taken from
//! a request is always a member.
//!
//! Every read of a receipt takes a [`Person`], so a query without the
//! rule doesn't exist.

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tiny_auth_client::{require_capability, Caller};
use tiny_core::error::{AppError, AppResult};
use tiny_core::settings::Settings;

use crate::AppState;

/// The setting that holds the tax adviser's group; 0: nobody.
pub const ADVISER_GROUP: &str = "adviser_group";

/// Who is signed in, and what they may see.
#[derive(Debug, Clone)]
pub struct Person {
    /// `None` in dev mode without sign-in, which manages everything.
    pub id: Option<i64>,
    /// For the history and the audit log.
    pub label: String,
    /// Sees and checks everyone's receipts.
    pub manages: bool,
    /// May put a receipt on an invoice in tiny-orders (ADR 102).
    pub bills: bool,
    /// The tax adviser: a guest who reads checked receipts.
    pub adviser: bool,
    /// Their session token: other apps are asked as them.
    pub token: Option<String>,
}

impl Person {
    pub fn new(caller: Option<&Caller>, headers: &HeaderMap) -> AppResult<Person> {
        let (id, caller) = match caller {
            None | Some(Caller::Public) => return Err(AppError::Unauthorized("authentication required".into())),
            // Receipts hold rent, insurance and private mistakes: an app
            // that needs one asks as a person.
            Some(Caller::Stack) => return Err(AppError::Forbidden("receipts are read as a person, not with the stack secret".into())),
            Some(c) if c.is_guest() => return Err(AppError::Forbidden("guests can't see receipts".into())),
            Some(c @ Caller::User(u)) => (Some(u.id), c),
            Some(c @ Caller::AuthDisabled) => (None, c),
        };
        // The order of the auth middleware (bearer, then cookie).
        let token = tiny_core::web::bearer_token(headers)
            .or_else(|| tiny_core::web::cookie_value(headers, tiny_core::web::SESSION_COOKIE))
            .filter(|_| id.is_some());
        let (label, caller) = (caller.label(), Some(caller));
        // Spelled out: a test in tiny-core looks for the capabilities in use.
        let manages = require_capability(caller, "books.receipts.manage").is_ok();
        let bills = require_capability(caller, "orders.invoices.issue").is_ok();
        Ok(Person { id, label, manages, bills, adviser: false, token })
    }

    /// Whoever sent a receipt by mail (ADR 104). The app stores it itself,
    /// so it has no owner among the members, and only those who manage
    /// receipts see it.
    pub(crate) fn by_mail(sender: String, stack_secret: Option<String>) -> Person {
        Person { id: None, label: sender, manages: true, bills: false, adviser: false, token: stack_secret }
    }

    /// The person, or the tax adviser.
    async fn reading(state: &AppState, caller: Option<&Caller>, headers: &HeaderMap) -> AppResult<Person> {
        if let Some(c @ Caller::User(u)) = caller {
            if c.is_guest() && is_adviser(state, c).await? {
                return Ok(Person { id: Some(u.id), label: c.label(), manages: false, bills: false, adviser: true, token: None });
            }
        }
        Person::new(caller, headers)
    }

    /// Whether they may download what was handed over.
    pub fn require_handovers(&self) -> AppResult<()> {
        if self.adviser {
            Ok(())
        } else {
            self.require_manage()
        }
    }

    pub fn require_manage(&self) -> AppResult<()> {
        if self.manages {
            Ok(())
        } else {
            Err(AppError::Forbidden("this needs the capability books.receipts.manage".into()))
        }
    }

    /// An SQL condition on the receipts table named `table`. Only our own
    /// literals and an integer go into it.
    pub fn sql(&self, table: &'static str) -> String {
        if self.adviser {
            return format!("({table}.state = 'checked' AND {table}.file_id IS NOT NULL)");
        }
        match (self.manages, self.id) {
            (true, _) => "1".into(),
            (false, Some(id)) => format!("{table}.uploaded_by_id = {id}"),
            (false, None) => "0".into(),
        }
    }
}

impl<S: Sync> FromRequestParts<S> for Person {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Person::new(Caller::from_parts(parts), &parts.headers)
    }
}

/// Extracts a [`Person`] who may also be the tax adviser. For handlers
/// that only read, and only through [`Person::sql`].
pub struct Reader(pub Person);

impl FromRequestParts<AppState> for Reader {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        Person::reading(state, Caller::from_parts(parts), &parts.headers).await.map(Reader)
    }
}

async fn is_adviser(state: &AppState, caller: &Caller) -> AppResult<bool> {
    let group = Settings::load(&state.pool).await?.number(ADVISER_GROUP, 0);
    Ok(group > 0 && caller.groups().contains(&group))
}

/// Turns away guests who aren't the tax adviser, as every app that is
/// closed to guests does.
pub async fn guests_mw(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let guest = req.extensions().get::<Caller>().filter(|c| c.is_guest()).cloned();
    if let Some(caller) = guest {
        match is_adviser(&state, &caller).await {
            Ok(true) => {}
            Ok(false) => return tiny_auth_client::refuse_guest(req.uri().path(), &state.auth),
            Err(e) => return e.into_response(),
        }
    }
    next.run(req).await
}
