//! SQLite access for tiny-auth. All queries live here.

use sqlx::{FromRow, SqlitePool};
use tiny_auth_api::{Group, User};

/// A magic-link token row.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MagicToken {
    pub id: i64,
    pub token_hash: String,
    pub code_hash: String,
    pub email: String,
    pub purpose: String,
    pub name: String,
    pub next_url: String,
    pub expires_at: String,
    pub used_at: Option<String>,
    pub attempts: i64,
    /// The role an invitation grants (ADR 59); 'member' on sign-in
    /// links, where it is not looked at.
    pub role: String,
}

// ---- Users ----

pub async fn count_users(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(pool).await
}

pub async fn create_user(pool: &SqlitePool, email: &str, name: &str, role: &str) -> Result<User, sqlx::Error> {
    let r = sqlx::query("INSERT INTO users (email, name, role) VALUES (?1, ?2, ?3)")
        .bind(email.trim().to_lowercase())
        .bind(name.trim())
        .bind(role)
        .execute(pool)
        .await?;
    get_user(pool, r.last_insert_rowid()).await
}

pub async fn get_user(pool: &SqlitePool, id: i64) -> Result<User, sqlx::Error> {
    sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = ?1").bind(id).fetch_one(pool).await
}

pub async fn get_user_by_email(pool: &SqlitePool, email: &str) -> Result<User, sqlx::Error> {
    sqlx::query_as::<_, User>("SELECT * FROM users WHERE email = ?1").bind(email.trim().to_lowercase()).fetch_one(pool).await
}

pub async fn list_users(pool: &SqlitePool) -> Result<Vec<User>, sqlx::Error> {
    sqlx::query_as::<_, User>("SELECT * FROM users ORDER BY created_at, id").fetch_all(pool).await
}

/// Store display preferences (i18n plan step 3). `None` clears the
/// preference (NULL = follow browser/server default).
/// Set only the display language (the language switch, ADR 30);
/// the time zone stays as it is.
pub async fn update_locale(pool: &SqlitePool, user_id: i64, locale: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET locale = ?1 WHERE id = ?2").bind(locale).bind(user_id).execute(pool).await?;
    Ok(())
}

pub async fn update_meeting_url(pool: &SqlitePool, user_id: i64, url: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET meeting_url = ?1 WHERE id = ?2").bind(url).bind(user_id).execute(pool).await?;
    Ok(())
}

pub async fn update_preferences(pool: &SqlitePool, user_id: i64, locale: Option<&str>, time_zone: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET locale = ?1, time_zone = ?2 WHERE id = ?3")
        .bind(locale)
        .bind(time_zone)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ---- Sessions ----

/// Create a session; `ttl_modifier` is a SQLite time modifier like
/// `'+30 days'` (from our own config, never user input).
pub async fn create_session(pool: &SqlitePool, token_hash: &str, user_id: i64, ttl_modifier: &str) -> Result<(), sqlx::Error> {
    // Opportunistic cleanup of expired sessions.
    let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now')").execute(pool).await;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at)
         VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ','now', ?3))",
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(ttl_modifier)
    .execute(pool)
    .await?;
    Ok(())
}

/// Row type for the session+user join (sqlx can't decode tuples of
/// FromRow types directly).
#[derive(FromRow)]
struct SessionUserRow {
    #[sqlx(flatten)]
    user: User,
    expires_at: String,
}

/// Resolve a session token hash to its user, if the session exists
/// and has not expired.
pub async fn get_session_user(pool: &SqlitePool, token_hash: &str) -> Result<Option<(User, String)>, sqlx::Error> {
    let row = sqlx::query_as::<_, SessionUserRow>(
        "SELECT u.*, s.expires_at FROM sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?1 AND s.expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| (r.user, r.expires_at)))
}

pub async fn delete_session(pool: &SqlitePool, token_hash: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?1").bind(token_hash).execute(pool).await?;
    Ok(())
}

// ---- Magic tokens ----

/// A magic token to store, and the limits it is issued under.
pub struct NewMagicToken<'a> {
    pub token_hash: &'a str,
    pub code_hash: &'a str,
    pub email: &'a str,
    pub purpose: &'a str,
    pub name: &'a str,
    pub next_url: &'a str,
    /// A SQLite time modifier like `'+15 minutes'` (from our own
    /// config, never user input).
    pub ttl_modifier: &'a str,
    pub role: &'a str,
    pub client: &'a str,
    /// The window the requests are counted in, like `'-15 minutes'`.
    pub window_modifier: &'a str,
    /// Tokens `client` may ask for per window for this email.
    pub max_by_client: i64,
    /// Tokens for this email per window, whoever asks.
    pub max_in_all: i64,
    /// Wrong guesses a token's code tolerates.
    pub max_attempts: i64,
}

/// Store a magic token unless the email has had its requests for the
/// window; says whether it was stored. Unused tokens of the same
/// purpose that the same client asked for are retired. Those of other
/// clients keep their link and lose their code (by reaching
/// `max_attempts`), so only one code is guessable at a time. Counting,
/// retiring and storing are one write transaction: requests that
/// arrive together are counted one by one.
pub async fn issue_magic_token(pool: &SqlitePool, new: NewMagicToken<'_>) -> Result<bool, sqlx::Error> {
    let email = new.email.trim().to_lowercase();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    // Opportunistic cleanup of expired tokens.
    sqlx::query("DELETE FROM magic_tokens WHERE expires_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now')").execute(&mut *tx).await?;
    let (by_client, in_all): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(CASE WHEN client = ?2 THEN 1 END), COUNT(*) FROM magic_tokens
         WHERE email = ?1 AND created_at > strftime('%Y-%m-%dT%H:%M:%fZ','now', ?3)",
    )
    .bind(&email)
    .bind(new.client)
    .bind(new.window_modifier)
    .fetch_one(&mut *tx)
    .await?;
    if by_client >= new.max_by_client || in_all >= new.max_in_all {
        tx.commit().await?;
        return Ok(false);
    }
    sqlx::query(
        "UPDATE magic_tokens SET
           used_at = CASE WHEN client = ?3 THEN strftime('%Y-%m-%dT%H:%M:%fZ','now') END,
           attempts = MAX(attempts, ?4)
         WHERE email = ?1 AND purpose = ?2 AND used_at IS NULL",
    )
    .bind(&email)
    .bind(new.purpose)
    .bind(new.client)
    .bind(new.max_attempts)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO magic_tokens (token_hash, code_hash, email, purpose, name, next_url, expires_at, role, client)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, strftime('%Y-%m-%dT%H:%M:%fZ','now', ?7), ?8, ?9)",
    )
    .bind(new.token_hash)
    .bind(new.code_hash)
    .bind(&email)
    .bind(new.purpose)
    .bind(new.name)
    .bind(new.next_url)
    .bind(new.ttl_modifier)
    .bind(new.role)
    .bind(new.client)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Find an unused, unexpired token by its link token hash.
pub async fn find_token_by_hash(pool: &SqlitePool, token_hash: &str) -> Result<Option<MagicToken>, sqlx::Error> {
    sqlx::query_as::<_, MagicToken>(
        "SELECT * FROM magic_tokens
         WHERE token_hash = ?1 AND used_at IS NULL
           AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')",
    )
    .bind(token_hash)
    .fetch_optional(pool)
    .await
}

/// What [`redeem_code`] found.
pub enum CodeCheck {
    /// The code was right; its token is now used.
    Redeemed(Box<MagicToken>),
    /// The code was wrong, and counted: `failures` is the email's
    /// count for the window, this one included.
    Wrong { failures: i64 },
    /// The email has had its wrong guesses for the window; the code
    /// was not looked at.
    Locked,
}

/// Check a sign-in code for `email` and count the answer, in one write
/// transaction, so guesses that arrive together are checked one by one
/// and each sees the failures before it. With `max_failures` wrong
/// guesses within the window (`window_modifier` like `'-60 minutes'`,
/// from our own constants) nothing is checked. A right code marks its
/// token (unused, unexpired, under `max_attempts` wrong guesses, latest
/// first) used. A wrong one counts against every unused token of the
/// email and against the email's failures.
pub async fn redeem_code(
    pool: &SqlitePool,
    email: &str,
    code_hash: &str,
    window_modifier: &str,
    max_failures: i64,
    max_attempts: i64,
) -> Result<CodeCheck, sqlx::Error> {
    let email = email.trim().to_lowercase();
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let failures: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM code_failures
         WHERE email = ?1 AND created_at > strftime('%Y-%m-%dT%H:%M:%fZ','now', ?2)",
    )
    .bind(&email)
    .bind(window_modifier)
    .fetch_one(&mut *tx)
    .await?;
    if failures >= max_failures {
        tx.commit().await?;
        return Ok(CodeCheck::Locked);
    }
    let found = sqlx::query_as::<_, MagicToken>(
        "UPDATE magic_tokens SET used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = (SELECT id FROM magic_tokens
                     WHERE email = ?1 AND code_hash = ?2 AND used_at IS NULL
                       AND attempts < ?3
                       AND expires_at > strftime('%Y-%m-%dT%H:%M:%fZ','now')
                     ORDER BY id DESC LIMIT 1)
         RETURNING *",
    )
    .bind(&email)
    .bind(code_hash)
    .bind(max_attempts)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(token) = found {
        tx.commit().await?;
        return Ok(CodeCheck::Redeemed(Box::new(token)));
    }
    sqlx::query("DELETE FROM code_failures WHERE created_at <= strftime('%Y-%m-%dT%H:%M:%fZ','now','-1 day')").execute(&mut *tx).await?;
    sqlx::query("INSERT INTO code_failures (email) VALUES (?1)").bind(&email).execute(&mut *tx).await?;
    sqlx::query("UPDATE magic_tokens SET attempts = attempts + 1 WHERE email = ?1 AND used_at IS NULL")
        .bind(&email)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(CodeCheck::Wrong { failures: failures + 1 })
}

/// Mark a token used. Returns false when it was already used, so two
/// concurrent redeems of the same token can't both succeed.
pub async fn mark_token_used(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE magic_tokens SET used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id = ?1 AND used_at IS NULL",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Count a sign-in link request from `client` and say whether it is
/// within `max` per window (`window_modifier` like `'-15 minutes'`,
/// from our own constants). One row per client: a request over the
/// limit changes nothing, so a refused client isn't kept out longer by
/// asking again. At most `max_clients` rows exist; past that, clients
/// without a row share the row of `overflow_client`, so the table
/// stays bounded and the limit still holds, if coarser.
pub async fn count_link_request(
    pool: &SqlitePool,
    client: &str,
    window_modifier: &str,
    max: i64,
    max_clients: i64,
    overflow_client: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM link_request_clients WHERE window_start <= strftime('%Y-%m-%dT%H:%M:%fZ','now', ?1)")
        .bind(window_modifier)
        .execute(&mut *tx)
        .await?;
    let known: Option<i64> =
        sqlx::query_scalar("SELECT requests FROM link_request_clients WHERE client = ?1").bind(client).fetch_optional(&mut *tx).await?;
    let (client, requests) = match known {
        Some(n) => (client, n),
        None => {
            let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM link_request_clients").fetch_one(&mut *tx).await?;
            if rows < max_clients {
                (client, 0)
            } else {
                let n: Option<i64> = sqlx::query_scalar("SELECT requests FROM link_request_clients WHERE client = ?1")
                    .bind(overflow_client)
                    .fetch_optional(&mut *tx)
                    .await?;
                (overflow_client, n.unwrap_or(0))
            }
        }
    };
    let allowed = requests < max;
    if allowed {
        sqlx::query(
            "INSERT INTO link_request_clients (client) VALUES (?1)
             ON CONFLICT(client) DO UPDATE SET requests = requests + 1",
        )
        .bind(client)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(allowed)
}

// ---- User lifecycle (ADR 24) ----

pub async fn count_admins(pool: &SqlitePool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'admin'").fetch_one(pool).await
}

pub async fn set_user_role(pool: &SqlitePool, id: i64, role: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE users SET role = ?1 WHERE id = ?2").bind(role).bind(id).execute(pool).await?;
    Ok(())
}

/// Delete a user; their sessions go with them (ON DELETE CASCADE),
/// and their unused magic tokens are retired.
pub async fn delete_user(pool: &SqlitePool, id: i64) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query(
        "UPDATE magic_tokens SET used_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE used_at IS NULL AND email = (SELECT email FROM users WHERE id = ?1)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ?1").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM users WHERE id = ?1").bind(id).execute(&mut *tx).await?;
    tx.commit().await
}

/// End all of a user's sessions and remove their devices (sign out
/// everywhere): how many of each there were.
pub async fn delete_access_for_user(pool: &SqlitePool, user_id: i64) -> Result<(u64, u64), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let sessions = sqlx::query("DELETE FROM sessions WHERE user_id = ?1").bind(user_id).execute(&mut *tx).await?.rows_affected();
    let devices = sqlx::query("DELETE FROM device_passwords WHERE user_id = ?1").bind(user_id).execute(&mut *tx).await?.rows_affected();
    // Approved but not fetched yet: would become a device in a moment.
    sqlx::query("DELETE FROM device_requests WHERE approved_by = ?1").bind(user_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok((sessions, devices))
}

// ---- Groups and capabilities (plan permissions.md) ----

/// Fill a user's groups and capabilities (the session answer carries
/// them to every app).
pub async fn load_access(pool: &SqlitePool, user: &mut User) -> Result<(), sqlx::Error> {
    user.groups =
        sqlx::query_scalar("SELECT group_id FROM group_members WHERE user_id = ?1 ORDER BY group_id").bind(user.id).fetch_all(pool).await?;
    // Guests share groups with staff (the tax adviser in
    // "Buchhaltung") to see records, never to gain their powers.
    if user.role == tiny_auth_api::ROLE_GUEST {
        user.capabilities.clear();
        return Ok(());
    }
    user.capabilities = sqlx::query_scalar(
        "SELECT DISTINCT gc.capability FROM group_capabilities gc
         JOIN group_members gm ON gm.group_id = gc.group_id
         WHERE gm.user_id = ?1
           -- What belongs to an app that is switched off rests (ADR 97).
           AND substr(gc.capability, 1, instr(gc.capability, '.') - 1) NOT IN (SELECT id FROM switched_off)
         ORDER BY gc.capability",
    )
    .bind(user.id)
    .fetch_all(pool)
    .await?;
    Ok(())
}

pub async fn list_groups(pool: &SqlitePool) -> Result<Vec<Group>, sqlx::Error> {
    sqlx::query_as::<_, Group>("SELECT id, name, created_at FROM groups ORDER BY name COLLATE NOCASE, id").fetch_all(pool).await
}

/// Member count per group id.
pub async fn group_member_counts(pool: &SqlitePool) -> Result<Vec<(i64, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT group_id, COUNT(*) FROM group_members GROUP BY group_id").fetch_all(pool).await
}

/// The groups a user belongs to.
pub async fn groups_of_user(pool: &SqlitePool, user_id: i64) -> Result<Vec<Group>, sqlx::Error> {
    sqlx::query_as::<_, Group>(
        "SELECT g.id, g.name, g.created_at FROM groups g
         JOIN group_members gm ON gm.group_id = g.id
         WHERE gm.user_id = ?1 ORDER BY g.name COLLATE NOCASE",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

pub async fn get_group(pool: &SqlitePool, id: i64) -> Result<Group, sqlx::Error> {
    sqlx::query_as::<_, Group>("SELECT id, name, created_at FROM groups WHERE id = ?1").bind(id).fetch_one(pool).await
}

/// Whether another group already has this name (case-insensitive).
pub async fn group_name_taken(pool: &SqlitePool, name: &str, except: Option<i64>) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM groups WHERE name = ?1 COLLATE NOCASE AND id != ?2)")
        .bind(name)
        .bind(except.unwrap_or(0))
        .fetch_one(pool)
        .await
}

pub async fn create_group(pool: &SqlitePool, name: &str) -> Result<Group, sqlx::Error> {
    sqlx::query_as::<_, Group>("INSERT INTO groups (name) VALUES (?1) RETURNING id, name, created_at").bind(name).fetch_one(pool).await
}

pub async fn rename_group(pool: &SqlitePool, id: i64, name: &str) -> Result<Group, sqlx::Error> {
    sqlx::query_as::<_, Group>("UPDATE groups SET name = ?1 WHERE id = ?2 RETURNING id, name, created_at")
        .bind(name)
        .bind(id)
        .fetch_one(pool)
        .await
}

/// Delete a group; its memberships and grants go with it.
pub async fn delete_group(pool: &SqlitePool, id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query("DELETE FROM groups WHERE id = ?1").bind(id).execute(pool).await?;
    Ok(r.rows_affected() > 0)
}

pub async fn group_member_ids(pool: &SqlitePool, id: i64) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT user_id FROM group_members WHERE group_id = ?1 ORDER BY user_id").bind(id).fetch_all(pool).await
}

pub async fn group_capabilities(pool: &SqlitePool, id: i64) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT capability FROM group_capabilities WHERE group_id = ?1 ORDER BY capability").bind(id).fetch_all(pool).await
}

/// Replace a group's members. Unknown user ids fail the foreign key.
pub async fn set_group_members(pool: &SqlitePool, id: i64, user_ids: &[i64]) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM group_members WHERE group_id = ?1").bind(id).execute(&mut *tx).await?;
    for uid in user_ids {
        sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?1, ?2)").bind(id).bind(uid).execute(&mut *tx).await?;
    }
    tx.commit().await
}

/// Replace a group's capabilities (keys checked by the caller).
pub async fn set_group_capabilities(pool: &SqlitePool, id: i64, caps: &[String]) -> Result<(), sqlx::Error> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    sqlx::query("DELETE FROM group_capabilities WHERE group_id = ?1").bind(id).execute(&mut *tx).await?;
    for cap in caps {
        sqlx::query("INSERT OR IGNORE INTO group_capabilities (group_id, capability) VALUES (?1, ?2)")
            .bind(id)
            .bind(cap)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}
