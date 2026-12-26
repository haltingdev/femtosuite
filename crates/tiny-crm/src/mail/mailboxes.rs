//! Storing mailboxes: create, update and delete with write-only,
//! sealed secrets. Reading goes through `db::list_mailboxes` /
//! `db::get_mailbox`, which never select a secret.

use sqlx::SqlitePool;
use tiny_crm_api::{Mailbox, MailboxInput};

use super::secrets::{seal_opt, SecretError, SecretKey};

/// Why saving a mailbox failed.
#[derive(Debug)]
pub enum SaveError {
    /// A secret was given but `TINY_CRM_SECRET_KEY` is not set.
    NoKey,
    /// The address is already used by another mailbox.
    DuplicateAddress,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for SaveError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::Database(d) if d.message().contains("UNIQUE") => SaveError::DuplicateAddress,
            _ => SaveError::Db(e),
        }
    }
}

impl From<SecretError> for SaveError {
    fn from(_: SecretError) -> Self {
        SaveError::NoKey
    }
}

impl SaveError {
    /// The validation code for the UI/API, `None` for database errors.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            SaveError::NoKey => Some("mailbox-secret-key-missing"),
            SaveError::DuplicateAddress => Some("mailbox-address-taken"),
            SaveError::Db(_) => None,
        }
    }
}

/// The values stored for an input, with OAuth presets filled in.
struct Resolved {
    imap_host: String,
    imap_port: i64,
    imap_tls: String,
    smtp_host: String,
    smtp_port: i64,
    smtp_tls: String,
}

fn resolve(input: &MailboxInput) -> Resolved {
    let preset = tiny_mail_core::oauth::Provider::for_kind(&input.auth_kind, &input.oauth_tenant);
    let (imap_host, imap_tls, imap_default_port) = match (&preset, input.imap_host.trim()) {
        (Some(p), "") => (p.imap.0.to_string(), p.imap.2.as_str().to_string(), p.imap.1 as i64),
        _ => {
            let tls = tiny_mail_core::ImapTls::parse(&input.imap_tls).unwrap_or(tiny_mail_core::ImapTls::Implicit);
            (input.imap_host.trim().to_string(), tls.as_str().to_string(), tls.default_port() as i64)
        }
    };
    let (smtp_host, smtp_tls, smtp_default_port) = match (&preset, input.smtp_host.trim()) {
        (Some(p), "") => (p.smtp.0.to_string(), p.smtp.2.as_str().to_string(), p.smtp.1 as i64),
        _ => {
            let tls = tiny_mail_core::SmtpTls::parse(Some(&input.smtp_tls), &input.smtp_host).unwrap_or(tiny_mail_core::SmtpTls::StartTls);
            (input.smtp_host.trim().to_string(), tls.as_str().to_string(), tls.default_port() as i64)
        }
    };
    Resolved {
        imap_port: input.imap_port.unwrap_or(imap_default_port),
        smtp_port: input.smtp_port.unwrap_or(smtp_default_port),
        imap_host,
        imap_tls,
        smtp_host,
        smtp_tls,
    }
}

/// Create a mailbox. Call `input.validate()` first.
pub async fn create(pool: &SqlitePool, key: Option<&SecretKey>, input: &MailboxInput) -> Result<Mailbox, SaveError> {
    // Refuse before writing anything when a secret can't be sealed.
    let has_secret = [&input.imap_password, &input.smtp_password, &input.oauth_client_secret]
        .iter()
        .any(|s| s.as_deref().is_some_and(|v| !v.is_empty()));
    if has_secret && key.is_none() {
        return Err(SaveError::NoKey);
    }
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let id = sqlx::query("INSERT INTO mailboxes (name, address) VALUES (?, ?)")
        .bind(input.name.trim())
        .bind(input.address.trim().to_ascii_lowercase())
        .execute(&mut *tx)
        .await?
        .last_insert_rowid();
    write_fields(&mut tx, key, id, input, true).await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "mailbox.created", mailbox_id = id, address = %input.address.trim());
    Ok(crate::db::get_mailbox(pool, id).await?)
}

/// What decided, before an update, where the stored secrets were sent.
#[derive(sqlx::FromRow)]
struct Before {
    auth_kind: String,
    imap_host: String,
    imap_port: i64,
    imap_tls: String,
    imap_user: String,
    imap_folder: String,
    smtp_host: String,
    smtp_port: i64,
    smtp_tls: String,
    oauth_client_id: String,
    oauth_tenant: String,
    has_imap_password: bool,
    has_smtp_password: bool,
    has_oauth_client_secret: bool,
    oauth_connected: bool,
}

/// A server a secret is sent to: host, port and TLS mode.
type Endpoint = (String, i64, String);

fn endpoint(host: &str, port: i64, tls: &str) -> Endpoint {
    (host.trim().to_ascii_lowercase(), port, tls.to_string())
}

/// The stored secrets an update must not keep (ADR 68, as for order
/// sources): a secret was given for the servers it went to. It stays
/// only when every server it would go to after the update already got
/// it before; otherwise whoever may edit a mailbox could have it sent
/// to a server of their own. A new secret in the same update is kept.
///
/// - The IMAP password goes to the IMAP server, and to the SMTP server
///   while there is no SMTP password. The SMTP password goes to the
///   SMTP server.
/// - The OAuth connection (the access token) goes to both servers and
///   belongs to one provider, tenant and client id.
/// - The client secret goes to the provider's token endpoint.
///
/// The user name is not part of it: another user at the same server
/// shows the password to nobody new.
fn stale_secrets(before: &Before, input: &MailboxInput) -> Vec<&'static str> {
    let r = resolve(input);
    let imap = endpoint(&r.imap_host, r.imap_port, &r.imap_tls);
    let smtp = endpoint(&r.smtp_host, r.smtp_port, &r.smtp_tls);
    let imap_before = endpoint(&before.imap_host, before.imap_port, &before.imap_tls);
    let smtp_before = endpoint(&before.smtp_host, before.smtp_port, &before.smtp_tls);
    let was_password = before.auth_kind == "password";
    let is_password = input.auth_kind == "password";
    let mut stale = Vec::new();

    let smtp_stale = is_password && before.has_smtp_password && input.smtp_password.is_none() && !(was_password && smtp == smtp_before);
    if smtp_stale {
        stale.push("smtp_password");
    }
    // Without an SMTP password, SMTP logs in with the IMAP one.
    let smtp_uses_imap_password = match &input.smtp_password {
        Some(new) => new.is_empty(),
        None => !before.has_smtp_password || smtp_stale,
    };
    let mut known = Vec::new();
    if was_password {
        known.push(&imap_before);
        if !before.has_smtp_password {
            known.push(&smtp_before);
        }
    }
    let imap_known = known.contains(&&imap) && (!smtp_uses_imap_password || known.contains(&&smtp));
    if is_password && before.has_imap_password && input.imap_password.is_none() && !imap_known {
        stale.push("imap_password");
    }

    let same_app = before.auth_kind == input.auth_kind
        && before.oauth_tenant == input.oauth_tenant.trim()
        && before.oauth_client_id == input.oauth_client_id.trim();
    let servers_known = [&imap, &smtp].iter().all(|e| [&imap_before, &smtp_before].contains(e));
    if before.oauth_connected && !(same_app && servers_known) {
        stale.push("oauth_refresh_token");
    }
    // Each provider has its own token endpoint.
    if before.has_oauth_client_secret && input.oauth_client_secret.is_none() && before.auth_kind != input.auth_kind {
        stale.push("oauth_client_secret");
    }
    stale
}

/// Shown on the mailbox after its login was removed with the server.
const LOGIN_REMOVED: &str = "the server or sign-in changed, so the stored login was removed: enter the password or connect again";

/// Update a mailbox; blank secrets keep the stored ones as long as
/// they would go where they went before (see `stale_secrets`).
pub async fn update(pool: &SqlitePool, key: Option<&SecretKey>, id: i64, input: &MailboxInput) -> Result<Mailbox, SaveError> {
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let before: Before = sqlx::query_as(
        "SELECT auth_kind, imap_host, imap_port, imap_tls, imap_user, imap_folder,
                smtp_host, smtp_port, smtp_tls, oauth_client_id, oauth_tenant,
                imap_password_enc <> '' AS has_imap_password,
                smtp_password_enc <> '' AS has_smtp_password,
                oauth_client_secret_enc <> '' AS has_oauth_client_secret,
                oauth_refresh_token_enc <> '' AS oauth_connected
         FROM mailboxes WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    write_fields(&mut tx, key, id, input, false).await?;
    let stale = stale_secrets(&before, input);
    for field in &stale {
        let clear = match *field {
            "oauth_refresh_token" => "oauth_refresh_token_enc = '', oauth_account = ''".to_string(),
            other => format!("{other}_enc = ''"),
        };
        sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE mailboxes SET {clear} WHERE id = ?"))).bind(id).execute(&mut *tx).await?;
        tracing::info!(target: "audit", log = "audit", event = "mailbox.secret_cleared", mailbox_id = id, field, reason = "server_changed");
    }
    // Nothing to log in with: wait for a new password or connection.
    let login_removed = stale.contains(&"imap_password") || stale.contains(&"oauth_refresh_token");
    // A changed login or server may work again: retry polling, and
    // resync from scratch when the folder or server changed.
    let server_changed = !before.imap_host.eq_ignore_ascii_case(&resolve(input).imap_host)
        || before.imap_user != input.imap_user.trim()
        || before.imap_folder != input.imap_folder.trim();
    sqlx::query(
        "UPDATE mailboxes SET needs_reconnect = ?3, last_error = ?4,
             uidvalidity = CASE WHEN ?2 THEN 0 ELSE uidvalidity END,
             last_uid = CASE WHEN ?2 THEN 0 ELSE last_uid END
         WHERE id = ?1",
    )
    .bind(id)
    .bind(server_changed)
    .bind(login_removed)
    .bind(if login_removed { LOGIN_REMOVED } else { "" })
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    tracing::info!(target: "audit", log = "audit", event = "mailbox.updated", mailbox_id = id);
    Ok(crate::db::get_mailbox(pool, id).await?)
}

async fn write_fields(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key: Option<&SecretKey>,
    id: i64,
    input: &MailboxInput,
    is_create: bool,
) -> Result<(), SaveError> {
    let r = resolve(input);
    sqlx::query(
        "UPDATE mailboxes SET name = ?, address = ?, enabled = ?, auto_create_contacts = ?,
             auth_kind = ?, imap_host = ?, imap_port = ?, imap_tls = ?, imap_user = ?,
             imap_folder = ?, after_import = ?, move_folder = ?, append_sent = ?, sent_folder = ?, visibility = ?, triage = ?,
             smtp_host = ?, smtp_port = ?, smtp_tls = ?, smtp_user = ?,
             oauth_client_id = ?, oauth_tenant = ?
         WHERE id = ?",
    )
    .bind(input.name.trim())
    .bind(input.address.trim().to_ascii_lowercase())
    .bind(input.enabled)
    .bind(input.auto_create_contacts)
    .bind(&input.auth_kind)
    .bind(&r.imap_host)
    .bind(r.imap_port)
    .bind(&r.imap_tls)
    .bind(input.imap_user.trim())
    .bind(input.imap_folder.trim())
    .bind(&input.after_import)
    .bind(if input.move_folder.trim().is_empty() { "Tickets/Imported" } else { input.move_folder.trim() })
    .bind(input.append_sent)
    .bind(if input.sent_folder.trim().is_empty() { "Sent" } else { input.sent_folder.trim() })
    .bind(if input.visibility.is_empty() { "everyone" } else { input.visibility.as_str() })
    .bind(if input.triage.is_empty() { "off" } else { input.triage.as_str() })
    .bind(&r.smtp_host)
    .bind(r.smtp_port)
    .bind(&r.smtp_tls)
    .bind(input.smtp_user.trim())
    .bind(input.oauth_client_id.trim())
    .bind(input.oauth_tenant.trim())
    .bind(id)
    .execute(&mut **tx)
    .await?;

    if let Some(groups) = &input.group_ids {
        sqlx::query("DELETE FROM mailbox_groups WHERE mailbox_id = ?").bind(id).execute(&mut **tx).await?;
        for group_id in groups {
            sqlx::query("INSERT OR IGNORE INTO mailbox_groups (mailbox_id, group_id) VALUES (?, ?)")
                .bind(id)
                .bind(group_id)
                .execute(&mut **tx)
                .await?;
        }
        tracing::info!(target: "audit", log = "audit", event = "record.access_changed", app = "crm", kind = "mailbox", id, groups = ?groups);
    }
    if let Some(members) = &input.member_ids {
        sqlx::query("DELETE FROM mailbox_members WHERE mailbox_id = ?").bind(id).execute(&mut **tx).await?;
        for user_id in members {
            sqlx::query("INSERT OR IGNORE INTO mailbox_members (mailbox_id, user_id) VALUES (?, ?)")
                .bind(id)
                .bind(user_id)
                .execute(&mut **tx)
                .await?;
        }
        tracing::info!(target: "audit", log = "audit", event = "mailbox.members_changed", mailbox_id = id, members = ?members);
    }

    // Write-only secrets: None keeps (create: none), Some("") clears.
    for (field, column, value) in [
        ("imap_password", "imap_password_enc", &input.imap_password),
        ("smtp_password", "smtp_password_enc", &input.smtp_password),
        ("oauth_client_secret", "oauth_client_secret_enc", &input.oauth_client_secret),
    ] {
        let Some(plain) = value else { continue };
        if is_create && plain.is_empty() {
            continue;
        }
        let sealed = seal_opt(key, id, field, plain)?;
        sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE mailboxes SET {column} = ? WHERE id = ?")))
            .bind(sealed)
            .bind(id)
            .execute(&mut **tx)
            .await?;
        if !is_create {
            let event = if plain.is_empty() { "mailbox.secret_cleared" } else { "mailbox.secret_changed" };
            tracing::info!(target: "audit", log = "audit", event, mailbox_id = id, field);
        }
    }
    Ok(())
}

/// Delete a mailbox. Its tickets stay (mailbox_id becomes NULL).
/// Why a mailbox can't be deleted.
#[derive(Debug)]
pub enum DeleteError {
    /// A `members` mailbox with tickets: deleting it would make them
    /// visible to everyone (their mailbox becomes "none").
    RestrictedWithTickets,
    Db(sqlx::Error),
}

impl From<sqlx::Error> for DeleteError {
    fn from(e: sqlx::Error) -> Self {
        DeleteError::Db(e)
    }
}

impl DeleteError {
    pub fn code(&self) -> Option<&'static str> {
        match self {
            DeleteError::RestrictedWithTickets => Some("mailbox-delete-restricted"),
            DeleteError::Db(_) => None,
        }
    }
}

pub async fn delete(pool: &SqlitePool, mail_dir: &std::path::Path, id: i64) -> Result<(), DeleteError> {
    let restricted_tickets: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM tickets t JOIN mailboxes m ON m.id = t.mailbox_id
         WHERE m.id = ? AND m.visibility = 'members'",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    if restricted_tickets > 0 {
        return Err(DeleteError::RestrictedWithTickets);
    }
    // The mailbox's inbox goes with it (ON DELETE CASCADE), and so do
    // the original mails only the inbox had. Tickets keep theirs.
    let mut tx = tiny_core::db::begin_write(pool).await?;
    let raw_paths = super::raw::forget_inbox_of(&mut tx, id).await?;
    sqlx::query("DELETE FROM mailboxes WHERE id = ?").bind(id).execute(&mut *tx).await?;
    tx.commit().await?;
    super::raw::remove_files(mail_dir, &raw_paths).await;
    tracing::info!(target: "audit", log = "audit", event = "mailbox.deleted", mailbox_id = id);
    Ok(())
}

/// The form/API input for an existing mailbox (secrets left as None).
pub fn input_from(m: &Mailbox) -> MailboxInput {
    MailboxInput {
        name: m.name.clone(),
        address: m.address.clone(),
        enabled: m.enabled,
        auto_create_contacts: m.auto_create_contacts,
        auth_kind: m.auth_kind.clone(),
        imap_host: m.imap_host.clone(),
        imap_port: Some(m.imap_port),
        imap_tls: m.imap_tls.clone(),
        imap_user: m.imap_user.clone(),
        imap_password: None,
        imap_folder: m.imap_folder.clone(),
        after_import: m.after_import.clone(),
        move_folder: m.move_folder.clone(),
        append_sent: m.append_sent,
        sent_folder: m.sent_folder.clone(),
        visibility: m.visibility.clone(),
        triage: m.triage.clone(),
        group_ids: None,
        member_ids: None,
        smtp_host: m.smtp_host.clone(),
        smtp_port: Some(m.smtp_port),
        smtp_tls: m.smtp_tls.clone(),
        smtp_user: m.smtp_user.clone(),
        smtp_password: None,
        oauth_client_id: m.oauth_client_id.clone(),
        oauth_client_secret: None,
        oauth_tenant: m.oauth_tenant.clone(),
    }
}

/// Why converting mailbox member lists to groups failed.
#[derive(Debug)]
pub enum ConvertError {
    /// tiny-auth refused: only admins create groups (403).
    NotAdmin,
    /// Auth is off or there is no session to act with.
    NoAuth,
    /// tiny-auth unreachable or answered unexpectedly.
    Auth(String),
    Db(sqlx::Error),
}

/// One mailbox whose member list became a group.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Converted {
    pub mailbox_id: i64,
    pub group_id: i64,
    pub group_name: String,
}

/// Turn every mailbox's older per-user member list into a tiny-auth
/// group of the same users, named after the mailbox (ADR 37, plan
/// permissions.md step 2). Acts as the admin whose session `token` is;
/// each mailbox switches in one transaction. Done mailboxes stay done
/// if a later one fails; running it again picks up the rest.
pub async fn convert_members_to_groups(
    pool: &sqlx::SqlitePool,
    auth: &tiny_auth_client::AuthClient,
    token: Option<&str>,
    by: &str,
) -> Result<Vec<Converted>, ConvertError> {
    let Some(token) = token.filter(|_| auth.is_enabled()) else {
        return Err(ConvertError::NoAuth);
    };
    let mut done = Vec::new();
    for m in crate::db::list_mailboxes(pool).await.map_err(ConvertError::Db)? {
        if m.member_ids.is_empty() {
            continue;
        }
        let group = auth.create_group_as(token, &m.name, &m.member_ids).await.map_err(|e| match e {
            tiny_core::http::ApiError::Status { status: 401 | 403, .. } => ConvertError::NotAdmin,
            other => ConvertError::Auth(other.to_string()),
        })?;
        crate::db::convert_members_to_group(pool, m.id, group.id).await.map_err(ConvertError::Db)?;
        tracing::info!(target: "audit", log = "audit", event = "mailbox.members_converted", mailbox_id = m.id, group_id = group.id, members = ?m.member_ids, by = %by);
        done.push(Converted { mailbox_id: m.id, group_id: group.id, group_name: group.name });
    }
    Ok(done)
}
