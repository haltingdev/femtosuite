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

use sqlx::{SqliteConnection, SqlitePool};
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
        switched_off: Vec::new(),
    }
}

/// The current org settings: saved ones, else the environment's.
pub async fn settings(pool: &SqlitePool) -> Result<OrgSettings, sqlx::Error> {
    let row: Option<(String, String, String, String)> =
        sqlx::query_as("SELECT display_name, default_locale, time_zone, default_currency FROM org_settings WHERE id = 1")
            .fetch_optional(pool)
            .await?;
    let mut s = match row {
        Some((display_name, default_locale, time_zone, default_currency)) => OrgSettings {
            display_name,
            default_locale,
            time_zone,
            default_currency,
            logo_path: None,
            integrations: Vec::new(),
            switched_off: Vec::new(),
        },
        None => env_defaults(),
    };
    let version: Option<String> = sqlx::query_scalar("SELECT version FROM org_logo WHERE id = 1").fetch_optional(pool).await?;
    s.logo_path = version.map(|v| format!("/api/v1/org/logo?v={v}"));
    let on: Vec<String> = sqlx::query_scalar("SELECT id FROM integrations WHERE enabled = 1").fetch_all(pool).await?;
    // Registry order; ids this release doesn't know are left out.
    s.integrations =
        tiny_core::integrations::INTEGRATIONS.iter().filter(|id| on.iter().any(|o| o == *id)).map(|id| id.to_string()).collect();
    s.switched_off = switched_off(&mut *pool.acquire().await?).await?;
    Ok(s)
}

/// The apps and areas that are switched off, in registry order; ids this release
/// doesn't know are left out.
async fn switched_off(conn: &mut SqliteConnection) -> Result<Vec<String>, sqlx::Error> {
    let off: Vec<String> = sqlx::query_scalar("SELECT id FROM switched_off").fetch_all(conn).await?;
    Ok(tiny_core::features::switches().map(str::to_string).filter(|id| off.contains(id)).collect())
}

/// What a fresh instance leaves out, from `TINY_SWITCHED_OFF`, such as
/// `wiki,books,crm.deals` (ADR 97). Only while there is no account, so that
/// it never undoes what an admin decided; apps that can't work without one
/// of these go along. To be called before the first admin is created.
pub async fn first_start(pool: &SqlitePool) -> Result<(), AppError> {
    let wanted = tiny_core::config::get("TINY_SWITCHED_OFF").unwrap_or_default();
    leave_out(pool, &wanted).await
}

async fn leave_out(pool: &SqlitePool, wanted: &str) -> Result<(), AppError> {
    if crate::db::count_users(pool).await? > 0 {
        return Ok(());
    }
    for id in wanted.split(',').map(str::trim).filter(|id| !id.is_empty()) {
        let Some(id) = tiny_core::features::switches().find(|f| *f == id) else {
            tracing::warn!("TINY_SWITCHED_OFF names {id:?}, which is no app or area that can be switched off");
            continue;
        };
        let along = tiny_core::features::dependents_of(id, &[]);
        if !along.is_empty() {
            tracing::info!("without {id} these can't work and are switched off as well: {}", along.join(", "));
        }
        for id in std::iter::once(id).chain(along) {
            sqlx::query("INSERT INTO switched_off (id, off_by) VALUES (?1, 'TINY_SWITCHED_OFF') ON CONFLICT(id) DO NOTHING")
                .bind(id)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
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
            .with_integrations(s.integrations.clone())
            .with_switched_off(s.switched_off.clone()),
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
        switched_off: Vec::new(),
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

/// The apps that have to change with this one (none with an area): what it needs when it is
/// switched on, what needs it when it is switched off.
pub fn related(id: &str, enabled: bool, off: &[String]) -> Vec<&'static str> {
    if enabled {
        tiny_core::features::missing_for(id, off)
    } else {
        tiny_core::features::dependents_of(id, off)
    }
}

/// The apps' names for a sentence ("Orders, Books").
pub fn app_names(ids: &[&str]) -> String {
    let name = |id: &str| tiny_core::config::SUITE_APPS.iter().find(|(a, ..)| *a == id).map(|(_, name, ..)| *name);
    ids.iter().filter_map(|id| name(id)).collect::<Vec<_>>().join(", ")
}

/// Switches an app or an area on or off (admins only, ADR 97); its data
/// stays. An area keeps its own switch while its app is off.
/// `along`: the related apps the admin agreed to change with it. When
/// others would have to change as well, nothing does (409).
pub async fn set_feature(state: &AppState, admin: &User, id: &str, enabled: bool, along: Along<'_>) -> Result<OrgSettings, AppError> {
    require_admin(admin)?;
    let Some(id) = tiny_core::features::switches().find(|f| *f == id) else {
        return Err(AppError::NotFound("app not found, or it can't be switched off".to_string()));
    };
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let off = switched_off(&mut tx).await?;
    let related = related(id, enabled, &off);
    if !related.iter().all(|r| along.covers(r)) {
        let args = vec![("apps".to_string(), app_names(&related))];
        let code = if enabled { "app-needs-others" } else { "app-needed-by-others" };
        let message = crate::i18n::tr_en().t_code(code, &args);
        return Err(AppError::conflict_coded(code, args, message));
    }
    let mut changed = Vec::new();
    for app in std::iter::once(id).chain(related) {
        let query = if enabled {
            sqlx::query("DELETE FROM switched_off WHERE id = ?1").bind(app)
        } else {
            sqlx::query("INSERT INTO switched_off (id, off_by) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING").bind(app).bind(&admin.email)
        };
        if query.execute(&mut *tx).await?.rows_affected() > 0 {
            changed.push(app);
        }
    }
    tx.commit().await?;
    for app in changed {
        tracing::info!(target: "audit", log = "audit", event = "settings.changed", app = "auth", key = %format!("features.{app}"), old = !enabled, new = enabled, by = %admin.email);
    }
    publish(&state.pool, &state.config.public_url).await?;
    Ok(settings(&state.pool).await?)
}

/// Which related apps may change along.
#[derive(Clone, Copy)]
pub enum Along<'a> {
    /// Whatever has to.
    All,
    These(&'a [&'a str]),
}

impl Along<'_> {
    fn covers(&self, id: &str) -> bool {
        match self {
            Along::All => true,
            Along::These(ids) => ids.contains(&id),
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_new_org_starts_with_a_selection() {
        let path = std::env::temp_dir().join(format!("tiny-auth-first-start-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let pool = tiny_core::db::init_pool(&format!("sqlite:{}", path.display()), crate::migrator()).await.unwrap();
        leave_out(&pool, "").await.unwrap();
        assert!(settings(&pool).await.unwrap().switched_off.is_empty(), "everything is on without a selection");

        // Orders can't work without the CRM; what nobody knows is skipped.
        leave_out(&pool, " wiki, crm ,pigeons,,auth,time.pay").await.unwrap();
        assert_eq!(settings(&pool).await.unwrap().switched_off, ["crm", "orders", "wiki", "time.pay"]);

        // From the first account on it is the admins' choice.
        sqlx::query("DELETE FROM switched_off").execute(&pool).await.unwrap();
        crate::db::create_user(&pool, "admin@x.test", "Admin", "admin").await.unwrap();
        leave_out(&pool, "wiki").await.unwrap();
        assert!(settings(&pool).await.unwrap().switched_off.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
