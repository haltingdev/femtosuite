//! Writing: uploads in one piece, folders, moves, deletes.

use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tiny_core::web::html_escape;

use super::db::{self, Content, Deleted, Item, Mkcol, Put, Running};
use super::{destination, header_text, href, multistatus, Refused, Who};
use crate::service::{self, UploadError};
use crate::upload::{stage_stream, StageError, Staged};
use crate::AppState;

/// One audit line: who, and with which device.
macro_rules! audit {
    ($who:expr, $event:literal, $($rest:tt)*) => {
        tracing::info!(target: "audit", log = "audit", event = $event, $($rest)*, by = %$who.label, device_id = $who.device_id, device = %$who.device)
    };
}

pub fn stage_error(e: StageError) -> Refused {
    Refused::Upload(match e {
        StageError::TooLarge => UploadError::TooLarge,
        StageError::Read(m) => UploadError::Read(m),
        StageError::Io(e) => UploadError::Store(e.into()),
    })
}

fn number(headers: &HeaderMap, name: &str) -> Option<i64> {
    header_text(headers, name)?.parse().ok()
}

/// The SHA-1 the client computed, if it sent one.
fn claimed_sha1(headers: &HeaderMap) -> Option<&str> {
    header_text(headers, "oc-checksum")?.split_whitespace().find_map(|c| c.strip_prefix("SHA1:"))
}

/// When the file was changed on the computer, as we store it.
async fn modified(state: &AppState, headers: &HeaderMap) -> Result<Option<String>, Refused> {
    match number(headers, "x-oc-mtime") {
        Some(seconds) => Ok(db::stored_time(&state.pool, seconds).await?),
        None => Ok(None),
    }
}

/// `PUT`: the whole content in one request.
pub async fn put(state: &AppState, who: &Who, path: Vec<String>, req: Request) -> Result<Response, Refused> {
    // First of all: whatever goes wrong from here on, the delete that
    // follows must not hit the file that is there (S10).
    let running = Running::start(&state.pool, who, &path).await?;
    let (parts, body) = req.into_parts();
    let headers = parts.headers;
    let length = number(&headers, "content-length");
    if length.is_some_and(|l| l > state.limits.max_file_bytes) {
        return Err(UploadError::TooLarge.into());
    }
    db::check_put(&state.pool, who, &path, claimed_sha1(&headers)).await?;
    let staged = stage_stream(body.into_data_stream(), state.limits.max_file_bytes).await.map_err(stage_error)?;
    if length.is_some_and(|l| l != staged.size) {
        return Err(Refused::Bad("the upload is not complete"));
    }
    finish(state, who, &path, &staged, &headers, running).await
}

/// A complete content on our disk becomes the file at `path`.
pub async fn finish(
    state: &AppState,
    who: &Who,
    path: &[String],
    staged: &Staged,
    headers: &HeaderMap,
    running: Running,
) -> Result<Response, Refused> {
    if claimed_sha1(headers).is_some_and(|c| !c.eq_ignore_ascii_case(&staged.sha1)) {
        return Err(Refused::Bad("the content does not match its checksum"));
    }
    let modified = modified(state, headers).await?;
    service::keep(state, staged).await?;
    let done = db::put(&state.pool, who, path, &Content::of(staged, modified.as_deref())).await?;
    service::ensure_blob(state, staged).await?;
    running.done().await?;
    let size = staged.size;
    let status = match done {
        Put::Added(id) => {
            audit!(who, "file.uploaded", file_id = id, size);
            StatusCode::CREATED
        }
        Put::Version(id, version) => {
            audit!(who, "file.version_added", file_id = id, version, size);
            StatusCode::NO_CONTENT
        }
        Put::Renamed(id) => {
            audit!(who, "file.renamed", file_id = id);
            StatusCode::NO_CONTENT
        }
        Put::Unchanged(_) => StatusCode::NO_CONTENT,
    };
    let mut resp = status.into_response();
    let h = resp.headers_mut();
    if modified.is_some() {
        h.insert("x-oc-mtime", HeaderValue::from_static("accepted"));
    }
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{}\"", staged.sha256)) {
        h.insert(header::ETAG, etag);
    }
    Ok(resp)
}

pub async fn mkcol(state: &AppState, who: &Who, path: &[String]) -> Result<Response, Refused> {
    match db::mkcol(&state.pool, who, path).await? {
        Mkcol::Created(id) => audit!(who, "folder.created", folder_id = id),
        Mkcol::Renamed(id) => audit!(who, "folder.renamed", folder_id = id),
    }
    Ok(StatusCode::CREATED.into_response())
}

pub async fn delete(state: &AppState, who: &Who, path: &[String]) -> Result<Response, Refused> {
    match db::delete(&state.pool, who, path).await? {
        Deleted::Ignored => {
            tracing::debug!(device_id = who.device_id, "sync: a delete after a failed upload or a renaming was not carried out")
        }
        Deleted::FileTrashed(id) => audit!(who, "file.trashed", file_id = id),
        Deleted::FolderTrashed(id, files) => audit!(who, "folder.trashed", folder_id = id, files),
        Deleted::FileMoved(id) => audit!(who, "file.moved", file_id = id),
        Deleted::FolderMoved(id) => audit!(who, "folder.moved", folder_id = id),
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `MOVE` and `COPY`.
pub async fn relocate(state: &AppState, who: &Who, from: &[String], req: Request) -> Result<Response, Refused> {
    let to = destination(req.headers(), who)?;
    let overwrite = header_text(req.headers(), "overwrite").is_none_or(|o| !o.eq_ignore_ascii_case("f"));
    if req.method().as_str() == "COPY" {
        let done = db::copy(&state.pool, who, from, &to, overwrite).await?;
        return Ok(match done {
            Put::Added(id) => {
                audit!(who, "file.uploaded", file_id = id);
                StatusCode::CREATED
            }
            Put::Version(id, version) => {
                audit!(who, "file.version_added", file_id = id, version);
                StatusCode::NO_CONTENT
            }
            Put::Renamed(_) | Put::Unchanged(_) => StatusCode::NO_CONTENT,
        }
        .into_response());
    }
    let (item, replaced) = db::relocate(&state.pool, who, from, &to, overwrite).await?;
    match item {
        Item::File(id) => audit!(who, "file.moved", file_id = id, replaced),
        Item::Folder(id) => audit!(who, "folder.moved", folder_id = id, replaced),
    }
    Ok(if replaced { StatusCode::NO_CONTENT } else { StatusCode::CREATED }.into_response())
}

/// `PROPPATCH`: the one property that can be set is a file's time.
pub async fn proppatch(state: &AppState, who: &Who, path: &[String], req: Request) -> Result<Response, Refused> {
    let body = axum::body::to_bytes(req.into_body(), 64 * 1024).await.map_err(|_| Refused::Bad("the request is too long"))?;
    let seconds = last_modified(&String::from_utf8_lossy(&body)).ok_or(Refused::Forbidden("only lastmodified can be set"))?;
    let at = db::stored_time(&state.pool, seconds).await?.ok_or(Refused::Bad("not a time"))?;
    let status = if db::touch(&state.pool, who, path, &at).await? { "200 OK" } else { "403 Forbidden" };
    Ok(multistatus(&format!(
        "<d:response><d:href>{}</d:href><d:propstat><d:prop><d:lastmodified/></d:prop><d:status>HTTP/1.1 {status}</d:status></d:propstat></d:response>",
        html_escape(&href(who, path, false))
    )))
}

/// The seconds in `<lastmodified …>1700000000</lastmodified>`, with any
/// namespace prefix. All we need of the body, so no XML parser for it.
fn last_modified(xml: &str) -> Option<i64> {
    for (at, _) in xml.match_indices("lastmodified") {
        let before = xml[..at].rfind('<').map(|lt| &xml[lt + 1..at])?;
        let opens = before.is_empty() || (before.ends_with(':') && before[..before.len() - 1].chars().all(char::is_alphanumeric));
        let rest = &xml[at + "lastmodified".len()..];
        if let (true, Some(gt)) = (opens, rest.find('>')) {
            return rest[gt + 1..].split('<').next()?.trim().parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_in_a_proppatch() {
        let rclone = r#"<?xml version="1.0"?><D:propertyupdate xmlns:D="DAV:"><D:set><D:prop><lastmodified xmlns="DAV:">1700000000</lastmodified></D:prop></D:set></D:propertyupdate>"#;
        assert_eq!(last_modified(rclone), Some(1_700_000_000));
        assert_eq!(last_modified("<d:lastmodified>12</d:lastmodified>"), Some(12));
        assert_eq!(last_modified("<d:lastmodified>soon</d:lastmodified>"), None);
        assert_eq!(last_modified("<x>lastmodified</x>"), None);
        assert_eq!(last_modified("lastmodified"), None);
    }
}
