//! Passwords for programs that can't sign in with a link (ADR 92). They
//! are random, so a hash without a salt is enough, and guessing one is
//! hopeless without a limit on tries. A limit would let anybody who knows
//! an email address lock that person's phone out.

use sqlx::SqlitePool;
use tiny_auth_api::{
    app_password_key, AppPassword, AppPasswordCheck, AppPasswordCreated, NewAppPassword, User, APP_PASSWORD_ALPHABET, APP_PASSWORD_LEN,
    MAX_APP_PASSWORDS,
};

use crate::service::{coded, person};
use crate::tokens::{random_token, sha256_hex};
use crate::{AppError, AppState};

/// `xxxx-xxxx-xxxx-xxxx-xxxx`, to be read off one screen and typed on
/// another.
fn random_password() -> String {
    let hex = random_token();
    let mut out = String::new();
    for i in 0..APP_PASSWORD_LEN {
        if i > 0 && i % 4 == 0 {
            out.push('-');
        }
        // Five bits of a random byte: every character is equally likely.
        let byte = hex.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).expect("a token is 64 hex digits");
        out.push(APP_PASSWORD_ALPHABET[usize::from(byte & 31)] as char);
    }
    out
}

pub async fn list(pool: &SqlitePool, user: i64) -> Result<Vec<AppPassword>, sqlx::Error> {
    sqlx::query_as("SELECT id, name, scope, created_at, used_at FROM app_passwords WHERE user_id = ?1 ORDER BY id")
        .bind(user)
        .fetch_all(pool)
        .await
}

pub async fn create(state: &AppState, user: &User, input: &NewAppPassword) -> Result<AppPasswordCreated, AppError> {
    input.validate().map_err(crate::i18n::validation_err)?;
    let password = random_password();
    let key = app_password_key(&password).expect("our own format");
    let mut tx = tiny_core::db::begin_write(&state.pool).await?;
    let there: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM app_passwords WHERE user_id = ?1").bind(user.id).fetch_one(&mut *tx).await?;
    if there >= MAX_APP_PASSWORDS {
        return Err(coded("app-passwords-too-many", &[("max", MAX_APP_PASSWORDS.to_string())]));
    }
    let entry: AppPassword = sqlx::query_as(
        "INSERT INTO app_passwords (user_id, name, scope, secret_hash) VALUES (?1, ?2, ?3, ?4)
         RETURNING id, name, scope, created_at, used_at",
    )
    .bind(user.id)
    .bind(input.name.trim())
    .bind(&input.scope)
    .bind(sha256_hex(&key))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "app_password.created", user = %user.email, id = entry.id, scope = %entry.scope);
    Ok(AppPasswordCreated { entry, password })
}

/// Apps that asked within the last minute may still let it in for the rest
/// of that minute, as with a session.
pub async fn remove(state: &AppState, user: &User, id: i64) -> Result<(), AppError> {
    let done = sqlx::query("DELETE FROM app_passwords WHERE id = ?1 AND user_id = ?2").bind(id).bind(user.id).execute(&state.pool).await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound("app password not found".to_string()));
    }
    tracing::info!(target: "audit", log = "audit", event = "app_password.removed", user = %user.email, id);
    Ok(())
}

pub async fn remove_all(pool: &SqlitePool, user: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM app_passwords WHERE user_id = ?1").bind(user).execute(pool).await?.rows_affected())
}

/// Whose password this is. The answer to anything wrong is the same.
pub async fn check(state: &AppState, input: &AppPasswordCheck) -> Result<User, AppError> {
    let refused = || AppError::Unauthorized("wrong email or app password".to_string());
    let key = app_password_key(&input.password).ok_or_else(refused)?;
    let found: Option<(i64, i64, String)> = sqlx::query_as(
        "SELECT p.id, u.id, u.email FROM app_passwords p JOIN users u ON u.id = p.user_id WHERE p.secret_hash = ?1 AND p.scope = ?2",
    )
    .bind(sha256_hex(&key))
    .bind(&input.scope)
    .fetch_optional(&state.pool)
    .await?;
    let (id, user, email) = found.ok_or_else(refused)?;
    if !email.eq_ignore_ascii_case(input.email.trim()) {
        return Err(refused());
    }
    sqlx::query(
        "UPDATE app_passwords SET used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?1 AND (used_at IS NULL OR used_at < strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 hour'))",
    )
    .bind(id)
    .execute(&state.pool)
    .await?;
    let mut user = person(state, user).await?;
    user.meeting_url = None;
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_password_is_one_we_accept() {
        let (a, b) = (random_password(), random_password());
        assert_ne!(a, b);
        assert_eq!((a.len(), a.matches('-').count()), (24, 4));
        assert_eq!(app_password_key(&a).unwrap(), a.replace('-', ""));
    }
}
