//! Typed HTTP client for tiny-files' REST API (ADR 1, ADR 5, ADR 36).
//!
//! ```no_run
//! # async fn example() -> Result<(), tiny_core::http::ApiError> {
//! use tiny_files_client::TinyFilesClient;
//! // Reads TINY_FILES_URL (default: http://127.0.0.1:3006)
//! let files = TinyFilesClient::from_env();
//! let top = files.list(None).await?;
//! # Ok(())
//! # }
//! ```

use reqwest::{Client as HttpClient, RequestBuilder};
use tiny_core::health::HealthResponse;
use tiny_core::http::ApiError;
use tiny_core::search::{SearchParams, SearchResponse};
use tiny_files_api::*;

/// The API contract types, re-exported.
pub use tiny_files_api as api;

/// HTTP client for a tiny-files server. Cheap to clone.
#[derive(Clone)]
pub struct TinyFilesClient {
    http: HttpClient,
    base_url: String,
    token: Option<String>,
}

impl TinyFilesClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self { http: HttpClient::new(), base_url: base_url.into().trim_end_matches('/').to_string(), token: None }
    }

    /// `TINY_FILES_URL` (default `http://127.0.0.1:3006`).
    pub fn from_env() -> Self {
        Self::new(tiny_core::config::service_url("TINY_FILES_URL", "http://127.0.0.1:3006"))
    }

    /// Use this HTTP client (e.g. one with a short timeout, for
    /// lookups that must not stall a page).
    pub fn with_http(mut self, http: HttpClient) -> Self {
        self.http = http;
        self
    }

    /// The server's base URL.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Send this bearer token with every request: the stack secret for
    /// machine calls (ADR 17), or a user's session token.
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn auth(&self, req: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(t) => req.bearer_auth(t),
            None => req,
        }
    }

    async fn send_raw(&self, req: RequestBuilder) -> Result<reqwest::Response, ApiError> {
        let resp = self.auth(req).send().await.map_err(|e| ApiError::Transport(e.to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(ApiError::Status { status: status.as_u16(), body });
        }
        Ok(resp)
    }

    async fn send<T: serde::de::DeserializeOwned>(&self, req: RequestBuilder) -> Result<T, ApiError> {
        self.send_raw(req).await?.json::<T>().await.map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub async fn health(&self) -> Result<HealthResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/health"))).await
    }

    /// A folder's folders and files (`None`: the top level).
    pub async fn list(&self, folder_id: Option<i64>) -> Result<Listing, ApiError> {
        self.send(self.http.get(self.url("/api/v1/files")).query(&ListParams { folder_id })).await
    }

    pub async fn create_folder(&self, input: &CreateFolder) -> Result<Folder, ApiError> {
        self.send(self.http.post(self.url("/api/v1/folders")).json(input)).await
    }

    /// Upload one file. Fails with 413 over the size limit or the quota.
    pub async fn upload(&self, folder_id: Option<i64>, name: &str, content: Vec<u8>) -> Result<FileMeta, ApiError> {
        self.upload_modified(folder_id, name, content, "").await
    }

    /// Upload one file and say when it was last changed (RFC 3339; empty:
    /// now).
    pub async fn upload_modified(
        &self,
        folder_id: Option<i64>,
        name: &str,
        content: Vec<u8>,
        modified_at: &str,
    ) -> Result<FileMeta, ApiError> {
        let mut form = reqwest::multipart::Form::new().text("modified", modified_at.to_string());
        if let Some(id) = folder_id {
            form = form.text("folder_id", id.to_string());
        }
        form = form.part("file", reqwest::multipart::Part::bytes(content).file_name(name.to_string()));
        let mut uploaded: Vec<FileMeta> = self.send(self.http.post(self.url("/api/v1/files")).multipart(form)).await?;
        uploaded.pop().ok_or_else(|| ApiError::Decode("no file in the answer".into()))
    }

    pub async fn get(&self, id: i64) -> Result<FileMeta, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/files/{id}")))).await
    }

    /// The file's content.
    pub async fn download(&self, id: i64) -> Result<Vec<u8>, ApiError> {
        let resp = self.send_raw(self.http.get(self.url(&format!("/api/v1/files/{id}/content")))).await?;
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| ApiError::Transport(e.to_string()))
    }

    pub async fn usage(&self) -> Result<Usage, ApiError> {
        self.send(self.http.get(self.url("/api/v1/usage"))).await
    }

    /// Move a file to the trash (restorable for the instance's trash
    /// days).
    pub async fn delete(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/api/v1/files/{id}")))).await.map(|_| ())
    }

    /// A JPEG thumbnail of an image file (404 for other types).
    pub async fn thumbnail(&self, id: i64) -> Result<Vec<u8>, ApiError> {
        let resp = self.send_raw(self.http.get(self.url(&format!("/api/v1/files/{id}/thumbnail")))).await?;
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| ApiError::Transport(e.to_string()))
    }

    /// Put a file into another folder (`None`: the top level).
    pub async fn move_file(&self, id: i64, folder_id: Option<i64>) -> Result<FileMeta, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/files/{id}/move"))).json(&MoveFile { folder_id })).await
    }

    /// Give a file another name (409 when the folder has it already).
    pub async fn rename_file(&self, id: i64, name: &str) -> Result<FileMeta, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/files/{id}/rename"))).json(&Rename { name: name.to_string() })).await
    }

    /// Give a folder another name (409 when its parent has it already).
    pub async fn rename_folder(&self, id: i64, name: &str) -> Result<Folder, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/folders/{id}/rename"))).json(&Rename { name: name.to_string() })).await
    }

    /// Put a folder into another one (`None`: the top level).
    pub async fn move_folder(&self, id: i64, parent_id: Option<i64>) -> Result<Folder, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/folders/{id}/move"))).json(&MoveFolder { parent_id })).await
    }

    // ---- Versions ----

    /// A file's versions, newest first.
    pub async fn versions(&self, id: i64) -> Result<Vec<FileVersion>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/files/{id}/versions")))).await
    }

    /// Upload new content as the file's next version (409 when it is the
    /// same content as the current one).
    pub async fn upload_version(&self, id: i64, content: Vec<u8>) -> Result<FileMeta, ApiError> {
        self.upload_version_modified(id, content, "").await
    }

    /// The same, saying when the content was last changed (RFC 3339;
    /// empty: now).
    pub async fn upload_version_modified(&self, id: i64, content: Vec<u8>, modified_at: &str) -> Result<FileMeta, ApiError> {
        let form = reqwest::multipart::Form::new()
            .text("modified", modified_at.to_string())
            .part("file", reqwest::multipart::Part::bytes(content).file_name("upload"));
        self.send(self.http.post(self.url(&format!("/api/v1/files/{id}/versions"))).multipart(form)).await
    }

    /// The content of one version.
    pub async fn download_version(&self, id: i64, number: i64) -> Result<Vec<u8>, ApiError> {
        let resp = self.send_raw(self.http.get(self.url(&format!("/api/v1/files/{id}/versions/{number}/content")))).await?;
        resp.bytes().await.map(|b| b.to_vec()).map_err(|e| ApiError::Transport(e.to_string()))
    }

    // ---- Attachments ----

    /// The files attached to a record, e.g. `Target::new("crm", "deal", 4)`.
    pub async fn attachments(&self, target: &Target) -> Result<Vec<Attachment>, ApiError> {
        let q = TargetParams { target: target.to_string(), file_id: None };
        self.send(self.http.get(self.url("/api/v1/attachments")).query(&q)).await
    }

    /// Attach a stored file to a record.
    pub async fn attach(&self, file_id: i64, target: &Target) -> Result<Attachment, ApiError> {
        self.send(self.http.post(self.url("/api/v1/attachments")).json(&Attach { file_id, target: target.to_string() })).await
    }

    /// Take a file off a record. A file that was only uploaded to records
    /// goes to the trash with its last attachment.
    pub async fn detach(&self, file_id: i64, target: &Target) -> Result<(), ApiError> {
        let q = TargetParams { target: target.to_string(), file_id: Some(file_id) };
        self.send_raw(self.http.delete(self.url("/api/v1/attachments")).query(&q)).await.map(|_| ())
    }

    /// Lock a file for a record it is attached to (ADR 86). Needs the
    /// stack secret as the token.
    pub async fn lock(&self, input: &LockFile) -> Result<FileMeta, ApiError> {
        self.send(self.http.post(self.url("/api/v1/attachments/lock")).json(input)).await
    }

    /// Upload a file straight to a record (not into a folder).
    pub async fn upload_attachment(&self, target: &Target, name: &str, content: Vec<u8>) -> Result<FileMeta, ApiError> {
        let form = reqwest::multipart::Form::new()
            .text("target", target.to_string())
            .part("file", reqwest::multipart::Part::bytes(content).file_name(name.to_string()));
        let mut uploaded: Vec<FileMeta> = self.send(self.http.post(self.url("/api/v1/files")).multipart(form)).await?;
        uploaded.pop().ok_or_else(|| ApiError::Decode("no file in the answer".into()))
    }

    /// The records a file is attached to.
    pub async fn file_targets(&self, id: i64) -> Result<Vec<Target>, ApiError> {
        self.send(self.http.get(self.url(&format!("/api/v1/files/{id}/attachments")))).await
    }

    // ---- Trash ----

    pub async fn trash(&self) -> Result<Vec<TrashedFile>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/trash"))).await
    }

    pub async fn restore(&self, id: i64) -> Result<FileMeta, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/trash/{id}/restore")))).await
    }

    /// Move a folder to the trash with everything in it.
    pub async fn delete_folder(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/api/v1/folders/{id}")))).await.map(|_| ())
    }

    /// The folders in the trash; files deleted on their own are in
    /// [`Self::trash`].
    pub async fn trashed_folders(&self) -> Result<Vec<TrashedFolder>, ApiError> {
        self.send(self.http.get(self.url("/api/v1/trash/folders"))).await
    }

    /// Bring a folder back with everything that was deleted with it.
    pub async fn restore_folder(&self, id: i64) -> Result<Folder, ApiError> {
        self.send(self.http.post(self.url(&format!("/api/v1/trash/folders/{id}/restore")))).await
    }

    /// Remove a folder in the trash for good, with everything in it (needs
    /// `files.delete`).
    pub async fn purge_folder(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/api/v1/trash/folders/{id}")))).await.map(|_| ())
    }

    /// Remove a file in the trash for good (needs `files.delete`).
    pub async fn purge(&self, id: i64) -> Result<(), ApiError> {
        self.send_raw(self.http.delete(self.url(&format!("/api/v1/trash/{id}")))).await.map(|_| ())
    }

    pub async fn search(&self, params: &SearchParams) -> Result<SearchResponse, ApiError> {
        self.send(self.http.get(self.url("/api/v1/search")).query(params)).await
    }
}
