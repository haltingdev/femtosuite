//! Passwords for the programs on a person's own devices (ADR 83).
//!
//! 1. An app asks for a program that wants in ([`start`]) and gets a token
//!    for the page and one to poll with.
//! 2. The person opens the page, signed in, and approves ([`approve`]).
//! 3. The program fetches its password once ([`redeem`]). It is made
//!    then, so the plain password is never stored.
//! 4. The app checks the password with every use ([`check`]).
//!
//! Calendar programs can't open a page (ADR 92). For them the person gets
//! a password to type ([`add`]) instead of steps 1 to 3.

use sqlx::{FromRow, SqlitePool};
use tiny_auth_api::{
    clean_device_name, typed_password_key, Device, DeviceAdded, DeviceCheck, DeviceGrant, DeviceRequest, DeviceRequestInput, NewDevice,
    User, DEVICE_PURPOSES, MAX_DEVICES, TYPED_DEVICE_PURPOSES, TYPED_PASSWORD_ALPHABET, TYPED_PASSWORD_LEN,
};

use crate::service::{coded, MAX_THROTTLED_CLIENTS};
use crate::tokens::{random_token, sha256_hex};
use crate::{db, AppError, AppState};

/// How long a request waits for the person, in minutes.
pub const REQUEST_MINUTES: i64 = 20;
/// Requests per client address within [`WINDOW`].
pub const MAX_REQUESTS_PER_CLIENT: i64 = 20;
/// Wrong passwords per client address within [`WINDOW`]. More are
/// answered with 429. A right one always works, so a device that was
/// removed and keeps asking can't lock out the others behind the same
/// address.
pub const MAX_WRONG_PER_CLIENT: i64 = 60;
const WINDOW: &str = crate::service::LINK_REQUEST_WINDOW;

/// Too many attempts from one client; the API answers 429.
pub const THROTTLED: &str = "device-throttled";
/// The request is unknown, expired, or was answered before.
pub const REQUEST_GONE: &str = "device-request-gone";

/// A request as the approval page shows it.
#[derive(Debug, Clone, FromRow)]
pub struct Waiting {
    pub purpose: String,
    pub name: String,
}

/// Count an attempt against a client, apart from other limits.
async fn allowed(pool: &SqlitePool, kind: &str, client: &str, max: i64) -> Result<bool, AppError> {
    let key = |client: &str| format!("{kind}:{client}");
    Ok(db::count_link_request(pool, &key(client), WINDOW, max, MAX_THROTTLED_CLIENTS, &key("overflow")).await?)
}

/// A program asks to be let in.
pub async fn start(state: &AppState, input: &DeviceRequestInput) -> Result<DeviceRequest, AppError> {
    if !DEVICE_PURPOSES.contains(&input.purpose.as_str()) {
        return Err(AppError::bad_request("unknown purpose"));
    }
    if !allowed(&state.pool, "device-request", &input.client, MAX_REQUESTS_PER_CLIENT).await? {
        tracing::warn!(target: "audit", log = "audit", event = "device_request.throttled", client = %input.client);
        return Err(coded(THROTTLED, &[]));
    }
    let name = match clean_device_name(&input.name) {
        name if name.is_empty() => "?".to_string(),
        name => name,
    };
    let (page_token, poll_token) = (random_token(), random_token());
    sqlx::query("DELETE FROM device_requests WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now')").execute(&state.pool).await?;
    sqlx::query(
        "INSERT INTO device_requests (page_token_hash, poll_token_hash, purpose, name, expires_at)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ','now', ?5))",
    )
    .bind(sha256_hex(&page_token))
    .bind(sha256_hex(&poll_token))
    .bind(&input.purpose)
    .bind(&name)
    .bind(format!("+{REQUEST_MINUTES} minutes"))
    .execute(&state.pool)
    .await?;
    Ok(DeviceRequest { page_token, poll_token })
}

/// The request behind a page token, while it waits.
pub async fn waiting(pool: &SqlitePool, page_token: &str) -> Result<Option<Waiting>, AppError> {
    Ok(sqlx::query_as(
        "SELECT purpose, name FROM device_requests
         WHERE page_token_hash = ?1 AND approved_by IS NULL AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(sha256_hex(page_token))
    .fetch_optional(pool)
    .await?)
}

/// The signed-in person lets the program in, under the name they chose.
pub async fn approve(state: &AppState, user: &User, page_token: &str, name: &str) -> Result<(), AppError> {
    // What a program asks for by itself is for members (plan files-sync.md, S8).
    if user.is_guest() {
        return Err(coded("device-not-for-guests", &[]));
    }
    let name = clean_device_name(name);
    if name.is_empty() {
        return Err(coded("device-name-required", &[]));
    }
    let done = sqlx::query(
        "UPDATE device_requests SET approved_by = ?1, name = ?2
         WHERE page_token_hash = ?3 AND approved_by IS NULL AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(user.id)
    .bind(&name)
    .bind(sha256_hex(page_token))
    .execute(&state.pool)
    .await?;
    if done.rows_affected() == 0 {
        return Err(coded(REQUEST_GONE, &[]));
    }
    tracing::info!(target: "audit", log = "audit", event = "device_request.approved", device = %name, by = %user.email);
    Ok(())
}

/// The person turns the program away.
pub async fn deny(state: &AppState, user: &User, page_token: &str) -> Result<(), AppError> {
    let done = sqlx::query("DELETE FROM device_requests WHERE page_token_hash = ?1 AND approved_by IS NULL")
        .bind(sha256_hex(page_token))
        .execute(&state.pool)
        .await?;
    if done.rows_affected() > 0 {
        tracing::info!(target: "audit", log = "audit", event = "device_request.denied", by = %user.email);
    }
    Ok(())
}

/// The program asks for its password: `None` until somebody approved,
/// and after it was given out.
pub async fn redeem(state: &AppState, poll_token: &str) -> Result<Option<DeviceGrant>, AppError> {
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let granted: Option<(i64, String, String)> = sqlx::query_as(
        "DELETE FROM device_requests
         WHERE poll_token_hash = ?1 AND approved_by IS NOT NULL AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')
         RETURNING approved_by, purpose, name",
    )
    .bind(sha256_hex(poll_token))
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user_id, purpose, name)) = granted else {
        return Ok(None);
    };
    let password = random_token();
    let email: String = sqlx::query_scalar("SELECT email FROM users WHERE id = ?1").bind(user_id).fetch_one(&mut *tx).await?;
    let id: i64 =
        sqlx::query_scalar("INSERT INTO device_passwords (user_id, purpose, name, password_hash) VALUES (?1, ?2, ?3, ?4) RETURNING id")
            .bind(user_id)
            .bind(&purpose)
            .bind(&name)
            .bind(sha256_hex(&password))
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "device.added", device_id = id, device = %name, purpose, user = %email);
    Ok(Some(DeviceGrant { email, password }))
}

/// `xxxx-xxxx-xxxx-xxxx-xxxx`, to be read off one screen and typed on
/// another.
fn typed_password() -> String {
    let hex = random_token();
    let mut out = String::new();
    for i in 0..TYPED_PASSWORD_LEN {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        // Five bits of a random byte: every character is equally likely.
        let byte = hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).expect("a token is 64 hex digits");
        out.push(TYPED_PASSWORD_ALPHABET[usize::from(byte & 31)] as char);
    }
    out
}

/// The person adds a device and gets its password, shown this once.
pub async fn add(state: &AppState, user: &User, input: &NewDevice) -> Result<DeviceAdded, AppError> {
    if !TYPED_DEVICE_PURPOSES.contains(&input.purpose.as_str()) {
        return Err(AppError::bad_request("unknown purpose"));
    }
    let name = clean_device_name(&input.name);
    if name.is_empty() {
        return Err(coded("device-name-required", &[]));
    }
    let password = typed_password();
    let key = typed_password_key(&password).expect("our own format");
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let there: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM device_passwords WHERE user_id = ?1").bind(user.id).fetch_one(&mut *tx).await?;
    if there >= MAX_DEVICES {
        return Err(coded("devices-too-many", &[("max", MAX_DEVICES.to_string())]));
    }
    let device: Device = sqlx::query_as(
        "INSERT INTO device_passwords (user_id, purpose, name, password_hash) VALUES (?1, ?2, ?3, ?4)
         RETURNING id, purpose, name, created_at, last_used_at",
    )
    .bind(user.id)
    .bind(&input.purpose)
    .bind(&name)
    .bind(sha256_hex(&key))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "device.added", device_id = device.id, device = %name, purpose = %input.purpose, user = %user.email);
    Ok(DeviceAdded { device, password })
}

/// Whose password is this? `None` when it is good for nothing, or for
/// another purpose.
pub async fn check(state: &AppState, purpose: &str, password: &str, client: &str) -> Result<Option<DeviceCheck>, AppError> {
    let typed = typed_password_key(password);
    let password = typed.as_deref().unwrap_or(password);
    let found: Option<(i64, String, i64)> =
        sqlx::query_as("SELECT id, name, user_id FROM device_passwords WHERE password_hash = ?1 AND purpose = ?2")
            .bind(sha256_hex(password))
            .bind(purpose)
            .fetch_optional(&state.pool)
            .await?;
    let Some((device_id, device_name, user_id)) = found else {
        if !allowed(&state.pool, "device-password", client, MAX_WRONG_PER_CLIENT).await? {
            tracing::warn!(target: "audit", log = "audit", event = "device_password.throttled", client);
            return Err(coded(THROTTLED, &[]));
        }
        return Ok(None);
    };
    // For the list only, so a few minutes' precision saves a write per call.
    sqlx::query(
        "UPDATE device_passwords SET last_used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?1 AND (last_used_at IS NULL OR last_used_at < strftime('%Y-%m-%dT%H:%M:%fZ','now','-5 minutes'))",
    )
    .bind(device_id)
    .execute(&state.pool)
    .await?;
    let mut user = db::get_user(&state.pool, user_id).await?;
    db::load_access(&state.pool, &mut user).await?;
    // The meeting link stays theirs, as in every answer to an app.
    user.meeting_url = None;
    Ok(Some(DeviceCheck { device_id, device_name, user }))
}

/// A person's devices, the newest first.
pub async fn list(pool: &SqlitePool, user_id: i64) -> Result<Vec<Device>, AppError> {
    Ok(sqlx::query_as("SELECT id, purpose, name, created_at, last_used_at FROM device_passwords WHERE user_id = ?1 ORDER BY id DESC")
        .bind(user_id)
        .fetch_all(pool)
        .await?)
}

/// Remove one of the person's own devices.
pub async fn remove(state: &AppState, user: &User, id: i64) -> Result<(), AppError> {
    let name: Option<String> = sqlx::query_scalar("DELETE FROM device_passwords WHERE id = ?1 AND user_id = ?2 RETURNING name")
        .bind(id)
        .bind(user.id)
        .fetch_optional(&state.pool)
        .await?;
    let Some(name) = name else {
        return Err(coded("device-not-found", &[]));
    };
    tracing::info!(target: "audit", log = "audit", event = "device.removed", device_id = id, device = %name, user = %user.email);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_is_one_we_accept() {
        let (a, b) = (typed_password(), typed_password());
        assert_ne!(a, b);
        assert_eq!((a.len(), a.matches('-').count()), (24, 4));
        assert_eq!(typed_password_key(&a).unwrap(), a.replace('-', ""));
    }
}
