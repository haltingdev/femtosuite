//! Server-rendered web UI (Askama + HTMX, ADR 2). Every form works
//! without JavaScript; files.js adds drag and drop.

use askama::Template;
use axum::extract::{DefaultBodyLimit, Form, Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use tiny_core::error::{AppError, AppResult};
use tiny_core::fmt::Fmt;
use tiny_core::i18n::Tr;
use tiny_files_api::*;

use crate::api::{self, caller, require_reader, CallerExt};
use crate::i18n::tr;
use crate::service::{self, human_size};
use crate::{db, AppState};

pub fn router(limits: &crate::Limits) -> Router<AppState> {
    // Only the routes that take files (see `Limits::upload_body_bytes`).
    let uploads = DefaultBodyLimit::max(limits.upload_body_bytes());
    Router::new()
        .route("/", get(top))
        .route("/f/{id}", get(folder))
        .route("/f/{id}/delete", post(delete_folder))
        .route("/f/{id}/access", post(set_access))
        .route("/f/{id}/rename", post(rename_folder))
        .route("/f/{id}/move", post(move_folder))
        .route("/upload", post(upload).layer(uploads))
        .route("/folders", post(create_folder))
        .route("/d/{id}", get(open_file))
        .route("/d/{id}/v/{number}", get(open_version))
        .route("/t/{id}", get(thumbnail))
        .route("/files/{id}", get(file_page))
        .route("/files/{id}/delete", post(delete_file))
        .route("/files/{id}/move", post(move_file))
        .route("/files/{id}/rename", post(rename_file))
        .route("/files/{id}/versions", post(upload_version).layer(uploads))
        .route("/files/{id}/versions/{number}/restore", post(restore_version))
        .route("/trash", get(trash_page))
        .route("/trash/{id}/restore", post(restore_file))
        .route("/trash/{id}/purge", post(purge_file))
        .route("/trash/folders/{id}/restore", post(restore_folder))
        .route("/trash/folders/{id}/purge", post(purge_folder))
        .route("/attach/upload", post(attach_upload).layer(uploads))
        .route("/attach/{id}/detach", post(attach_detach))
        .route("/attach/{id}/attach", post(attach_existing))
        .route("/attach/pick", get(attach_pick))
        .route("/sync", get(sync_page))
        .route("/search", get(search_page))
        .route("/static/files.js", get(files_js))
}

pub(crate) struct HtmlTemplate<T>(pub T);

impl<T: Template> IntoResponse for HtmlTemplate<T> {
    fn into_response(self) -> Response {
        match self.0.render() {
            Ok(html) => Html(html).into_response(),
            Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, format!("template error: {e}")).into_response(),
        }
    }
}

// ---- Views ----

pub(crate) struct Crumb {
    pub name: String,
    pub path: String,
}

pub(crate) struct FolderRow {
    pub id: i64,
    pub name: String,
    pub path: String,
    /// Names of the groups this folder is restricted to ("" = open).
    pub restricted_to: String,
}

pub(crate) struct GroupOption {
    pub id: i64,
    pub name: String,
    pub checked: bool,
}

pub(crate) struct FileRow {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub size: String,
    pub by: String,
    pub at: String,
    /// When the content was last changed.
    pub modified: String,
    /// `image`, `pdf`, `text` or `file`: the icon and whether it opens in the browser.
    pub kind: &'static str,
    /// Has a thumbnail (`/t/{id}`).
    pub thumb: bool,
    /// The current version, when there is more than one.
    pub version: i64,
}

fn file_row(f: &FileMeta, tr: &Tr, fmt: &Fmt) -> FileRow {
    FileRow {
        id: f.id,
        name: f.name.clone(),
        path: format!("/d/{}", f.id),
        size: human_size(f.size, tr.locale()),
        by: f.uploaded_by.clone(),
        at: fmt.datetime(&f.created_at),
        modified: fmt.datetime(&f.modified_at),
        kind: kind_of(&f.content_type),
        thumb: crate::thumb::supported(&f.content_type),
        version: f.version,
    }
}

#[derive(Template)]
#[template(path = "listing.html")]
pub(crate) struct ListingTemplate {
    pub tr: Tr,
    /// The folder's id, empty at the top level.
    pub folder_id: String,
    pub heading: String,
    pub crumbs: Vec<Crumb>,
    pub folders: Vec<FolderRow>,
    pub files: Vec<FileRow>,
    /// May move files and folders to the trash (members, not guests).
    pub can_delete: bool,
    pub error: String,
    /// Uploads that got a number because their name was in use.
    pub notice: String,
    /// The form to rename and move this folder (a folder, a member).
    pub show_place: bool,
    /// Where this folder can go: every folder but itself and those in it.
    pub move_options: Vec<MoveOption>,
    /// "1.2 MB of 10.0 GB used" or "1.2 MB used".
    pub usage: String,
    pub has_quota: bool,
    /// 0–100 of the quota.
    pub usage_percent: i64,
    /// 90 % or more.
    pub usage_full: bool,
    pub max_upload: String,
    /// The caller is a guest: no usage meter, no access settings.
    pub is_guest: bool,
    /// Link to the page about folder sync.
    pub can_sync: bool,
    /// New folders here (not at a guest's top level).
    pub can_write: bool,
    /// Uploads here: `can_write`, and for a guest only when the
    /// operator allows it (`TINY_FILES_GUEST_UPLOADS`).
    pub can_upload: bool,
    /// This folder's own restriction, as group names ("" = none).
    pub restricted_to: String,
    /// "Restricted by folder X: groups" when a folder above restricts it.
    pub inherited: String,
    /// The access form (a folder, a member or admin).
    pub show_access: bool,
    pub access_groups: Vec<GroupOption>,
    /// tiny-auth's group directory couldn't be read (dev mode, outage).
    pub directory_missing: bool,
}

/// The file type in words ("PDF document"), for people who don't read
/// MIME types. Unknown types are named after the file's extension.
fn type_words(tr: &Tr, content_type: &str, name: &str) -> String {
    let essence = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let key = match essence.as_str() {
        "application/pdf" => "file-kind-pdf",
        "text/plain" => "file-kind-text",
        "text/csv" => "file-kind-csv",
        "text/html" => "file-kind-html",
        "text/markdown" => "file-kind-markdown",
        "application/json" => "file-kind-json",
        "application/xml" | "text/xml" => "file-kind-xml",
        "application/zip" | "application/x-zip-compressed" => "file-kind-zip",
        "application/msword" | "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "file-kind-word",
        "application/vnd.ms-excel" | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "file-kind-excel",
        "application/vnd.ms-powerpoint" | "application/vnd.openxmlformats-officedocument.presentationml.presentation" => {
            "file-kind-powerpoint"
        }
        "application/vnd.oasis.opendocument.text" => "file-kind-odt",
        "application/vnd.oasis.opendocument.spreadsheet" => "file-kind-ods",
        t if t.starts_with("audio/") => "file-kind-audio",
        t if t.starts_with("video/") => "file-kind-video",
        _ => "",
    };
    if !key.is_empty() {
        return tr.t(key);
    }
    if let Some(format) = essence.strip_prefix("image/") {
        let format = format.split('+').next().unwrap_or(format).to_ascii_uppercase();
        return tr.t_var("file-kind-image", "format", format.as_str());
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => {
            tr.t_var("file-kind-ext", "format", ext.to_ascii_uppercase().as_str())
        }
        _ => tr.t("file-kind-other"),
    }
}

fn kind_of(content_type: &str) -> &'static str {
    match content_type {
        "application/pdf" => "pdf",
        t if t.starts_with("image/") => "image",
        t if t.starts_with("text/") => "text",
        _ => "file",
    }
}

async fn render_listing(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    folder_id: Option<i64>,
    error: String,
) -> AppResult<ListingTemplate> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let reader = api::reader(c);
    let is_guest = caller(c).is_some_and(|c| c.is_guest());
    let l = api::listing(state, reader, folder_id).await?;
    let directory = state.auth.list_groups().await.ok().flatten();
    let group_name = |id: i64| {
        directory.as_ref().and_then(|d| d.iter().find(|g| g.id == id)).map(|g| g.name.clone()).unwrap_or_else(|| format!("#{id}"))
    };
    let names = |ids: &[i64]| ids.iter().map(|g| group_name(*g)).collect::<Vec<_>>().join(", ");
    let tree = crate::access::load(&state.pool).await?;
    let own = folder_id.map(|id| tree.own_groups(id)).unwrap_or_default();
    let inherited = folder_id
        .and_then(|id| tree.inherited(id))
        .map(|(above, groups)| {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("folder", db_folder_name(&l, above));
            args.set("groups", names(&groups));
            tr.t_args("access-inherited", Some(&args))
        })
        .unwrap_or_default();
    let access_groups = directory
        .as_ref()
        .map(|d| d.iter().map(|g| GroupOption { id: g.id, name: g.name.clone(), checked: own.contains(&g.id) }).collect())
        .unwrap_or_default();
    let is_member = api::require_member(c).is_ok();
    let move_options = match &l.folder {
        Some(f) if is_member => folder_options(state, reader, Some(f.parent_id), Some(f.id), &tr).await?,
        _ => Vec::new(),
    };
    let mut crumbs = vec![Crumb { name: tr.t("nav-files"), path: "/".into() }];
    crumbs.extend(l.ancestors.iter().map(|f| Crumb { name: f.name.clone(), path: format!("/f/{}", f.id) }));
    let usage = api::current_usage(state).await?;
    let used = human_size(usage.used_bytes, tr.locale());
    let (usage_text, usage_percent) = match usage.quota_bytes {
        Some(q) => {
            let mut args = tiny_core::i18n::FluentArgs::new();
            args.set("used", used);
            args.set("quota", human_size(q, tr.locale()));
            (tr.t_args("usage-of-quota", Some(&args)), Some((usage.used_bytes * 100 / q.max(1)).min(100)))
        }
        None => (tr.t_var("usage-used", "used", used), None),
    };
    Ok(ListingTemplate {
        folder_id: folder_id.map(|i| i.to_string()).unwrap_or_default(),
        heading: l.folder.as_ref().map(|f| f.name.clone()).unwrap_or_else(|| {
            if is_guest {
                tr.t("shared-with-you")
            } else {
                tr.t("nav-files")
            }
        }),
        crumbs: if folder_id.is_some() { crumbs } else { Vec::new() },
        folders: l
            .folders
            .iter()
            .map(|f| FolderRow { id: f.id, name: f.name.clone(), path: format!("/f/{}", f.id), restricted_to: names(&f.group_ids) })
            .collect(),
        files: l.files.iter().map(|f| file_row(f, &tr, &fmt)).collect(),
        can_delete: is_member,
        error,
        notice: String::new(),
        show_place: folder_id.is_some() && is_member,
        move_options,
        usage: usage_text,
        has_quota: usage_percent.is_some(),
        usage_percent: usage_percent.unwrap_or(0),
        usage_full: usage_percent.is_some_and(|p| p >= 90),
        max_upload: human_size(usage.max_file_bytes, tr.locale()),
        is_guest,
        can_sync: may_sync(state, c),
        can_write: tree.visible(&reader.viewer, folder_id),
        can_upload: tree.visible(&reader.viewer, folder_id) && service::may_upload(state, reader),
        restricted_to: names(&own),
        inherited,
        show_access: folder_id.is_some() && !is_guest,
        directory_missing: directory.is_none(),
        access_groups,
        tr,
    })
}

/// A folder's name from the listing's path (it is an ancestor).
fn db_folder_name(l: &Listing, id: i64) -> String {
    l.ancestors.iter().chain(l.folder.iter()).find(|f| f.id == id).map(|f| f.name.clone()).unwrap_or_else(|| format!("#{id}"))
}

/// `?numbered=3,4`: uploads that got a number, by id, so the page can
/// say so after the redirect.
#[derive(Deserialize)]
pub(crate) struct NumberedQuery {
    #[serde(default)]
    numbered: String,
    /// `1`: this folder was restored under another name.
    #[serde(default)]
    restored: String,
}

/// Names shown in the notice; the rest is counted.
const NUMBERED_SHOWN: usize = 5;

/// "Stored as offer (2).pdf because …", for the ids in the link that
/// `reader` may see in this folder; empty without any.
async fn numbered_notice(state: &AppState, c: &CallerExt, folder: Option<i64>, numbered: &str, tr: &Tr) -> String {
    let mut names = Vec::new();
    for id in numbered.split(',').filter_map(|id| id.parse().ok()).take(100) {
        match api::visible_file(state, api::reader(c), id).await {
            Ok(f) if f.folder_id == folder && !f.attachment_only => names.push(f.name),
            _ => {}
        }
    }
    if names.is_empty() {
        return String::new();
    }
    let mut args = tiny_core::i18n::FluentArgs::new();
    args.set("count", names.len() as i64);
    args.set("more", names.len().saturating_sub(NUMBERED_SHOWN) as i64);
    names.truncate(NUMBERED_SHOWN);
    args.set("names", names.iter().map(|n| tr.t_var("quoted-name", "name", n.as_str())).collect::<Vec<_>>().join(", "));
    tr.t_args("upload-numbered", Some(&args))
}

async fn show_folder(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: Option<i64>, q: &NumberedQuery) -> AppResult<Response> {
    require_reader(c)?;
    let mut page = render_listing(state, c, headers, id, String::new()).await?;
    page.notice = if q.restored == "1" && id.is_some() {
        page.tr.t_var("restore-folder-numbered", "name", page.heading.as_str())
    } else {
        numbered_notice(state, c, id, &q.numbered, &page.tr).await
    };
    Ok(HtmlTemplate(page).into_response())
}

async fn top(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Query(q): Query<NumberedQuery>) -> AppResult<Response> {
    show_folder(&state, &c, &headers, None, &q).await
}

async fn folder(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<NumberedQuery>,
) -> AppResult<Response> {
    show_folder(&state, &c, &headers, Some(id), &q).await
}

fn folder_path(id: Option<i64>) -> String {
    id.map(|i| format!("/f/{i}")).unwrap_or_else(|| "/".into())
}

/// The folder a page's address names (`…/f/3?numbered=7`).
fn folder_in_url(url: &str) -> Option<i64> {
    let (_, rest) = url.split_once("/f/")?;
    rest.split(['?', '#', '/']).next()?.parse().ok()
}

// ---- Upload ----

/// Upload from the folder page; back to the folder, or the folder with
/// the reason when it was refused.
async fn upload(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, form: Multipart) -> AppResult<Response> {
    require_reader(&c)?;
    let mut fields = Vec::new();
    match service::receive_with_fields(&state, form, api::reader(&c), &service::author(caller(&c)), &mut fields).await {
        Ok(files) => {
            let numbered: Vec<String> = files.iter().filter(|s| s.numbered).map(|s| s.file.id.to_string()).collect();
            let folder = folder_path(files[0].file.folder_id);
            let to = if numbered.is_empty() { folder } else { format!("{folder}?numbered={}", numbered.join(",")) };
            Ok(Redirect::to(&to).into_response())
        }
        Err(e) => {
            if let service::UploadError::Store(err) = &e {
                tracing::error!("upload failed: {err:#}");
            }
            let t = tr(&headers);
            let msg = t.t_code(e.code(), &api::upload_args(&state, t.locale()));
            // The form names the folder before the files. If it was refused
            // before that was read, the page it came from says it; else the top.
            let folder_id = match fields.iter().find(|(k, _)| k == "folder_id") {
                Some((_, id)) => id.trim().parse().ok(),
                None => headers.get(axum::http::header::REFERER).and_then(|r| r.to_str().ok()).and_then(folder_in_url),
            };
            let folder_id = match folder_id {
                Some(id) if api::visible_folder(&state, api::reader(&c), id).await.is_ok() => Some(id),
                _ => None,
            };
            let page = render_listing(&state, &c, &headers, folder_id, msg).await?;
            Ok((api::upload_status(&e), HtmlTemplate(page)).into_response())
        }
    }
}

// ---- Folders ----

#[derive(Deserialize)]
pub(crate) struct FolderForm {
    name: String,
    #[serde(default)]
    parent_id: String,
}

async fn create_folder(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Form(f): Form<FolderForm>) -> AppResult<Response> {
    require_reader(&c)?;
    let parent_id: Option<i64> = f.parent_id.trim().parse().ok();
    let input = CreateFolder { name: f.name, parent_id };
    match service::create_folder(&state, api::reader(&c), &input, &service::author(caller(&c))).await {
        Ok(folder) => Ok(Redirect::to(&folder_path(Some(folder.id))).into_response()),
        Err(e) => refused_in_folder(&state, &c, &headers, parent_id, e).await,
    }
}

/// The status of a refusal that the page explains; `None` for one that
/// is an error page of its own (not found, not allowed, …).
fn refusal(e: &AppError) -> Option<StatusCode> {
    match e {
        AppError::BadRequestCode { .. } => Some(StatusCode::UNPROCESSABLE_ENTITY),
        AppError::ConflictCode { .. } => Some(StatusCode::CONFLICT),
        _ => None,
    }
}

/// The folder's page with the reason, in the reader's language.
async fn refused_in_folder(
    state: &AppState,
    c: &CallerExt,
    headers: &HeaderMap,
    folder_id: Option<i64>,
    e: AppError,
) -> AppResult<Response> {
    let Some(status) = refusal(&e) else {
        return Err(e);
    };
    let page = render_listing(state, c, headers, folder_id, e.localized(&tr(headers))).await?;
    Ok((status, HtmlTemplate(page)).into_response())
}

/// The same on a file's page.
async fn refused_on_file(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: i64, e: AppError) -> AppResult<Response> {
    let Some(status) = refusal(&e) else {
        return Err(e);
    };
    let page = render_file(state, c, headers, id, e.localized(&tr(headers))).await?;
    Ok((status, HtmlTemplate(page)).into_response())
}

#[derive(Deserialize)]
pub(crate) struct RenameForm {
    name: String,
}

async fn rename_folder(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<RenameForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    match service::rename_folder(&state, api::signed_in(&c)?, api::reader(&c), id, &Rename { name: f.name }).await {
        Ok(_) => Ok(Redirect::to(&folder_path(Some(id))).into_response()),
        Err(e) => refused_in_folder(&state, &c, &headers, Some(id), e).await,
    }
}

async fn move_folder(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<MoveForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    match service::move_folder(&state, api::signed_in(&c)?, api::reader(&c), id, f.folder()?).await {
        Ok(_) => Ok(Redirect::to(&folder_path(Some(id))).into_response()),
        Err(e) => refused_in_folder(&state, &c, &headers, Some(id), e).await,
    }
}

/// To the trash, with everything in it; back to the folder above.
async fn delete_folder(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    let parent = api::visible_folder(&state, api::reader(&c), id).await?.parent_id;
    match service::trash_folder(&state, api::signed_in(&c)?, api::reader(&c), id).await {
        Ok(()) => Ok(Redirect::to(&folder_path(parent)).into_response()),
        Err(e) => refused_in_folder(&state, &c, &headers, Some(id), e).await,
    }
}

/// Save who may see a folder: checkboxes `group_<id>`; none ticked
/// lifts the folder's own restriction.
async fn set_access(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<std::collections::HashMap<String, String>>,
) -> AppResult<Response> {
    require_reader(&c)?;
    let Some(who) = caller(&c) else {
        return Err(AppError::Unauthorized("authentication required".into()));
    };
    let groups: Vec<i64> = form.keys().filter_map(|k| k.strip_prefix("group_")?.parse().ok()).collect();
    match service::set_access(&state, who, id, &groups).await {
        Ok(_) => Ok(Redirect::to(&folder_path(Some(id))).into_response()),
        Err(service::AccessError::App(e)) => Err(e),
        Err(service::AccessError::Code(code, args)) => {
            let msg = tr(&headers).t_code(code, &args);
            let page = render_listing(&state, &c, &headers, Some(id), msg).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, HtmlTemplate(page)).into_response())
        }
    }
}

// ---- Files ----

/// Open a file: images and PDFs in the browser, the rest as a download.
async fn open_file(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = api::visible_file(&state, api::reader(&c), id).await?;
    api::content_response(&state, &file, true).await
}

/// To the trash; back to the folder.
async fn delete_file(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    api::require_member(&c)?;
    let folder = api::visible_file(&state, api::reader(&c), id).await?.folder_id;
    service::trash(&state, id, &service::author(caller(&c))).await.map_err(api::not_found)?;
    Ok(Redirect::to(&folder_path(folder)).into_response())
}

async fn open_version(State(state): State<AppState>, c: CallerExt, Path((id, number)): Path<(i64, i64)>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = api::version_file(&state, api::reader(&c), id, number).await?;
    api::content_response(&state, &file, true).await
}

async fn thumbnail(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    let file = api::visible_file(&state, api::reader(&c), id).await?;
    api::thumbnail_response(&state, &file).await
}

// ---- One file: details, versions, where it is attached ----

pub(crate) struct VersionRow {
    pub number: i64,
    pub path: String,
    pub size: String,
    pub by: String,
    pub at: String,
    pub current: bool,
}

pub(crate) struct MoveOption {
    /// Folder id, empty for the top level.
    pub value: String,
    pub label: String,
    pub selected: bool,
}

/// Every folder `reader` may see, as "Parent / Child" paths, sorted.
/// `current` is where the item is now (`Some(None)`: the top level,
/// `None`: in no folder yet); `without` a folder to leave out together
/// with everything in it, for moving that one.
async fn folder_options(
    state: &AppState,
    reader: &crate::access::Reader,
    current: Option<Option<i64>>,
    without: Option<i64>,
    tr: &Tr,
) -> AppResult<Vec<MoveOption>> {
    let tree = crate::access::load(&state.pool).await?;
    let all = db::all_folders(&state.pool).await?;
    let by_id: std::collections::HashMap<i64, &Folder> = all.iter().map(|f| (f.id, f)).collect();
    // `None` for `without` and the folders in it.
    let path = |mut id: i64| {
        let mut parts = Vec::new();
        while let Some(f) = by_id.get(&id) {
            if Some(id) == without {
                return None;
            }
            parts.push(f.name.clone());
            match f.parent_id {
                Some(p) if parts.len() < 64 => id = p,
                _ => break,
            }
        }
        parts.reverse();
        Some(parts.join(" / "))
    };
    let mut out: Vec<MoveOption> = all
        .iter()
        .filter(|f| tree.visible(&reader.viewer, Some(f.id)))
        .filter_map(|f| Some(MoveOption { value: f.id.to_string(), label: path(f.id)?, selected: current == Some(Some(f.id)) }))
        .collect();
    out.sort_by_key(|o| o.label.to_lowercase());
    if tree.visible(&reader.viewer, None) {
        out.insert(0, MoveOption { value: String::new(), label: tr.t("move-top-level"), selected: current == Some(None) });
    }
    Ok(out)
}

pub(crate) struct TargetRow {
    /// `crm:deal:4`.
    pub label: String,
    /// The record in its app, when that app is known.
    pub url: String,
}

#[derive(Template)]
#[template(path = "file.html")]
pub(crate) struct FileTemplate {
    pub tr: Tr,
    pub file: FileRow,
    /// The type in words; `content_type` is the tooltip.
    pub type_label: String,
    pub content_type: String,
    pub crumbs: Vec<Crumb>,
    pub versions: Vec<VersionRow>,
    pub targets: Vec<TargetRow>,
    pub attachment_only: bool,
    /// Locked by a record's app (ADR 86).
    pub locked: bool,
    pub can_delete: bool,
    /// Members: restore an older version, rename and move the file.
    pub can_restore: bool,
    /// Folders the file can be moved to, as paths ("Kunden / 2027").
    pub move_options: Vec<MoveOption>,
    pub error: String,
    /// Restored under another name because its own was in use.
    pub notice: String,
    pub max_upload: String,
    /// May add a version (a guest only when the operator allows it).
    pub can_upload: bool,
}

/// Where a record lives in the web UI of its app (as tiny-wiki's
/// `links::record_path`); empty while the org doesn't use that app or the
/// area it is in.
pub fn record_url(t: &Target) -> String {
    if !tiny_core::features::record_on(&t.app, &t.kind) {
        return String::new();
    }
    let Some(app) = tiny_core::config::visible_apps().into_iter().find(|a| a.id == t.app) else {
        return String::new();
    };
    let path = match (t.app.as_str(), t.kind.as_str()) {
        ("crm", "contact") => format!("/contacts/{}", t.id),
        ("crm", "company") => format!("/companies/{}", t.id),
        ("crm", "deal") => format!("/deals/{}/edit", t.id),
        ("crm", "ticket") => format!("/tickets/{}", t.id),
        ("projects", "project") => format!("/projects/{}", t.id),
        ("projects", "task") => format!("/tasks/{}/edit", t.id),
        ("orders", "order") => format!("/orders/{}", t.id),
        ("orders", "invoice") => format!("/invoices/{}", t.id),
        ("orders", "quote") => format!("/quotes/{}", t.id),
        ("wiki", "page") => format!("/p/{}", t.id),
        ("books", "receipt") => format!("/receipts/{}", t.id),
        _ => return String::new(),
    };
    format!("{}{path}", app.public_url)
}

async fn render_file(state: &AppState, c: &CallerExt, headers: &HeaderMap, id: i64, error: String) -> AppResult<FileTemplate> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let reader = api::reader(c);
    let f = api::visible_file(state, reader, id).await?;
    let mut crumbs = vec![Crumb { name: tr.t("nav-files"), path: "/".into() }];
    if let Some(folder) = f.folder_id {
        let tree = crate::access::load(&state.pool).await?;
        for a in db::ancestors(&state.pool, folder).await? {
            if tree.visible(&reader.viewer, Some(a.id)) {
                crumbs.push(Crumb { name: a.name.clone(), path: format!("/f/{}", a.id) });
            }
        }
        let here = db::get_folder(&state.pool, folder).await?;
        crumbs.push(Crumb { name: here.name, path: format!("/f/{folder}") });
    }
    let versions = db::versions(&state.pool, id)
        .await?
        .into_iter()
        .map(|v| VersionRow {
            number: v.number,
            path: format!("/d/{id}/v/{}", v.number),
            size: human_size(v.size, tr.locale()),
            by: v.uploaded_by,
            at: fmt.datetime(&v.created_at),
            current: v.number == f.version,
        })
        .collect();
    let targets = db::targets_of(&state.pool, id).await?.iter().map(|t| TargetRow { label: t.to_string(), url: record_url(t) }).collect();
    let usage = api::current_usage(state).await?;
    // A file uploaded to a record has no folder yet: nothing is selected.
    let current = if f.attachment_only { None } else { Some(f.folder_id) };
    // A locked file (ADR 86) offers nothing that would be refused.
    let may_change = api::require_member(c).is_ok() && !f.locked;
    let move_options = if may_change { folder_options(state, reader, current, None, &tr).await? } else { Vec::new() };
    Ok(FileTemplate {
        move_options,
        type_label: type_words(&tr, &f.content_type, &f.name),
        content_type: f.content_type.clone(),
        crumbs,
        file: file_row(&f, &tr, &fmt),
        versions,
        targets,
        attachment_only: f.attachment_only,
        can_delete: may_change,
        can_restore: may_change,
        locked: f.locked,
        error,
        notice: String::new(),
        max_upload: human_size(usage.max_file_bytes, tr.locale()),
        can_upload: service::may_upload(state, reader) && !f.locked,
        tr,
    })
}

async fn file_page(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<NumberedQuery>,
) -> AppResult<HtmlTemplate<FileTemplate>> {
    require_reader(&c)?;
    let mut page = render_file(&state, &c, &headers, id, String::new()).await?;
    if q.numbered == id.to_string() {
        page.notice = page.tr.t_var("restore-numbered", "name", page.file.name.as_str());
    }
    Ok(HtmlTemplate(page))
}

async fn upload_version(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Multipart,
) -> AppResult<Response> {
    require_reader(&c)?;
    match service::receive_version(&state, form, api::reader(&c), id, &service::author(caller(&c))).await {
        Ok(_) => Ok(Redirect::to(&format!("/files/{id}")).into_response()),
        Err(service::UploadError::NoSuchFile) => Err(AppError::NotFound("not found".into())),
        Err(e) => {
            if let service::UploadError::Store(err) = &e {
                tracing::error!("upload failed: {err:#}");
            }
            let t = tr(&headers);
            let msg = t.t_code(e.code(), &api::upload_args(&state, t.locale()));
            let page = render_file(&state, &c, &headers, id, msg).await?;
            Ok((api::upload_status(&e), HtmlTemplate(page)).into_response())
        }
    }
}

async fn restore_version(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path((id, number)): Path<(i64, i64)>,
) -> AppResult<Response> {
    api::require_member(&c)?;
    match service::restore_version(&state, api::reader(&c), id, number, &service::author(caller(&c))).await {
        Ok(_) => Ok(Redirect::to(&format!("/files/{id}")).into_response()),
        Err(service::UploadError::NoSuchFile) => Err(AppError::NotFound("not found".into())),
        Err(e) => {
            let t = tr(&headers);
            let msg = t.t_code(e.code(), &api::upload_args(&state, t.locale()));
            let page = render_file(&state, &c, &headers, id, msg).await?;
            Ok((api::upload_status(&e), HtmlTemplate(page)).into_response())
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct MoveForm {
    #[serde(default)]
    folder_id: String,
}

impl MoveForm {
    /// The chosen folder; empty is the top level.
    fn folder(&self) -> AppResult<Option<i64>> {
        match self.folder_id.trim() {
            "" => Ok(None),
            v => v.parse().map(Some).map_err(|_| AppError::NotFound("folder not found".into())),
        }
    }
}

async fn move_file(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<MoveForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    match service::move_file(&state, api::signed_in(&c)?, api::reader(&c), id, f.folder()?).await {
        Ok(_) => Ok(Redirect::to(&format!("/files/{id}")).into_response()),
        Err(e) => refused_on_file(&state, &c, &headers, id, e).await,
    }
}

async fn rename_file(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<RenameForm>,
) -> AppResult<Response> {
    require_reader(&c)?;
    match service::rename_file(&state, api::signed_in(&c)?, api::reader(&c), id, &Rename { name: f.name }).await {
        Ok(_) => Ok(Redirect::to(&format!("/files/{id}")).into_response()),
        Err(e) => refused_on_file(&state, &c, &headers, id, e).await,
    }
}

// ---- Trash ----

pub(crate) struct TrashRow {
    pub id: i64,
    pub name: String,
    pub size: String,
    pub deleted: String,
    pub purge_on: String,
    pub kind: &'static str,
}

pub(crate) struct TrashFolderRow {
    pub id: i64,
    pub name: String,
    /// How many files are in it, in words.
    pub files: String,
    pub size: String,
    pub deleted: String,
    pub purge_on: String,
}

#[derive(Template)]
#[template(path = "trash.html")]
pub(crate) struct TrashTemplate {
    pub tr: Tr,
    pub folders: Vec<TrashFolderRow>,
    pub error: String,
    pub files: Vec<TrashRow>,
    pub can_restore: bool,
    /// `files.delete`: remove for good.
    pub can_purge: bool,
    pub days: i64,
}

// ---- Folder sync (ADR 84) ----

/// Where people get DriveCraft, the app we test with. We link to it and
/// don't ship it.
const SYNC_APP_DOWNLOAD: &str = "https://github.com/fballiano/drivecraft/releases/latest";

/// Folder sync is for signed-in members, and needs tiny-auth for the
/// device's password.
pub(crate) fn may_sync(state: &AppState, c: &CallerExt) -> bool {
    state.auth.is_enabled() && api::require_member(c).is_ok()
}

#[derive(Template)]
#[template(path = "sync.html")]
struct SyncTemplate {
    tr: Tr,
    download: &'static str,
    /// What the person enters as the server address.
    address: String,
    /// The person's list of devices in tiny-auth.
    devices: String,
    days: i64,
}

async fn sync_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<Response> {
    api::require_member(&c)?;
    if !may_sync(&state, &c) {
        return Ok(StatusCode::NOT_FOUND.into_response());
    }
    Ok(HtmlTemplate(SyncTemplate {
        tr: tr(&headers),
        download: SYNC_APP_DOWNLOAD,
        address: crate::sync::public_url(),
        devices: format!("{}/settings#devices", state.auth.public_url()),
        days: state.limits.trash_days,
    })
    .into_response())
}

async fn trash_page(State(state): State<AppState>, c: CallerExt, headers: HeaderMap) -> AppResult<HtmlTemplate<TrashTemplate>> {
    require_reader(&c)?;
    Ok(HtmlTemplate(render_trash(&state, &c, &headers, String::new()).await?))
}

async fn render_trash(state: &AppState, c: &CallerExt, headers: &HeaderMap, error: String) -> AppResult<TrashTemplate> {
    let tr = tr(headers);
    let fmt = Fmt::from_headers(headers);
    let deleted = |by: &str, at: &str| format!("{by} · {}", fmt.datetime(at));
    let files = api::trash_for(state, api::reader(c))
        .await?
        .into_iter()
        .map(|t| TrashRow {
            id: t.file.id,
            name: t.file.name,
            size: human_size(t.file.size, tr.locale()),
            deleted: deleted(&t.deleted_by, &t.deleted_at),
            purge_on: fmt.date(&t.purge_on),
            kind: kind_of(&t.file.content_type),
        })
        .collect();
    let folders = service::trashed_folders(state, api::reader(c))
        .await?
        .into_iter()
        .map(|t| TrashFolderRow {
            id: t.folder.id,
            name: t.folder.name,
            files: tr.t_var("trash-folder-files", "count", t.files),
            size: human_size(t.size, tr.locale()),
            deleted: deleted(&t.deleted_by, &t.deleted_at),
            purge_on: fmt.date(&t.purge_on),
        })
        .collect();
    Ok(TrashTemplate {
        folders,
        files,
        error,
        can_restore: api::require_member(c).is_ok(),
        can_purge: caller(c).is_some_and(|c| c.can("files.delete")),
        days: state.limits.trash_days,
        tr,
    })
}

/// The trash with the reason, in the reader's language.
async fn refused_in_trash(state: &AppState, c: &CallerExt, headers: &HeaderMap, e: AppError) -> AppResult<Response> {
    let Some(status) = refusal(&e) else {
        return Err(e);
    };
    let page = render_trash(state, c, headers, e.localized(&tr(headers))).await?;
    Ok((status, HtmlTemplate(page)).into_response())
}

async fn restore_file(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    api::require_member(&c)?;
    let before = api::visible_trashed(&state, api::reader(&c), id).await?;
    match service::restore(&state, id, &service::author(caller(&c))).await {
        Ok(file) => {
            let numbered = if file.name == before.name { String::new() } else { format!("?numbered={id}") };
            Ok(Redirect::to(&format!("/files/{id}{numbered}")).into_response())
        }
        Err(e) => refused_in_trash(&state, &c, &headers, e).await,
    }
}

async fn restore_folder(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    match service::restore_folder(&state, api::signed_in(&c)?, api::reader(&c), id).await {
        Ok((_, numbered)) => Ok(Redirect::to(&format!("/f/{id}{}", if numbered { "?restored=1" } else { "" })).into_response()),
        Err(e) => refused_in_trash(&state, &c, &headers, e).await,
    }
}

async fn purge_folder(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    api::require_delete(&c)?;
    match service::purge_folder(&state, api::reader(&c), id, &service::author(caller(&c))).await {
        Ok(()) => Ok(Redirect::to("/trash").into_response()),
        Err(e) => refused_in_trash(&state, &c, &headers, e).await,
    }
}

async fn purge_file(State(state): State<AppState>, c: CallerExt, Path(id): Path<i64>) -> AppResult<Response> {
    require_reader(&c)?;
    api::require_delete(&c)?;
    api::visible_trashed(&state, api::reader(&c), id).await?;
    service::purge(&state, id, &service::author(caller(&c))).await.map_err(api::not_found)?;
    Ok(Redirect::to("/trash").into_response())
}

// ---- Attachments: the forms of the panel on other apps' pages ----

/// Where to send the browser back to: a path here, or a page of a suite
/// app (its public URL's origin). Anything else: the top level.
pub fn safe_return(raw: Option<&str>) -> String {
    use tiny_core::security::{http_origin, is_safe_relative_path};
    let Some(raw) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return "/".into();
    };
    if is_safe_relative_path(raw) {
        return raw.to_string();
    }
    match http_origin(raw) {
        Some(o) if tiny_core::config::suite_apps().iter().filter_map(|a| http_origin(&a.public_url)).any(|a| a == o) => raw.to_string(),
        _ => "/".into(),
    }
}

/// Back to the record's page, at the panel; with `files_error=<code>`
/// when something was refused (the panel shows the message).
pub fn back_to_record(return_to: &str, error: Option<&str>) -> String {
    let base = return_to.split('#').next().unwrap_or(return_to);
    match error {
        Some(code) => {
            let sep = if base.contains('?') { '&' } else { '?' };
            format!("{base}{sep}files_error={code}#attachments")
        }
        None => format!("{base}#attachments"),
    }
}

fn referer(headers: &HeaderMap) -> Option<String> {
    headers.get(axum::http::header::REFERER).and_then(|r| r.to_str().ok()).map(str::to_string)
}

/// Upload from a record's attachment panel (a plain form posted to
/// tiny-files, so the file never passes through the other app). Fields:
/// `return_to` and `target` first, then the files.
async fn attach_upload(State(state): State<AppState>, c: CallerExt, headers: HeaderMap, form: Multipart) -> AppResult<Response> {
    api::require_member(&c)?;
    let mut fields = Vec::new();
    let result = service::receive_with_fields(&state, form, api::reader(&c), &service::author(caller(&c)), &mut fields).await;
    let raw = fields.iter().find(|(k, _)| k == "return_to").map(|(_, v)| v.clone()).or_else(|| referer(&headers));
    let back = safe_return(raw.as_deref());
    match result {
        Ok(_) => Ok(Redirect::to(&back_to_record(&back, None)).into_response()),
        Err(e) => {
            if let service::UploadError::Store(err) = &e {
                tracing::error!("upload failed: {err:#}");
            }
            Ok(Redirect::to(&back_to_record(&back, Some(e.code()))).into_response())
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct DetachForm {
    target: String,
    #[serde(default)]
    return_to: String,
}

async fn attach_detach(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<DetachForm>,
) -> AppResult<Response> {
    api::require_member(&c)?;
    let target = Target::parse(&f.target).map_err(crate::i18n::validation_err)?;
    let raw = Some(f.return_to).filter(|r| !r.is_empty()).or_else(|| referer(&headers));
    let back = safe_return(raw.as_deref());
    match service::detach(&state, api::reader(&c), id, &target, &service::author(caller(&c))).await {
        Ok(()) | Err(AppError::NotFound(_)) => Ok(Redirect::to(&back_to_record(&back, None)).into_response()),
        Err(AppError::ConflictCode { code, .. }) => Ok(Redirect::to(&back_to_record(&back, Some(&code))).into_response()),
        Err(AppError::Unavailable(_)) => Ok(Redirect::to(&back_to_record(&back, Some("record-unavailable"))).into_response()),
        Err(e) => Err(e),
    }
}

/// Attach a stored document from the picker; back to the record.
async fn attach_existing(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<DetachForm>,
) -> AppResult<Response> {
    api::require_member(&c)?;
    let target = Target::parse(&f.target).map_err(crate::i18n::validation_err)?;
    let raw = Some(f.return_to).filter(|r| !r.is_empty()).or_else(|| referer(&headers));
    let back = safe_return(raw.as_deref());
    match service::attach(&state, api::reader(&c), id, &target, &service::author(caller(&c))).await {
        Ok(_) => Ok(Redirect::to(&back_to_record(&back, None)).into_response()),
        Err(AppError::ConflictCode { code, .. }) => Ok(Redirect::to(&back_to_record(&back, Some(&code))).into_response()),
        Err(AppError::Unavailable(_)) => Ok(Redirect::to(&back_to_record(&back, Some("record-unavailable"))).into_response()),
        Err(e) => Err(e),
    }
}

#[derive(Deserialize)]
pub(crate) struct PickQuery {
    target: String,
    #[serde(default)]
    return_to: String,
    #[serde(default)]
    q: String,
}

pub(crate) struct PickRow {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub size: String,
    pub meta: String,
    pub kind: &'static str,
    pub attached: bool,
}

#[derive(Template)]
#[template(path = "attach_pick.html")]
pub(crate) struct PickTemplate {
    pub tr: Tr,
    pub target: String,
    pub return_to: String,
    pub q: String,
    pub files: Vec<PickRow>,
}

/// Files shown in the picker.
const PICK_LIMIT: usize = 30;

/// "From documents": choose a stored file to attach to a record. Opened
/// from the attachments panel; sends the browser back to `return_to`.
async fn attach_pick(
    State(state): State<AppState>,
    c: CallerExt,
    headers: HeaderMap,
    Query(p): Query<PickQuery>,
) -> AppResult<HtmlTemplate<PickTemplate>> {
    api::require_member(&c)?;
    let target = Target::parse(&p.target).map_err(crate::i18n::validation_err)?;
    let tr = tr(&headers);
    let fmt = Fmt::from_headers(&headers);
    let reader = api::reader(&c);
    api::check_record(&state, reader, &target).await?;
    let tree = crate::access::load(&state.pool).await?;
    let attached: Vec<i64> = db::attachments_of(&state.pool, &target).await?.iter().map(|a| a.file.id).collect();
    let files = db::find_files(&state.pool, &p.q, 500)
        .await?
        .into_iter()
        .filter(|f| tree.visible(&reader.viewer, f.folder_id))
        .take(PICK_LIMIT)
        .map(|f| PickRow {
            id: f.id,
            path: format!("/files/{}", f.id),
            size: human_size(f.size, tr.locale()),
            meta: format!("{} · {}", f.uploaded_by, fmt.datetime(&f.created_at)),
            kind: kind_of(&f.content_type),
            attached: attached.contains(&f.id),
            name: f.name,
        })
        .collect();
    Ok(HtmlTemplate(PickTemplate { tr, target: target.to_string(), return_to: safe_return(Some(&p.return_to)), q: p.q, files }))
}

// ---- Search ----

#[derive(Template)]
#[template(path = "search.html")]
pub(crate) struct SearchTemplate {
    tr: Tr,
    q: String,
    results: String,
}

/// The full results of the search bar: every app, grouped (tiny-ui).
async fn search_page(
    c: CallerExt,
    headers: HeaderMap,
    Query(q): Query<tiny_ui::search::SearchQuery>,
) -> AppResult<HtmlTemplate<SearchTemplate>> {
    require_reader(&c)?;
    let results = tiny_ui::search::results_html(&headers, &q.q).await;
    Ok(HtmlTemplate(SearchTemplate { tr: tr(&headers), q: q.q, results }))
}

pub const FILES_JS: &str = include_str!("../assets/files.js");

async fn files_js() -> Response {
    ([(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")], FILES_JS).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_types_are_named_in_words() {
        let tr = crate::i18n::tr_en();
        assert_eq!(type_words(&tr, "application/pdf", "offer.pdf"), "PDF document");
        assert_eq!(type_words(&tr, "image/png", "logo.png"), "PNG image");
        assert_eq!(type_words(&tr, "image/svg+xml", "logo.svg"), "SVG image");
        assert_eq!(type_words(&tr, "text/plain; charset=utf-8", "notes.txt"), "Text file");
        assert_eq!(type_words(&tr, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "hours.xlsx"), "Excel spreadsheet");
        // Unknown types are named after the extension, if it looks like one.
        assert_eq!(type_words(&tr, "application/octet-stream", "plan.dwg"), "DWG file");
        assert_eq!(type_words(&tr, "application/octet-stream", "README"), "File");
        assert_eq!(type_words(&tr, "application/octet-stream", ".env"), "File");
    }
}
