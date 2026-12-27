//! REST API (JSON) mounted under /api/v1.

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Multipart, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use tiny_auth_client::Caller;
use tiny_core::error::{AppError, AppResult};
use tiny_core::health::HealthResponse;
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_files_api::*;

use crate::access::{Reader, Unavailable};
use crate::i18n::tr_en;
use crate::service::{self, UploadError};
use crate::{db, AppState};

/// The caller as stored by the auth middleware, and what they may read.
pub struct CallerExt {
    caller: Option<Caller>,
    reader: Reader,
}

impl<S: Sync> FromRequestParts<S> for CallerExt {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let caller = Caller::from_parts(parts).cloned();
        Ok(Self { reader: Reader::new(caller.as_ref(), &parts.headers), caller })
    }
}

pub fn caller(c: &CallerExt) -> Option<&Caller> {
    c.caller.as_ref()
}

/// Every route needs a signed-in user, another app, or dev mode.
pub fn require_reader(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(Caller::Public) | None => Err(AppError::Unauthorized("authentication required".into())),
        _ => Ok(()),
    }
}

/// Moving to the trash, restoring, attaching and detaching: members
/// (and other apps), not guests.
pub fn require_member(c: &CallerExt) -> AppResult<()> {
    match caller(c) {
        Some(Caller::Public) | None => Err(AppError::Unauthorized("authentication required".into())),
        Some(c) if c.is_guest() => Err(AppError::Forbidden("guests can't do this".into())),
        _ => Ok(()),
    }
}

/// Removing for good (from the trash) needs the `files.delete`
/// capability (admins have it).
pub fn require_delete(c: &CallerExt) -> AppResult<()> {
    tiny_auth_client::require_capability(caller(c), "files.delete")
}

pub fn router(limits: &crate::Limits) -> Router<AppState> {
    // Only the routes that take files (see `Limits::upload_body_bytes`).
    let uploads = DefaultBodyLimit::max(limits.upload_body_bytes());
    Router::new()
        .route("/health", get(health))
        .route("/files", get(list).post(upload).layer(uploads))
        .route("/files/{id}", get(get_file).delete(delete_file))
        .route("/files/{id}/content", get(content))
        .route("/files/{id}/thumbnail", get(thumbnail))
        .route("/files/{id}/move", axum::routing::post(move_file))
        .route("/files/{id}/rename", axum::routing::post(rename_file))
        .route("/files/{id}/versions", get(list_versions).post(upload_version).layer(uploads))
        .route("/files/{id}/versions/{number}/content", get(version_content))
        .route("/files/{id}/versions/{number}/restore", axum::routing::post(restore_version))
        .route("/files/{id}/attachments", get(file_targets))
        .route("/attachments", get(list_attachments).post(attach).delete(detach))
        .route("/attachments/lock", axum::routing::post(lock))
        .route("/trash", get(list_trash))
        .route("/trash/{id}", axum::routing::delete(purge))
        .route("/trash/{id}/restore", axum::routing::post(restore))
        .route("/trash/folders", get(list_trashed_folders))
        .route("/trash/folders/{id}", axum::routing::delete(purge_folder))
        .route("/trash/folders/{id}/restore", axum::routing::post(restore_folder))
        .route("/folders", get(list_folders).post(create_folder))
        .route("/folders/{id}", axum::routing::delete(delete_folder))
        .route("/folders/{id}/rename", axum::routing::post(rename_folder))
        .route("/folders/{id}/move", axum::routing::post(move_folder))
        .route("/folders/{id}/access", axum::routing::put(set_access))
        .route("/usage", get(usage))
        .route("/search", get(search))
        .route("/commands", get(commands))
}

async fn health(draining: tiny_core::serve::Draining) -> impl axum::response::IntoResponse {
    HealthResponse::answer("tiny-files", draining)
}

pub fn not_found(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::RowNotFound => AppError::NotFound("not found".into()),
        e if db::is_locked_error(&e) => conflict("file-locked"),
        other => other.into(),
    }
}

/// 409 with a code that is a message key.
pub fn conflict(code: &str) -> AppError {
    AppError::conflict_coded(code, Vec::new(), tr_en().t(code))
}

/// The caller, or 401.
pub fn signed_in(c: &CallerExt) -> AppResult<&Caller> {
    caller(c).ok_or_else(|| AppError::Unauthorized("authentication required".into()))
}

/// Who is reading, for folder and record access (ADR 37, 62). No
/// caller: nothing.
pub fn reader(c: &CallerExt) -> &Reader {
    &c.reader
}

fn hidden() -> AppError {
    AppError::NotFound("not found".into())
}

impl From<Unavailable> for AppError {
    fn from(_: Unavailable) -> Self {
        AppError::Unavailable(tr_en().t("record-unavailable"))
    }
}

/// 404 unless `reader` may see the file, live or in the trash: by its
/// folder, and a file uploaded to a record also by its records.
async fn check_visible(state: &AppState, reader: &Reader, file: &FileMeta) -> AppResult<()> {
    if !crate::access::load(&state.pool).await?.visible(&reader.viewer, file.folder_id) {
        return Err(hidden());
    }
    if file.attachment_only && !state.records.sees_any(reader, &db::targets_of(&state.pool, file.id).await?).await? {
        return Err(hidden());
    }
    Ok(())
}

/// 404 unless `reader` may read the record: for its list of files, and
/// for attaching to it or detaching from it.
pub async fn check_record(state: &AppState, reader: &Reader, target: &Target) -> AppResult<()> {
    if state.records.sees(reader, target).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("record not found".into()))
    }
}

/// A folder's contents as `reader` may see them, for the API, MCP and
/// the web UI. A hidden folder is a 404. A guest's top level lists the
/// folders shared with them.
pub async fn listing(state: &AppState, reader: &Reader, folder_id: Option<i64>) -> AppResult<Listing> {
    let tree = crate::access::load(&state.pool).await?;
    let with_groups = |mut f: Folder| {
        f.group_ids = tree.own_groups(f.id);
        f
    };
    if folder_id.is_none() && !tree.visible(&reader.viewer, None) {
        let mut folders = Vec::new();
        for id in tree.roots(&reader.viewer) {
            match db::get_folder(&state.pool, id).await {
                Ok(f) => folders.push(with_groups(f)),
                // In the trash.
                Err(sqlx::Error::RowNotFound) => {}
                Err(e) => return Err(e.into()),
            }
        }
        folders.sort_by_key(|f| f.name.to_lowercase());
        return Ok(Listing { folder: None, ancestors: Vec::new(), folders, files: Vec::new() });
    }
    if !tree.visible(&reader.viewer, folder_id) {
        return Err(hidden());
    }
    let (folder, ancestors) = match folder_id {
        Some(id) => (
            Some(with_groups(db::get_folder(&state.pool, id).await.map_err(not_found)?)),
            db::ancestors(&state.pool, id)
                .await?
                .into_iter()
                .filter(|a| tree.visible(&reader.viewer, Some(a.id)))
                .map(with_groups)
                .collect(),
        ),
        None => (None, Vec::new()),
    };
    Ok(Listing {
        folder,
        ancestors,
        folders: db::child_folders(&state.pool, folder_id)
            .await?
            .into_iter()
            .filter(|f| tree.visible(&reader.viewer, Some(f.id)))
            .map(with_groups)
            .collect(),
        files: db::files_in(&state.pool, folder_id).await?,
    })
}

/// A file, if `reader` may see it (see [`check_visible`]); else 404.
pub async fn visible_file(state: &AppState, reader: &Reader, id: i64) -> AppResult<FileMeta> {
    let file = db::get_file(&state.pool, id).await.map_err(not_found)?;
    check_visible(state, reader, &file).await?;
    Ok(file)
}

/// A folder, if `reader` may see it; else 404.
pub async fn visible_folder(state: &AppState, reader: &Reader, id: i64) -> AppResult<Folder> {
    let tree = crate::access::load(&state.pool).await?;
    if !tree.visible(&reader.viewer, Some(id)) {
        return Err(hidden());
    }
    let mut f = db::get_folder(&state.pool, id).await.map_err(not_found)?;
    f.group_ids = tree.own_groups(id);
    Ok(f)
}

async fn list(State(state): State<AppState>, c: CallerExt, Query(p): Query<ListParams>) -> AppResult<Json<Listing>> {
    require_reader(&c)?;
    Ok(Json(listing(&state, reader(&c), p.folder_id).await?))
}

/// The status and English message for an upload error.
pub fn upload_status(e: &UploadError) -> StatusCode {
    match e {
        UploadError::TooLarge | UploadError::OverQuota => StatusCode::PAYLOAD_TOO_LARGE,
        UploadError::GuestsOff => StatusCode::FORBIDDEN,
        UploadError::NoFile | UploadError::Read(_) | UploadError::BadTarget | UploadError::BadTime => StatusCode::BAD_REQUEST,
        UploadError::NoFolder | UploadError::NoSuchFile | UploadError::NoSuchRecord => StatusCode::NOT_FOUND,
        UploadError::RecordUnavailable => StatusCode::SERVICE_UNAVAILABLE,
        UploadError::Unchanged | UploadError::Locked => StatusCode::CONFLICT,
        UploadError::Store(_) | UploadError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// What the upload messages name: the per-file limit and the quota,
/// so a refusal says which limit it was.
pub fn upload_args(state: &AppState, locale: tiny_core::i18n::Locale) -> Vec<(String, String)> {
    let mb = (state.limits.max_file_bytes as f64 / 1e6).round() as i64;
    let quota = state.limits.quota_bytes.map(|q| service::human_size(q, locale)).unwrap_or_default();
    vec![("max".to_string(), format!("{mb} MB")), ("quota".to_string(), quota)]
}

async fn upload(State(state): State<AppState>, c: CallerExt, form: Multipart) -> AppResult<Response> {
    require_reader(&c)?;
    match service::receive(&state, form, reader(&c), &service::author(caller(&c))).await {
        Ok(files) => Ok(Json(files).into_response()),
        Err(e) => Ok(upload_error_response(&state, &e)),
    }
}

async fn get_file(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<FileMeta>> {
    require_reader(&c)?;
    Ok(Json(visible_file(&state, reader(&c), id).await?))
}

async fn content(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = visible_file(&state, reader(&c), id).await?;
    content_response(&state, &file, false).await
}

/// A file keeps its address when it gets a new version, so browsers ask
/// each time whether their copy is current ([`not_modified`]).
const REVALIDATE: &str = "private, no-cache";

/// Answers 304 without the content when the browser's copy
/// (`If-None-Match`) is the one it would get. The handler has run by then,
/// so access is checked every time.
pub async fn not_modified(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let known = req.headers().get(header::IF_NONE_MATCH).cloned();
    let resp = next.run(req).await;
    let (Some(known), Some(etag)) = (known, resp.headers().get(header::ETAG)) else { return resp };
    let same = known.to_str().is_ok_and(|k| k.split(',').any(|t| t.trim().trim_start_matches("W/").as_bytes() == etag.as_bytes()));
    if resp.status() != StatusCode::OK || !same {
        return resp;
    }
    let mut out = StatusCode::NOT_MODIFIED.into_response();
    for name in [header::ETAG, header::CACHE_CONTROL] {
        if let Some(v) = resp.headers().get(&name) {
            out.headers_mut().insert(name, v.clone());
        }
    }
    out
}

/// The file's content. `inline` shows images and PDFs in the browser;
/// anything else is always a download. Never sniffed by the browser,
/// and a strict CSP so nothing in it can run.
pub async fn content_response(state: &AppState, file: &FileMeta, inline: bool) -> AppResult<Response> {
    let stream = state.store.get(&file.sha256).await.map_err(|e| {
        tracing::error!("blob {} of file {} unreadable: {e}", file.sha256, file.id);
        AppError::Internal(anyhow::anyhow!("the file's content could not be read"))
    })?;
    let shown = inline && service::shows_inline(&file.content_type);
    let disposition = format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if shown { "inline" } else { "attachment" },
        file.name.replace(['"', '\\'], "_").chars().filter(char::is_ascii).collect::<String>(),
        tiny_core::web::urlencode(&file.name)
    );
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&file.content_type).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(file.size as u64));
    h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_str(&disposition).unwrap_or(HeaderValue::from_static("attachment")));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; img-src 'self'; style-src 'unsafe-inline'; object-src 'self'; sandbox"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(REVALIDATE));
    h.insert(header::ETAG, HeaderValue::from_str(&format!("\"{}\"", file.sha256)).unwrap());
    Ok(resp)
}

/// To the trash (restorable for `TINY_FILES_TRASH_DAYS`).
async fn delete_file(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_member(&c)?;
    visible_file(&state, reader(&c), id).await?;
    service::trash(&state, id, &service::author(caller(&c))).await.map_err(not_found)?;
    Ok(StatusCode::NO_CONTENT)
}

/// A JPEG thumbnail of an image (404 for other types and pictures that
/// can't be decoded).
pub async fn thumbnail_response(state: &AppState, file: &FileMeta) -> AppResult<Response> {
    let Some(jpeg) = crate::thumb::get(state, &file.sha256, &file.content_type, file.size).await else {
        return Err(hidden());
    };
    let mut resp = Response::new(Body::from(jpeg));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'; sandbox"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(REVALIDATE));
    h.insert(header::ETAG, HeaderValue::from_str(&format!("\"t-{}\"", file.sha256)).unwrap());
    Ok(resp)
}

async fn thumbnail(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = visible_file(&state, reader(&c), id).await?;
    thumbnail_response(&state, &file).await
}

async fn move_file(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<MoveFile>,
) -> AppResult<Json<FileMeta>> {
    require_reader(&c)?;
    Ok(Json(service::move_file(&state, signed_in(&c)?, reader(&c), id, input.folder_id).await?))
}

async fn rename_file(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<Rename>,
) -> AppResult<Json<FileMeta>> {
    require_reader(&c)?;
    Ok(Json(service::rename_file(&state, signed_in(&c)?, reader(&c), id, &input).await?))
}

// ---- Versions ----

async fn list_versions(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<FileVersion>>> {
    require_reader(&c)?;
    visible_file(&state, reader(&c), id).await?;
    Ok(Json(db::versions(&state.pool, id).await?))
}

/// An upload's error as JSON with the status and a stable code.
pub fn upload_error_response(state: &AppState, e: &UploadError) -> Response {
    if let UploadError::Store(err) = e {
        tracing::error!("upload failed: {err:#}");
    }
    let msg = tr_en().t_code(e.code(), &upload_args(state, tiny_core::i18n::Locale::En));
    (upload_status(e), Json(serde_json::json!({ "error": msg, "code": e.code() }))).into_response()
}

async fn upload_version(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>, form: Multipart) -> AppResult<Response> {
    require_reader(&c)?;
    match service::receive_version(&state, form, reader(&c), id, &service::author(caller(&c))).await {
        Ok(file) => Ok(Json(file).into_response()),
        Err(e) => Ok(upload_error_response(&state, &e)),
    }
}

/// The file as it was in version `number` (same name, that content).
pub async fn version_file(state: &AppState, reader: &Reader, id: i64, number: i64) -> AppResult<FileMeta> {
    let file = visible_file(state, reader, id).await?;
    let v = db::get_version(&state.pool, id, number).await.map_err(not_found)?;
    Ok(FileMeta {
        content_type: v.content_type,
        size: v.size,
        sha256: v.sha256,
        sha1: v.sha1,
        modified_at: v.modified_at,
        version: v.number,
        ..file
    })
}

async fn version_content(State(state): State<AppState>, c: CallerExt, Path((id, number)): Path<(i64, i64)>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = version_file(&state, reader(&c), id, number).await?;
    content_response(&state, &file, false).await
}

async fn restore_version(State(state): State<AppState>, c: CallerExt, Path((id, number)): Path<(i64, i64)>) -> AppResult<Response> {
    require_member(&c)?;
    match service::restore_version(&state, reader(&c), id, number, &service::author(caller(&c))).await {
        Ok(file) => Ok(Json(file).into_response()),
        Err(e) => Ok(upload_error_response(&state, &e)),
    }
}

// ---- Attachments ----

fn parse_target(s: &str) -> AppResult<Target> {
    Target::parse(s).map_err(crate::i18n::validation_err)
}

/// The files on a record that `reader` may see; 404 when they may not
/// read the record itself. Its uploads follow the record, documents
/// from a folder their folder.
pub async fn attachments(state: &AppState, reader: &Reader, target: &Target) -> AppResult<Vec<Attachment>> {
    check_record(state, reader, target).await?;
    let tree = crate::access::load(&state.pool).await?;
    Ok(db::attachments_of(&state.pool, target).await?.into_iter().filter(|a| tree.visible(&reader.viewer, a.file.folder_id)).collect())
}

/// Members only: guests can't attach, and the panel on record pages
/// (which other apps may open to guests) then simply isn't shown.
async fn list_attachments(State(state): State<AppState>, c: CallerExt, Query(p): Query<TargetParams>) -> AppResult<Json<Vec<Attachment>>> {
    require_member(&c)?;
    Ok(Json(attachments(&state, reader(&c), &parse_target(&p.target)?).await?))
}

async fn attach(State(state): State<AppState>, c: CallerExt, Json(input): Json<Attach>) -> AppResult<Json<Attachment>> {
    require_member(&c)?;
    let target = input.validate().map_err(crate::i18n::validation_err)?;
    Ok(Json(service::attach(&state, reader(&c), input.file_id, &target, &service::author(caller(&c))).await?))
}

async fn detach(State(state): State<AppState>, c: CallerExt, Query(p): Query<TargetParams>) -> AppResult<StatusCode> {
    require_member(&c)?;
    let target = parse_target(&p.target)?;
    let Some(file_id) = p.file_id else {
        return Err(AppError::BadRequest("file_id is required".into()));
    };
    service::detach(&state, reader(&c), file_id, &target, &service::author(caller(&c))).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// For the suite's apps only (the stack secret, or dev mode): people
/// lock a file by what they do in the record's app.
async fn lock(State(state): State<AppState>, c: CallerExt, Json(input): Json<LockFile>) -> AppResult<Json<FileMeta>> {
    match caller(&c) {
        Some(Caller::Stack | Caller::AuthDisabled) => Ok(Json(service::lock(&state, &input).await?)),
        Some(Caller::User(_)) => Err(AppError::Forbidden("only the suite's apps can lock a file".into())),
        _ => Err(AppError::Unauthorized("authentication required".into())),
    }
}

async fn file_targets(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Vec<Target>>> {
    require_reader(&c)?;
    visible_file(&state, reader(&c), id).await?;
    Ok(Json(db::targets_of(&state.pool, id).await?))
}

// ---- Trash ----

/// The trash as `reader` may see it: files of folders they see, and
/// uploads of records they may read.
pub async fn trash_for(state: &AppState, reader: &Reader) -> AppResult<Vec<TrashedFile>> {
    let tree = crate::access::load(&state.pool).await?;
    let mut files = db::trashed(&state.pool, state.limits.trash_days).await?;
    files.retain(|t| tree.visible(&reader.viewer, t.file.folder_id));
    if reader.viewer != tiny_core::access::Viewer::All && files.iter().any(|t| t.file.attachment_only) {
        let targets = db::targets_in_trash(&state.pool).await?;
        let visible = state.records.visible(reader, targets.iter().map(|(_, t)| t.clone()).collect()).await;
        let shown: std::collections::HashSet<i64> = targets.into_iter().filter(|(_, t)| visible.contains(t)).map(|(id, _)| id).collect();
        files.retain(|t| !t.file.attachment_only || shown.contains(&t.file.id));
    }
    Ok(files)
}

/// A file in the trash, if `reader` may see it; else 404.
pub async fn visible_trashed(state: &AppState, reader: &Reader, id: i64) -> AppResult<FileMeta> {
    let (file, _, _) = db::get_trashed(&state.pool, id).await.map_err(not_found)?;
    check_visible(state, reader, &file).await?;
    Ok(file)
}

async fn list_trash(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<TrashedFile>>> {
    require_reader(&c)?;
    Ok(Json(trash_for(&state, reader(&c)).await?))
}

async fn restore(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<FileMeta>> {
    require_member(&c)?;
    visible_trashed(&state, reader(&c), id).await?;
    Ok(Json(service::restore(&state, id, &service::author(caller(&c))).await?))
}

/// Remove a file in the trash for good.
async fn purge(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_reader(&c)?;
    require_delete(&c)?;
    visible_trashed(&state, reader(&c), id).await?;
    service::purge(&state, id, &service::author(caller(&c))).await.map_err(not_found)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_trashed_folders(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<TrashedFolder>>> {
    require_reader(&c)?;
    Ok(Json(service::trashed_folders(&state, reader(&c)).await?))
}

async fn restore_folder(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Json<Folder>> {
    require_reader(&c)?;
    Ok(Json(service::restore_folder(&state, signed_in(&c)?, reader(&c), id).await?.0))
}

/// Remove a folder in the trash for good, with everything in it.
async fn purge_folder(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_reader(&c)?;
    require_delete(&c)?;
    service::purge_folder(&state, reader(&c), id, &service::author(caller(&c))).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_folders(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Vec<Folder>>> {
    require_reader(&c)?;
    let v = &reader(&c).viewer;
    let tree = crate::access::load(&state.pool).await?;
    Ok(Json(
        db::all_folders(&state.pool)
            .await?
            .into_iter()
            .filter(|f| tree.visible(v, Some(f.id)))
            .map(|mut f| {
                f.group_ids = tree.own_groups(f.id);
                f
            })
            .collect(),
    ))
}

async fn create_folder(State(state): State<AppState>, c: CallerExt, Json(input): Json<CreateFolder>) -> AppResult<Json<Folder>> {
    require_reader(&c)?;
    Ok(Json(service::create_folder(&state, reader(&c), &input, &service::author(caller(&c))).await?))
}

async fn rename_folder(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<Rename>,
) -> AppResult<Json<Folder>> {
    require_reader(&c)?;
    Ok(Json(service::rename_folder(&state, signed_in(&c)?, reader(&c), id, &input).await?))
}

async fn move_folder(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<MoveFolder>,
) -> AppResult<Json<Folder>> {
    require_reader(&c)?;
    Ok(Json(service::move_folder(&state, signed_in(&c)?, reader(&c), id, input.parent_id).await?))
}

/// To the trash, with everything in it.
async fn delete_folder(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<StatusCode> {
    require_reader(&c)?;
    service::trash_folder(&state, signed_in(&c)?, reader(&c), id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn current_usage(state: &AppState) -> Result<Usage, sqlx::Error> {
    Ok(Usage {
        used_bytes: db::used_bytes(&state.pool).await?,
        quota_bytes: state.limits.quota_bytes,
        max_file_bytes: state.limits.max_file_bytes,
    })
}

async fn usage(State(state): State<AppState>, c: CallerExt) -> AppResult<Json<Usage>> {
    require_reader(&c)?;
    Ok(Json(current_usage(&state).await?))
}

/// Files and folders by name, for the suite-wide search bar; only what
/// `reader` may see. Files uploaded to a record (`attachment_only`) are
/// left out: they are reached from that record's page (ADR 60), and
/// checking each hit would mean asking another app per hit (ADR 62).
pub async fn search_files(state: &AppState, reader: &Reader, params: &SearchParams) -> Result<SearchResponse, sqlx::Error> {
    let tree = crate::access::load(&state.pool).await?;
    // The folder of every file (a few hundred bytes per thousand files).
    let file_folders: std::collections::HashMap<i64, Option<i64>> =
        sqlx::query_as::<_, (i64, Option<i64>)>("SELECT id, folder_id FROM files WHERE attachment_only = 0")
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .collect();
    let hits = tiny_core::search::search(&state.pool, params, "1", |kind, id| match kind {
        "file" if file_folders.get(&id).is_some_and(|f| tree.visible(&reader.viewer, *f)) => Some(format!("/d/{id}")),
        "folder" if tree.visible(&reader.viewer, Some(id)) => Some(format!("/f/{id}")),
        _ => None,
    })
    .await?;
    Ok(SearchResponse { app: "files".into(), hits })
}

/// tiny-files' slash commands for the search bar (ADR 48).
async fn commands(
    State(state): State<AppState>,
    c: CallerExt,
    Query(params): Query<tiny_core::commands::CommandsParams>,
) -> Json<tiny_core::commands::CommandList> {
    use tiny_ui::CommandSpec as C;
    let mut specs = Vec::new();
    if require_reader(&c).is_ok() {
        specs.push(C::go("go.files", "/", "nav-files"));
        if !caller(&c).is_some_and(|c| c.is_guest()) {
            specs.push(C::go("go.trash", "/trash", "nav-trash"));
        }
        if crate::web::may_sync(&state, &c) {
            specs.push(C::go("go.sync", "/sync", "sync-title"));
        }
    }
    Json(tiny_ui::command_list(
        "files",
        &[("en", crate::i18n::FILES_FTL_EN), ("de", crate::i18n::FILES_FTL_DE)],
        params.lang.as_deref(),
        specs,
    ))
}

async fn search(State(state): State<AppState>, c: CallerExt, Query(q): Query<SearchParams>) -> AppResult<Json<SearchResponse>> {
    require_reader(&c)?;
    Ok(Json(search_files(&state, reader(&c), &q).await?))
}

async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    Path(id): Path<i64>,
    Json(input): Json<FolderAccess>,
) -> AppResult<Json<Folder>> {
    require_reader(&c)?;
    match service::set_access(&state, signed_in(&c)?, id, &input.group_ids).await {
        Ok(folder) => Ok(Json(folder)),
        Err(service::AccessError::App(e)) => Err(e),
        Err(service::AccessError::Code(code, args)) => Err(AppError::bad_request_code(code, tr_en().t_code(code, &args))),
    }
}
