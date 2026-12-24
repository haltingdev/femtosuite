//! Org settings (plan settings.md, step 2): the org's display name,
//! default language, time zone and currency, and its logo.
//!
//! Stored only once an admin saves them. Until then they come from the
//! environment, so a fresh instance starts with what the operator set:
//! `TINY_ORG_NAME`, `TINY_DEFAULT_LOCALE`, `TINY_TZ` (or
//! `TINY_INVOICE_TZ`), `TINY_DEFAULT_CURRENCY`. After the first save the
//! environment no longer matters for these four.
//!
//! Changes are logged as `settings.changed` audit events (app `auth`,
//! keys `org.<field>`), like the apps' own settings.
//!
//! tiny-auth's own fallbacks for language, time zone and currency read
//! them through [`tiny_core::org`]: [`publish`] at start and after each
//! save (the other apps poll `GET /api/v1/org` for the same, step 3).

use sqlx::SqlitePool;
use tiny_auth_api::{OrgSettings, OrgSettingsInput, User};

use crate::service::coded;
use crate::{AppError, AppState};

/// The logo as stored.
pub struct Logo {
    pub content_type: String,
    pub data: Vec<u8>,
    pub version: String,
}

/// What a fresh instance starts with, from the environment.
pub fn env_defaults() -> OrgSettings {
    let env = |k: &str| tiny_core::config::get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    OrgSettings {
        display_name: env("TINY_ORG_NAME").unwrap_or_default(),
        default_locale: tiny_core::i18n::env_default_locale().tag().to_string(),
        time_zone: tiny_core::fmt::env_tz().iana_name().unwrap_or("UTC").to_string(),
        default_currency: tiny_core::org::env_default_currency(),
        logo_path: None,
        integrations: Vec::new(),
    }
}

/// The current org settings: saved ones, else the environment's.
pub async fn settings(pool: &SqlitePool) -> Result<OrgSettings, sqlx::Error> {
    let row: Option<(String, String, String, String)> =
        sqlx::query_as("SELECT display_name, default_locale, time_zone, default_currency FROM org_settings WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    let mut s = match row {
        Some((display_name, default_locale, time_zone, default_currency)) => {
            OrgSettings { display_name, default_locale, time_zone, default_currency, logo_path: None, integrations: Vec::new() }
        }
        None => env_defaults(),
    };
    let version: Option<String> = sqlx::query_scalar("SELECT version FROM org_logo WHERE id = 1").fetch_optional(pool).await?;
    s.logo_path = version.map(|v| format!("/api/v1/org/logo?v={v}"));
    let on: Vec<String> = sqlx::query_scalar("SELECT id FROM integrations WHERE enabled = 1").fetch_all(pool).await?;
    // Registry order; ids this release doesn't know are left out.
    s.integrations =
        tiny_core::integrations::INTEGRATIONS.iter().filter(|id| on.iter().any(|o| o == *id)).map(|id| id.to_string()).collect();
    Ok(s)
}

/// Hands the current language, time zone and currency to this
/// process's fallbacks ([`tiny_core::org`]).
pub async fn publish(pool: &SqlitePool, public_url: &str) -> Result<(), sqlx::Error> {
    let s = settings(pool).await?;
    // A full URL, as the other apps set it: the value belongs to the
    // process, and one process may run several apps.
    let logo_url = s.logo_path.as_deref().map(|p| format!("{}{p}", public_url.trim_end_matches('/')));
    tiny_core::org::set(Some(
        tiny_core::org::OrgDefaults::parse(&s.default_locale, &s.time_zone, &s.default_currency)
            .with_brand(&s.display_name, logo_url)
            .with_integrations(s.integrations.clone()),
    ));
    Ok(())
}

/// Saves all four fields (admins only). Returns the new settings.
pub async fn save(state: &AppState, admin: &User, input: &OrgSettingsInput) -> Result<OrgSettings, AppError> {
    require_admin(admin)?;
    input.validate().map_err(crate::i18n::validation_err)?;
    let locale = tiny_core::i18n::Locale::supported(input.default_locale.trim())
        .ok_or_else(|| coded("locale-invalid", &[("value", input.default_locale.trim().to_string())]))?;
    let zone = input.time_zone.trim();
    if tiny_core::fmt::parse_time_zone(zone).is_none() {
        return Err(coded("time-zone-invalid", &[("value", zone.to_string())]));
    }
    let new = OrgSettings {
        display_name: input.display_name.trim().to_string(),
        default_locale: locale.tag().to_string(),
        time_zone: zone.to_string(),
        default_currency: input.default_currency.trim().to_string(),
        logo_path: None,
        integrations: Vec::new(),
    };
    let old = settings(&state.pool).await?;
    sqlx::query(
        "INSERT INTO org_settings (id, display_name, default_locale, time_zone, default_currency) VALUES (1, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET display_name = excluded.display_name, default_locale = excluded.default_locale,
           time_zone = excluded.time_zone, default_currency = excluded.default_currency,
           updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    )
    .bind(&new.display_name)
    .bind(&new.default_locale)
    .bind(&new.time_zone)
    .bind(&new.default_currency)
    .execute(&state.pool)
    .await?;
    for (key, before, after) in [
        ("org.display_name", &old.display_name, &new.display_name),
        ("org.default_locale", &old.default_locale, &new.default_locale),
        ("org.time_zone", &old.time_zone, &new.time_zone),
        ("org.default_currency", &old.default_currency, &new.default_currency),
    ] {
        if before != after {
            tracing::info!(target: "audit", log = "audit", event = "settings.changed", app = "auth", key, old = %before, new = %after, by = %admin.email);
        }
    }
    publish(&state.pool, &state.config.public_url).await?;
    Ok(settings(&state.pool).await?)
}

/// Switches an integration on or off (admins only, plan
/// integrations.md). What people entered for it stays stored.
pub async fn set_integration(state: &AppState, admin: &User, id: &str, enabled: bool) -> Result<OrgSettings, AppError> {
    require_admin(admin)?;
    if !tiny_core::integrations::is_integration(id) {
        return Err(AppError::NotFound("integration not found".to_string()));
    }
    let was = settings(&state.pool).await?.integrations.iter().any(|i| i == id);
    if was != enabled {
        sqlx::query(
            "INSERT INTO integrations (id, enabled) VALUES (?, ?)
             ON CONFLICT(id) DO UPDATE SET enabled = excluded.enabled, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
        )
        .bind(id)
        .bind(enabled)
        .execute(&state.pool)
        .await?;
        tracing::info!(target: "audit", log = "audit", event = "settings.changed", app = "auth", key = %format!("integrations.{id}"), old = was, new = enabled, by = %admin.email);
        publish(&state.pool, &state.config.public_url).await?;
    }
    Ok(settings(&state.pool).await?)
}

pub async fn logo(pool: &SqlitePool) -> Result<Option<Logo>, sqlx::Error> {
    let row: Option<(String, Vec<u8>, String)> =
        sqlx::query_as("SELECT content_type, data, version FROM org_logo WHERE id = 1").fetch_optional(pool).await?;
    Ok(row.map(|(content_type, data, version)| Logo { content_type, data, version }))
}

/// Replaces the logo after [`tiny_auth_api::check_logo`] (admins only).
pub async fn set_logo(state: &AppState, admin: &User, bytes: &[u8]) -> Result<OrgSettings, AppError> {
    require_admin(admin)?;
    let content_type = tiny_auth_api::check_logo(bytes).map_err(crate::i18n::validation_err)?;
    let version: String = crate::tokens::sha256_bytes_hex(bytes).chars().take(16).collect();
    sqlx::query(
        "INSERT INTO org_logo (id, content_type, data, version) VALUES (1, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET content_type = excluded.content_type, data = excluded.data,
           version = excluded.version, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')",
    )
    .bind(content_type)
    .bind(bytes)
    .bind(&version)
    .execute(&state.pool)
    .await?;
    tracing::info!(target: "audit", log = "audit", event = "settings.changed", app = "auth", key = "org.logo", new = %format!("{content_type}, {} bytes", bytes.len()), by = %admin.email);
    publish(&state.pool, &state.config.public_url).await?;
    Ok(settings(&state.pool).await?)
}

pub async fn remove_logo(state: &AppState, admin: &User) -> Result<OrgSettings, AppError> {
    require_admin(admin)?;
    let gone = sqlx::query("DELETE FROM org_logo WHERE id = 1").execute(&state.pool).await?.rows_affected();
    if gone > 0 {
        tracing::info!(target: "audit", log = "audit", event = "settings.changed", app = "auth", key = "org.logo", new = "none", by = %admin.email);
    }
    publish(&state.pool, &state.config.public_url).await?;
    Ok(settings(&state.pool).await?)
}

fn require_admin(user: &User) -> Result<(), AppError> {
    if user.is_admin() {
        Ok(())
    } else {
        Err(AppError::Forbidden("admin role required".to_string()))
    }
}
