//! Reading: lists and contents.

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tiny_core::web::html_escape;
use tiny_files_api::{FileMeta, Folder};

use super::db::{find, Item};
use super::{header_text, href, multistatus, Refused, Who};
use crate::{db, AppState};

/// `Mon, 02 Jan 2006 15:04:05 GMT`, from a time as we store it.
fn http_date(stored: &str) -> Result<String, Refused> {
    let at: jiff::Timestamp = stored.parse().map_err(|e| Refused::Failed(format!("stored time {stored}: {e}")))?;
    Ok(at.strftime("%a, %d %b %Y %H:%M:%S GMT").to_string())
}

fn entry(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
        html_escape(href)
    )
}

fn file_entry(who: &Who, path: &[String], f: &FileMeta) -> Result<String, Refused> {
    let mut props = format!(
        "<d:displayname>{}</d:displayname><d:getlastmodified>{}</d:getlastmodified><d:getcontentlength>{}</d:getcontentlength>\
         <d:getcontenttype>{}</d:getcontenttype><d:getetag>&quot;{}&quot;</d:getetag><d:resourcetype/><oc:permissions>RGDNVW</oc:permissions>",
        html_escape(&f.name),
        http_date(&f.modified_at)?,
        f.size,
        html_escape(&f.content_type),
        f.sha256,
    );
    if let Some(sha1) = &f.sha1 {
        props += &format!("<oc:checksums><oc:checksum>SHA1:{sha1}</oc:checksum></oc:checksums>");
    }
    Ok(entry(&href(who, path, false), &props))
}

/// `None`: the top level.
fn folder_entry(who: &Who, path: &[String], f: Option<&Folder>, more: &str) -> Result<String, Refused> {
    let (name, at) = f.map_or(("", "1970-01-01T00:00:00Z"), |f| (&f.name, &f.created_at));
    let props = format!(
        "<d:displayname>{}</d:displayname><d:getlastmodified>{}</d:getlastmodified><d:resourcetype><d:collection/></d:resourcetype>\
         <oc:permissions>RGDNVCK</oc:permissions>{more}",
        html_escape(name),
        http_date(at)?,
    );
    Ok(entry(&href(who, path, true), &props))
}

/// The properties of a file or folder, and with `Depth: 1` of what is in
/// it. Everything is read, in one transaction, before the answer begins:
/// a client takes a list that is shorter than it should be for files that
/// were deleted, and deletes them on the computer (S7).
pub async fn propfind(state: &AppState, who: &Who, path: &[String], headers: &HeaderMap) -> Result<Response, Refused> {
    let children = match header_text(headers, "depth") {
        Some("0") => false,
        Some("1") => true,
        _ => return Err(Refused::Forbidden("ask with Depth 0 or 1")),
    };
    let mut tx = state.pool.begin().await?;
    let tree = crate::access::load_on(&mut tx).await?;
    let item = find(&mut tx, &tree, who, path).await?.ok_or(Refused::NotFound)?;
    let mut out = String::new();
    let folder = match item {
        Item::File(id) => {
            out += &file_entry(who, path, &db::get_file(&mut *tx, id).await?)?;
            return Ok(multistatus(&out));
        }
        Item::Folder(id) => id,
    };
    // Asked for by itself only: adding up all contents takes a while.
    let quota = if children {
        String::new()
    } else {
        let used = db::used_bytes(&mut *tx).await?;
        let left = state.limits.quota_bytes.map(|q| (q - used).max(0));
        format!("<d:quota-used-bytes>{used}</d:quota-used-bytes>")
            + &left.map(|l| format!("<d:quota-available-bytes>{l}</d:quota-available-bytes>")).unwrap_or_default()
    };
    let this = match folder {
        Some(id) => Some(db::get_folder(&mut *tx, id).await?),
        None => None,
    };
    out += &folder_entry(who, path, this.as_ref(), &quota)?;
    if children {
        let below = |name: &str| [path, &[name.to_string()]].concat();
        for f in db::child_folders(&mut *tx, folder).await?.iter().filter(|f| tree.visible(&who.viewer, Some(f.id))) {
            out += &folder_entry(who, &below(&f.name), Some(f), "")?;
        }
        for f in db::files_in(&mut *tx, folder).await? {
            out += &file_entry(who, &below(&f.name), &f)?;
        }
    }
    Ok(multistatus(&out))
}

/// The file at `path`; a folder has no content.
async fn file_at(state: &AppState, who: &Who, path: &[String]) -> Result<FileMeta, Refused> {
    let mut tx = state.pool.begin().await?;
    let tree = crate::access::load_on(&mut tx).await?;
    match find(&mut tx, &tree, who, path).await? {
        Some(Item::File(id)) => Ok(db::get_file(&mut *tx, id).await?),
        Some(Item::Folder(_)) => Err(Refused::Status(StatusCode::METHOD_NOT_ALLOWED, "a folder has no content")),
        None => Err(Refused::NotFound),
    }
}

/// One range of `size` bytes from a `Range` header: `None` when there is
/// none we serve (then all of it goes out), `Err` when it lies outside.
fn range(header: Option<&str>, size: u64) -> Result<Option<std::ops::Range<u64>>, ()> {
    let Some((first, last)) = header.and_then(|h| h.strip_prefix("bytes=")).filter(|s| !s.contains(',')).and_then(|s| s.split_once('-'))
    else {
        return Ok(None);
    };
    let number = |s: &str| s.trim().parse::<u64>().ok();
    let range = match (number(first), number(last)) {
        (Some(from), None) if last.trim().is_empty() => from..size,
        (Some(from), Some(to)) if from <= to => from..to.saturating_add(1).min(size),
        (None, Some(n)) if first.trim().is_empty() => size.saturating_sub(n)..size,
        _ => return Ok(None),
    };
    if range.start < range.end {
        Ok(Some(range))
    } else {
        Err(())
    }
}

pub async fn get(state: &AppState, who: &Who, path: &[String], headers: &HeaderMap, content: bool) -> Result<Response, Refused> {
    let file = file_at(state, who, path).await?;
    let size = file.size as u64;
    let unreadable = |e: object_store::Error| Refused::Failed(format!("blob {} of file {} unreadable: {e}", file.sha256, file.id));
    let mut resp = match range(header_text(headers, "range"), size) {
        Err(()) => {
            let mut resp = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            resp.headers_mut().insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes */{size}")).expect("digits"));
            return Ok(resp);
        }
        Ok(Some(r)) => {
            let body = if content {
                Body::from_stream(state.store.get_range(&file.sha256, r.clone()).await.map_err(unreadable)?)
            } else {
                Body::empty()
            };
            let mut resp = Response::new(body);
            *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
            let h = resp.headers_mut();
            h.insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {}-{}/{size}", r.start, r.end - 1)).expect("digits"));
            h.insert(header::CONTENT_LENGTH, HeaderValue::from(r.end - r.start));
            resp
        }
        Ok(None) => {
            let body = if content { Body::from_stream(state.store.get(&file.sha256).await.map_err(unreadable)?) } else { Body::empty() };
            let mut resp = Response::new(body);
            resp.headers_mut().insert(header::CONTENT_LENGTH, HeaderValue::from(size));
            resp
        }
    };
    let h = resp.headers_mut();
    // Never shown by a browser that got here: a download, and nothing in
    // it may run (as `api::content_response`).
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    for (name, value) in [(header::ETAG, format!("\"{}\"", file.sha256)), (header::LAST_MODIFIED, http_date(&file.modified_at)?)] {
        if let Ok(v) = HeaderValue::from_str(&value) {
            h.insert(name, v);
        }
    }
    Ok(resp)
}

/// `PATCH` with `X-Recalculate-Hash`: the file's SHA-1, computed now for
/// a content from before we kept it (ADR 81).
pub async fn checksum(state: &AppState, who: &Who, path: &[String]) -> Result<Response, Refused> {
    let file = file_at(state, who, path).await?;
    let sha1 = match file.sha1 {
        Some(sha1) => sha1,
        None => {
            let unreadable = |e: object_store::Error| Refused::Failed(format!("blob {}: {e}", file.sha256));
            let sha1 = crate::upload::sha1_of(state.store.get(&file.sha256).await.map_err(unreadable)?).await.map_err(unreadable)?;
            crate::db::set_sha1(&state.pool, &file.sha256, &sha1).await?;
            sha1
        }
    };
    let mut resp = StatusCode::NO_CONTENT.into_response();
    resp.headers_mut().insert("oc-checksum", HeaderValue::from_str(&format!("SHA1:{sha1}")).expect("hex"));
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_ranges() {
        assert_eq!(http_date("2026-12-07T09:05:03.250Z").unwrap(), "Mon, 07 Dec 2026 09:05:03 GMT");
        assert_eq!(range(None, 10), Ok(None));
        assert_eq!(range(Some("bytes=2-4"), 10), Ok(Some(2..5)));
        assert_eq!(range(Some("bytes=2-"), 10), Ok(Some(2..10)));
        assert_eq!(range(Some("bytes=-3"), 10), Ok(Some(7..10)));
        assert_eq!(range(Some("bytes=5-99"), 10), Ok(Some(5..10)));
        assert_eq!(range(Some("bytes=10-"), 10), Err(()));
        assert_eq!(range(Some("bytes=0-1,4-5"), 10), Ok(None));
        assert_eq!(range(Some("bytes=x-5"), 10), Ok(None));
    }
}
