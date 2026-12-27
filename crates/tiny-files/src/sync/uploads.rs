//! Large files in parts: the client makes a folder below `uploads/`, puts
//! numbered parts into it and moves `.file` to where the file belongs.
//! The parts wait on the staging disk; nothing of them is in the database
//! or the store until the file is complete.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use futures::{StreamExt, TryStreamExt};
use sha1::{Digest, Sha1};

use super::db::{self, Running};
use super::write::{finish, stage_error};
use super::{destination, header_text, Refused, Who};
use crate::service::UploadError;
use crate::upload::{stage_stream, staging_dir};
use crate::AppState;

/// How long the parts of an upload that was not finished are kept.
const KEEP: Duration = Duration::from_secs(24 * 3600);

/// Each instance has its own folder, named after its database: several on
/// one computer may share the staging disk, and count their people and
/// devices from 1.
fn parts_dir(state: &AppState) -> PathBuf {
    let options = state.pool.connect_options();
    let database = std::path::absolute(options.get_filename()).unwrap_or_else(|_| options.get_filename().to_path_buf());
    let digest = Sha1::digest(database.as_os_str().as_encoded_bytes());
    staging_dir().join(format!("tiny-files-parts-{digest:x}"))
}

/// Where the parts of one upload are. The client chooses the name, so
/// only a digest of it is used, and each device has its own.
fn dir_of(state: &AppState, who: &Who, upload: &str) -> PathBuf {
    let digest = Sha1::digest(format!("{}/{}/{upload}", who.user_id, who.device_id));
    parts_dir(state).join(format!("{digest:x}"))
}

/// The parts of an upload by where they begin, with their sizes.
async fn parts(dir: &Path) -> std::io::Result<Vec<(u64, u64, PathBuf)>> {
    let mut out = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(e) = entries.next_entry().await? {
        if let Some(start) = e.file_name().to_str().and_then(|n| n.parse().ok()) {
            out.push((start, e.metadata().await?.len(), e.path()));
        }
    }
    out.sort();
    Ok(out)
}

/// Bytes in the parts of all uploads.
async fn waiting_bytes(state: &AppState) -> std::io::Result<u64> {
    let mut sum = 0;
    let Ok(mut dirs) = tokio::fs::read_dir(parts_dir(state)).await else { return Ok(0) };
    while let Some(d) = dirs.next_entry().await? {
        // One that was finished in the meantime is no error.
        sum += parts(&d.path()).await.unwrap_or_default().iter().map(|p| p.1).sum::<u64>();
    }
    Ok(sum)
}

pub async fn handle(state: &AppState, who: &Who, path: &str, req: Request) -> Result<Response, Refused> {
    let (upload, part) = path.trim_end_matches('/').split_once('/').unwrap_or((path.trim_end_matches('/'), ""));
    if upload.is_empty() || part.contains('/') {
        return Err(Refused::NotFound);
    }
    let dir = dir_of(state, who, upload);
    match (req.method().as_str(), part) {
        ("MKCOL", "") => {
            tokio::fs::create_dir_all(parts_dir(state)).await?;
            match tokio::fs::create_dir(&dir).await {
                Ok(()) => Ok(StatusCode::CREATED.into_response()),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    Err(Refused::Status(StatusCode::METHOD_NOT_ALLOWED, "it is there already"))
                }
                Err(e) => Err(e.into()),
            }
        }
        ("DELETE", "") => match tokio::fs::remove_dir_all(&dir).await {
            Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Refused::NotFound),
            Err(e) => Err(e.into()),
        },
        ("PUT", part) if !part.is_empty() => put_part(state, &dir, part, req).await,
        ("MOVE", ".file") => join(state, who, &dir, req).await,
        _ => Err(Refused::Status(StatusCode::METHOD_NOT_ALLOWED, "not possible here")),
    }
}

/// One part, named `<first byte>-<last byte>`.
async fn put_part(state: &AppState, dir: &Path, part: &str, req: Request) -> Result<Response, Refused> {
    let start: u64 = part.split('-').next().and_then(|s| s.parse().ok()).ok_or(Refused::Bad("a part is named by where it begins"))?;
    if !tokio::fs::try_exists(dir).await? {
        return Err(Refused::NotFound);
    }
    let length: Option<i64> = header_text(req.headers(), "content-length").and_then(|l| l.parse().ok());
    // Within the limits before the part is taken, since parts are on the
    // disk long before the file is complete.
    let limit = state.limits.max_file_bytes;
    let others: u64 = parts(dir).await?.iter().filter(|p| p.0 != start).map(|p| p.1).sum();
    let mut room = limit.saturating_sub_unsigned(others);
    if room <= 0 || length.is_some_and(|l| l > room) {
        return Err(UploadError::TooLarge.into());
    }
    if let Some(quota) = state.limits.quota_bytes {
        let left = (quota - crate::db::used_bytes(&state.pool).await?).saturating_sub_unsigned(waiting_bytes(state).await?);
        if left <= 0 || length.is_some_and(|l| l > left) {
            return Err(UploadError::OverQuota.into());
        }
        room = room.min(left);
    }
    let staged = stage_stream(req.into_body().into_data_stream(), room).await.map_err(stage_error)?;
    if length.is_some_and(|l| l != staged.size) {
        return Err(Refused::Bad("the part is not complete"));
    }
    // On the same disk, so a part is there completely or not at all.
    match tokio::fs::rename(&staged.path, dir.join(start.to_string())).await {
        Ok(()) => Ok(StatusCode::CREATED.into_response()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(Refused::NotFound),
        Err(e) => Err(e.into()),
    }
}

/// All parts are there: make them the file at the destination.
async fn join(state: &AppState, who: &Who, dir: &Path, req: Request) -> Result<Response, Refused> {
    let headers = req.headers();
    let to = destination(headers, who)?;
    let running = Running::start(&state.pool, who, &to).await?;
    let parts = match parts(dir).await {
        Ok(parts) => parts,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Refused::NotFound),
        Err(e) => return Err(e.into()),
    };
    let mut end = 0;
    for (start, size, _) in &parts {
        if *start != end {
            return Err(Refused::Bad("a part is missing"));
        }
        end += size;
    }
    if header_text(headers, "oc-total-length").and_then(|l| l.parse::<u64>().ok()).is_some_and(|l| l != end) {
        return Err(Refused::Bad("a part is missing"));
    }
    db::check_put(&state.pool, who, &to, None).await?;
    let content = futures::stream::iter(parts.into_iter().map(|p| p.2))
        .then(tokio::fs::File::open)
        .map_ok(|file| {
            futures::stream::try_unfold(file, |mut file| async move {
                let mut chunk = bytes::BytesMut::with_capacity(256 * 1024);
                let n = tokio::io::AsyncReadExt::read_buf(&mut file, &mut chunk).await?;
                Ok::<_, std::io::Error>((n > 0).then(|| (chunk.freeze(), file)))
            })
        })
        .try_flatten();
    let staged = stage_stream(Box::pin(content), state.limits.max_file_bytes).await.map_err(stage_error)?;
    let resp = finish(state, who, &to, &staged, headers, running).await?;
    if let Err(e) = tokio::fs::remove_dir_all(dir).await {
        tracing::warn!("removing the parts of a finished upload failed: {e}");
    }
    Ok(resp)
}

/// Remove what is left of uploads nobody finished within a day.
pub async fn clean_up(state: &AppState) -> anyhow::Result<()> {
    db::forget_uploads(&state.pool).await?;
    clean_up_parts(state, SystemTime::now() - KEEP).await?;
    Ok(())
}

pub async fn clean_up_parts(state: &AppState, before: SystemTime) -> std::io::Result<usize> {
    let mut gone = 0;
    let Ok(mut dirs) = tokio::fs::read_dir(parts_dir(state)).await else { return Ok(0) };
    while let Some(d) = dirs.next_entry().await? {
        // The folder's own time: when a part was last added.
        if d.metadata().await?.modified()? < before {
            tokio::fs::remove_dir_all(d.path()).await?;
            gone += 1;
        }
    }
    Ok(gone)
}
