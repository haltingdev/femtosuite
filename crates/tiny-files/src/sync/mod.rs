//! Folder sync for desktop apps (ADR 84): the part of Nextcloud's
//! interface that rclone's `webdav` (`vendor = nextcloud`) and the apps
//! built on it use. The reference client is DriveCraft.
//!
//! - Sign-in: `POST /index.php/login/v2`, `/login/v2/poll` (Nextcloud's
//!   Login Flow v2). The person approves on tiny-auth's page.
//! - `/ocs/v2.php/cloud/user`: whose password this is.
//! - Files: `/remote.php/dav/files/<user id>/…`, WebDAV.
//! - Large files: `/remote.php/dav/uploads/<user id>/…`, in parts.
//!
//! Everything but the sign-in takes a device password (ADR 83) and
//! nothing else; a session cookie means nothing here.

mod db;
mod listing;
mod uploads;
mod write;

use axum::body::Body;
use axum::extract::{Form, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde_json::json;
use tiny_auth_client::api::DEVICE_PURPOSE_FILES;
use tiny_auth_client::{Caller, DeviceRefusal};
use tiny_core::access::Viewer;
use tiny_core::client_addr::ClientAddr;
use unicode_normalization::UnicodeNormalization;

use crate::db::PlaceError;
use crate::service::UploadError;
use crate::AppState;
pub use uploads::{clean_up, clean_up_parts};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/index.php/login/v2", post(start))
        .route("/login/v2/flow/{token}", get(to_approval))
        .route("/login/v2/poll", post(poll))
        .route("/ocs/v2.php/cloud/user", get(user))
        .route("/remote.php/dav/{*path}", any(dav))
}

/// Where this app is reached from outside.
pub(crate) fn public_url() -> String {
    tiny_core::config::suite_apps().into_iter().find(|a| a.id == "files").map(|a| a.public_url).unwrap_or_default()
}

// ---- Sign-in ----

/// A program asks to be let in; its name is what it calls itself.
async fn start(State(state): State<AppState>, ClientAddr(client): ClientAddr, headers: HeaderMap) -> Response {
    let name = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or_default();
    match state.auth.request_device(DEVICE_PURPOSE_FILES, name, &client).await {
        Ok(request) => {
            let base = public_url();
            // Our own address, as with Nextcloud: some programs only open
            // a page of the server they were given.
            Json(json!({
                "poll": { "token": request.poll_token, "endpoint": format!("{base}/login/v2/poll") },
                "login": format!("{base}/login/v2/flow/{}", request.page_token),
            }))
            .into_response()
        }
        Err(e) => refused(e).into_response(),
    }
}

/// On to tiny-auth, where the person is signed in.
async fn to_approval(State(state): State<AppState>, Path(token): Path<String>) -> Response {
    if !state.auth.is_enabled() || !tiny_core::security::is_token_shaped(&token) {
        return StatusCode::NOT_FOUND.into_response();
    }
    Redirect::to(&state.auth.device_page(&token)).into_response()
}

#[derive(serde::Deserialize)]
struct PollForm {
    token: String,
}

/// The program's password once the person approved; 404 until then.
async fn poll(State(state): State<AppState>, Form(form): Form<PollForm>) -> Response {
    match state.auth.redeem_device(&form.token).await {
        Ok(grant) => {
            let body = json!({ "server": public_url(), "loginName": grant.email, "appPassword": grant.password });
            ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
        }
        Err(DeviceRefusal::Unknown) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => refused(e).into_response(),
    }
}

/// Who the password belongs to; the id is part of the addresses below.
async fn user(State(state): State<AppState>, ClientAddr(client): ClientAddr, headers: HeaderMap) -> Response {
    match sign_in(&state, &headers, &client).await {
        Ok(who) => Json(json!({ "ocs": {
            "meta": { "status": "ok", "statuscode": 200, "message": "OK" },
            "data": { "id": who.user_id.to_string(), "display-name": who.label, "email": who.label },
        }}))
        .into_response(),
        Err(e) => e.into_response(),
    }
}

/// Who is calling, and with which device.
pub(crate) struct Who {
    user_id: i64,
    label: String,
    device_id: i64,
    device: String,
    viewer: Viewer,
}

fn refused(e: DeviceRefusal) -> Refused {
    match e {
        DeviceRefusal::Unknown => Refused::SignIn,
        DeviceRefusal::Throttled => Refused::Throttled,
        DeviceRefusal::Unavailable => Refused::Unavailable,
    }
}

/// The device password from `Authorization: Basic`. The name before it is
/// ignored: the password alone says whose it is.
fn device_password(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, encoded) = value.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let decoded = String::from_utf8(base64::engine::general_purpose::STANDARD.decode(encoded.trim()).ok()?).ok()?;
    decoded.split_once(':').map(|(_, password)| password.to_string())
}

async fn sign_in(state: &AppState, headers: &HeaderMap, client: &str) -> Result<Who, Refused> {
    if !state.auth.is_enabled() {
        return Err(Refused::Unavailable);
    }
    let password = device_password(headers).ok_or(Refused::SignIn)?;
    let device = state.auth.check_device(DEVICE_PURPOSE_FILES, &password, client).await.map_err(refused)?;
    // Members only (plan files-sync.md, S8): a member who became a guest
    // keeps the device in the list, and it opens nothing.
    if device.user.is_guest() {
        return Err(Refused::Forbidden("folder sync is not available to guests"));
    }
    let (user_id, caller) = (device.user.id, Caller::User(device.user));
    Ok(Who { user_id, label: caller.label(), device_id: device.device_id, device: device.device_name, viewer: caller.viewer() })
}

// ---- Refusals ----

/// Why a call was not carried out. A client must be able to tell "it is
/// not there" from "I can't say", so an error on our side is never a 404
/// or an empty list (S7).
#[derive(Debug)]
pub(crate) enum Refused {
    SignIn,
    Throttled,
    Unavailable,
    Forbidden(&'static str),
    NotFound,
    /// The folder it belongs in is not there.
    NoParent,
    /// It can't be done to what is there: 409.
    Conflict(&'static str),
    /// What the client sent is wrong: 400.
    Bad(&'static str),
    Status(StatusCode, &'static str),
    Upload(UploadError),
    Failed(String),
}

impl From<sqlx::Error> for Refused {
    fn from(e: sqlx::Error) -> Self {
        if crate::db::is_locked_error(&e) {
            return Refused::Conflict("the file is locked");
        }
        Refused::Failed(e.to_string())
    }
}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Failed(e.to_string())
    }
}

impl From<UploadError> for Refused {
    fn from(e: UploadError) -> Self {
        Refused::Upload(e)
    }
}

impl From<PlaceError> for Refused {
    fn from(e: PlaceError) -> Self {
        match e {
            PlaceError::Taken => Refused::Conflict("the name is in use in this folder"),
            PlaceError::IntoItself => Refused::Conflict("a folder can't go into itself"),
            PlaceError::ParentInTrash => Refused::NoParent,
            PlaceError::HoldsHidden => Refused::Forbidden("it holds a folder you can't see"),
            PlaceError::Db(sqlx::Error::RowNotFound) => Refused::NotFound,
            PlaceError::Db(e) => e.into(),
        }
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        use StatusCode as S;
        let (status, text) = match self {
            Refused::SignIn => {
                let ask = [(header::WWW_AUTHENTICATE, "Basic realm=\"tiny files\", charset=\"UTF-8\"")];
                return (S::UNAUTHORIZED, ask, "sign in with a device password").into_response();
            }
            Refused::Throttled => return (S::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "300")], "too many attempts").into_response(),
            Refused::Unavailable => (S::SERVICE_UNAVAILABLE, "sign-in is not available right now"),
            Refused::Forbidden(why) => (S::FORBIDDEN, why),
            Refused::NotFound => (S::NOT_FOUND, "not found"),
            Refused::NoParent => (S::CONFLICT, "the folder it belongs in is not there"),
            Refused::Conflict(why) => (S::CONFLICT, why),
            Refused::Bad(why) => (S::BAD_REQUEST, why),
            Refused::Status(status, why) => (status, why),
            Refused::Upload(UploadError::TooLarge) => (S::PAYLOAD_TOO_LARGE, "the file is larger than this server takes"),
            Refused::Upload(UploadError::OverQuota) => (S::INSUFFICIENT_STORAGE, "the storage is full"),
            Refused::Upload(UploadError::Read(e)) => {
                tracing::info!("sync: an upload broke off: {e}");
                (S::BAD_REQUEST, "the upload broke off")
            }
            Refused::Upload(e) => {
                tracing::error!("sync: storing an upload failed: {e:?}");
                (S::INTERNAL_SERVER_ERROR, "it could not be stored")
            }
            Refused::Failed(e) => {
                tracing::error!("sync: {e}");
                (S::INTERNAL_SERVER_ERROR, "an error on the server")
            }
        };
        (status, text).into_response()
    }
}

// ---- WebDAV ----

/// The names on the way to a file or folder, from the top level down;
/// empty: the top level itself. In the composed Unicode form, which macOS
/// clients don't send.
type Names = Vec<String>;

/// The path inside a person's `files` or `uploads`, from an address below
/// `/remote.php/dav/`. `None` for anything else.
fn split_address<'a>(path: &'a str, area: &str, user_id: i64) -> Option<&'a str> {
    let rest = path.strip_prefix("/remote.php/dav/")?.strip_prefix(area)?.strip_prefix('/')?;
    let (user, rest) = rest.split_once('/').unwrap_or((rest, ""));
    (user == user_id.to_string()).then_some(rest)
}

fn names(path: &str) -> Result<Names, Refused> {
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(|s| Ok(percent_decode(s).ok_or(Refused::Bad("the address is not UTF-8"))?.nfc().collect()))
        .collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut at = 0;
    while at < b.len() {
        let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
        match (b[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                at += 3;
            }
            (c, ..) => {
                out.push(c);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(str::trim).filter(|v| !v.is_empty())
}

/// Where a `MOVE` or `COPY` goes: a full address or a path, of the same
/// person's files.
fn destination(headers: &HeaderMap, who: &Who) -> Result<Names, Refused> {
    let raw = header_text(headers, "destination").ok_or(Refused::Bad("no destination"))?;
    let path = match raw.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("/", |at| &rest[at..]),
        None => raw,
    };
    names(split_address(path, "files", who.user_id).ok_or(Refused::Status(StatusCode::BAD_GATEWAY, "not in your files"))?)
}

async fn dav(State(state): State<AppState>, ClientAddr(client): ClientAddr, req: Request) -> Response {
    let who = match sign_in(&state, req.headers(), &client).await {
        Ok(who) => who,
        Err(e) => return e.into_response(),
    };
    let path = req.uri().path().to_string();
    let done = if let Some(rest) = split_address(&path, "files", who.user_id) {
        match names(rest) {
            Ok(names) => files(&state, &who, names, req).await,
            Err(e) => Err(e),
        }
    } else if let Some(rest) = split_address(&path, "uploads", who.user_id) {
        uploads::handle(&state, &who, rest, req).await
    } else {
        Err(Refused::NotFound)
    };
    done.unwrap_or_else(Refused::into_response)
}

const METHODS: &str = "OPTIONS, PROPFIND, PROPPATCH, GET, HEAD, PUT, PATCH, DELETE, MKCOL, MOVE, COPY";

async fn files(state: &AppState, who: &Who, path: Names, req: Request) -> Result<Response, Refused> {
    match req.method().as_str() {
        "OPTIONS" => {
            let mut resp = StatusCode::OK.into_response();
            resp.headers_mut().insert("dav", HeaderValue::from_static("1"));
            resp.headers_mut().insert(header::ALLOW, HeaderValue::from_static(METHODS));
            Ok(resp)
        }
        "PROPFIND" => listing::propfind(state, who, &path, req.headers()).await,
        "GET" => listing::get(state, who, &path, req.headers(), true).await,
        "HEAD" => listing::get(state, who, &path, req.headers(), false).await,
        "PUT" => write::put(state, who, path, req).await,
        "MKCOL" => write::mkcol(state, who, &path).await,
        "DELETE" => write::delete(state, who, &path).await,
        "MOVE" | "COPY" => write::relocate(state, who, &path, req).await,
        "PROPPATCH" => write::proppatch(state, who, &path, req).await,
        "PATCH" if req.headers().contains_key("x-recalculate-hash") => listing::checksum(state, who, &path).await,
        _ => {
            let mut resp = StatusCode::METHOD_NOT_ALLOWED.into_response();
            resp.headers_mut().insert(header::ALLOW, HeaderValue::from_static(METHODS));
            Ok(resp)
        }
    }
}

/// A small XML answer.
fn multistatus(body: &str) -> Response {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<d:multistatus xmlns:d=\"DAV:\" xmlns:oc=\"http://owncloud.org/ns\">{body}</d:multistatus>"
    );
    let mut resp = Response::new(Body::from(xml));
    *resp.status_mut() = StatusCode::MULTI_STATUS;
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/xml; charset=utf-8"));
    resp
}

/// The address of a path in a person's files.
fn href(who: &Who, path: &[String], folder: bool) -> String {
    let mut out = format!("/remote.php/dav/files/{}", who.user_id);
    for name in path {
        out.push('/');
        out.push_str(&tiny_core::web::urlencode(name));
    }
    if folder {
        out.push('/');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        assert_eq!(split_address("/remote.php/dav/files/7/a/b", "files", 7), Some("a/b"));
        assert_eq!(split_address("/remote.php/dav/files/7", "files", 7), Some(""));
        assert_eq!(split_address("/remote.php/dav/files/70/a", "files", 7), None);
        assert_eq!(split_address("/remote.php/dav/uploads/7/a", "files", 7), None);
        assert_eq!(names("Mu%CC%88ller//100%25%20%zz/").unwrap(), ["M\u{fc}ller", "100% %zz"]);
        assert!(names("%ff").is_err());
    }

    #[test]
    fn only_a_password_in_basic_signs_in() {
        let with = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert("authorization", v.parse().unwrap());
            h.insert("cookie", "tiny_session=abc".parse().unwrap());
            device_password(&h)
        };
        // "vera:se:cret"
        assert_eq!(with("Basic dmVyYTpzZTpjcmV0").as_deref(), Some("se:cret"));
        assert_eq!(with("Bearer dmVyYTpzZTpjcmV0"), None);
        assert_eq!(with("Basic ???"), None);
        assert_eq!(device_password(&HeaderMap::new()), None);
    }
}
