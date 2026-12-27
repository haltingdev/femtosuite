//! Blob storage (ADR 36): the content of files, keyed by SHA-256 as
//! `sha256/ab/cd/abcd…` below the instance's own prefix (ADR 67). One
//! code path for both backends through the `object_store` crate:
//!
//! - S3-compatible (any such object storage in production; compose:
//!   RustFS) when `TINY_FILES_S3_BUCKET` is set;
//! - a local folder when `TINY_FILES_DIR` names one, or in dev mode
//!   (default `tiny-files-data`): tests and `scripts/dev.sh`. Without
//!   either the app refuses to start.

use std::path::Path as FsPath;
use std::sync::Arc;

use bytes::Bytes;
use futures::stream::BoxStream;
use futures::StreamExt;
use object_store::path::Path;
use object_store::{ObjectStore, ObjectStoreExt, WriteMultipart};
use tokio::io::AsyncReadExt;

/// Where an S3 bucket is and how to sign in to it.
#[derive(Clone, Debug)]
pub struct S3Config {
    pub bucket: String,
    /// `None`: AWS itself.
    pub endpoint: Option<String>,
    pub region: String,
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
}

#[derive(Clone)]
pub struct BlobStore {
    inner: Arc<dyn ObjectStore>,
    /// Every key of this instance starts with it (`i/<id>`); empty for
    /// an instance from before ADR 67.
    prefix: String,
    /// For the log: `s3://bucket` or the folder.
    pub location: String,
}

/// Where the environment says contents go.
#[derive(Debug)]
enum Backend {
    S3(S3Config),
    Local(String),
}

/// S3 when a bucket is named; a local folder only when one is named or
/// in dev mode. A missing bucket must not quietly put the contents on a
/// disk that nobody backs up (ADR 67).
fn backend(env: impl Fn(&str) -> Option<String>) -> anyhow::Result<Backend> {
    let env = |k: &str| env(k).filter(|v| !v.trim().is_empty());
    if let Some(bucket) = env("TINY_FILES_S3_BUCKET") {
        return Ok(Backend::S3(S3Config {
            bucket,
            endpoint: env("TINY_FILES_S3_ENDPOINT"),
            region: env("TINY_FILES_S3_REGION").unwrap_or_else(|| "us-east-1".into()),
            access_key_id: env("TINY_FILES_S3_ACCESS_KEY_ID"),
            secret_access_key: env("TINY_FILES_S3_SECRET_ACCESS_KEY"),
        }));
    }
    match env("TINY_FILES_DIR") {
        Some(dir) => Ok(Backend::Local(dir)),
        None if env("TINY_DEV").as_deref() == Some("1") => Ok(Backend::Local("tiny-files-data".into())),
        None => anyhow::bail!(
            "TINY_FILES_S3_BUCKET is not set: refusing to start without a place for file contents. Set it (with \
             TINY_FILES_S3_ENDPOINT and the access key), set TINY_FILES_DIR to keep contents in a local folder on \
             purpose, or TINY_DEV=1 for local dev."
        ),
    }
}

/// Part size for uploads to the store (S3 needs at least 5 MiB).
const PART: usize = 8 * 1024 * 1024;

impl BlobStore {
    /// From the environment, see [`backend`]:
    ///
    /// - `TINY_FILES_S3_BUCKET`, `TINY_FILES_S3_ENDPOINT` (e.g.
    ///   `https://s3.example.com`), `TINY_FILES_S3_REGION`
    ///   (default `us-east-1`), `TINY_FILES_S3_ACCESS_KEY_ID`,
    ///   `TINY_FILES_S3_SECRET_ACCESS_KEY`;
    /// - else `TINY_FILES_DIR` (in dev mode by default `tiny-files-data`).
    pub fn from_env() -> anyhow::Result<Self> {
        match backend(tiny_core::config::get)? {
            Backend::S3(cfg) => Self::s3(&cfg),
            Backend::Local(dir) => Self::local(dir),
        }
    }

    /// The store of the instance `pool` belongs to: its keys start with
    /// the prefix migration 0004 gave it.
    pub async fn for_instance(mut self, pool: &sqlx::SqlitePool) -> sqlx::Result<Self> {
        self.prefix = sqlx::query_scalar("SELECT prefix FROM blob_store WHERE id = 1").fetch_one(pool).await?;
        if !self.prefix.is_empty() {
            self.location = format!("{}/{}", self.location, self.prefix);
        }
        Ok(self)
    }

    /// An S3-compatible bucket (which must exist).
    pub fn s3(cfg: &S3Config) -> anyhow::Result<Self> {
        let mut b = object_store::aws::AmazonS3Builder::new()
            .with_bucket_name(&cfg.bucket)
            .with_region(&cfg.region)
            // Path-style URLs: RustFS and most non-AWS stores need them.
            .with_virtual_hosted_style_request(false);
        if let Some(endpoint) = &cfg.endpoint {
            b = b.with_allow_http(endpoint.starts_with("http://")).with_endpoint(endpoint);
        }
        if let (Some(id), Some(secret)) = (&cfg.access_key_id, &cfg.secret_access_key) {
            b = b.with_access_key_id(id).with_secret_access_key(secret);
        }
        Ok(Self { inner: Arc::new(b.build()?), prefix: String::new(), location: format!("s3://{}", cfg.bucket) })
    }

    /// A local folder (created if missing).
    pub fn local(dir: impl AsRef<FsPath>) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir.as_ref())?;
        let dir = dir.as_ref().canonicalize()?;
        let store = object_store::local::LocalFileSystem::new_with_prefix(&dir)?;
        Ok(Self { inner: Arc::new(store), prefix: String::new(), location: dir.display().to_string() })
    }

    fn key(&self, sha256: &str) -> Path {
        Path::from(format!("{}/{}", self.prefix, Self::unprefixed(sha256)))
    }

    /// The key from before instances had a prefix.
    fn unprefixed(sha256: &str) -> String {
        format!("sha256/{}/{}/{}", &sha256[0..2], &sha256[2..4], sha256)
    }

    /// Read a blob. While an update runs, the version before ADR 67 may
    /// still store an upload without the prefix; those stay readable.
    /// They are never written or deleted there: in a shared bucket they
    /// may belong to another instance.
    async fn read(&self, sha256: &str) -> object_store::Result<object_store::GetResult> {
        match self.inner.get(&self.key(sha256)).await {
            Err(object_store::Error::NotFound { .. }) if !self.prefix.is_empty() => {
                self.inner.get(&Path::from(Self::unprefixed(sha256))).await
            }
            other => other,
        }
    }

    pub async fn exists(&self, sha256: &str) -> object_store::Result<bool> {
        match self.inner.head(&self.key(sha256)).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Store the content of a local file under its hash (no-op when the
    /// blob is already there).
    pub async fn put_file(&self, sha256: &str, file: &FsPath) -> anyhow::Result<()> {
        if self.exists(sha256).await? {
            return Ok(());
        }
        let upload = self.inner.put_multipart(&self.key(sha256)).await?;
        let mut writer = WriteMultipart::new_with_chunk_size(upload, PART);
        let mut f = tokio::fs::File::open(file).await?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = f.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            writer.wait_for_capacity(4).await?;
            writer.write(&buf[..n]);
        }
        writer.finish().await?;
        Ok(())
    }

    /// The content as a stream of chunks.
    pub async fn get(&self, sha256: &str) -> object_store::Result<BoxStream<'static, object_store::Result<Bytes>>> {
        Ok(self.read(sha256).await?.into_stream().boxed())
    }

    /// Bytes `range` of the content.
    pub async fn get_range(
        &self,
        sha256: &str,
        range: std::ops::Range<u64>,
    ) -> object_store::Result<BoxStream<'static, object_store::Result<Bytes>>> {
        let options = || object_store::GetOptions { range: Some(range.clone().into()), ..Default::default() };
        let found = match self.inner.get_opts(&self.key(sha256), options()).await {
            Err(object_store::Error::NotFound { .. }) if !self.prefix.is_empty() => {
                self.inner.get_opts(&Path::from(Self::unprefixed(sha256)), options()).await
            }
            other => other,
        };
        Ok(found?.into_stream().boxed())
    }

    /// The whole content (small files only: MCP text).
    pub async fn get_bytes(&self, sha256: &str) -> object_store::Result<Bytes> {
        self.read(sha256).await?.bytes().await
    }

    /// Remove a blob and its thumbnail.
    pub async fn delete(&self, sha256: &str) -> object_store::Result<()> {
        for key in [self.key(sha256), self.thumb_key(sha256)] {
            match self.inner.delete(&key).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Thumbnails (plan files.md step 3) sit next to the blobs, under
    /// `thumb/ab/cd/<hash>.jpg`, one per content.
    fn thumb_key(&self, sha256: &str) -> Path {
        Path::from(format!("{}/thumb/{}/{}/{}.jpg", self.prefix, &sha256[0..2], &sha256[2..4], sha256))
    }

    /// A stored thumbnail, if one was made.
    pub async fn get_thumb(&self, sha256: &str) -> object_store::Result<Option<Bytes>> {
        match self.inner.get(&self.thumb_key(sha256)).await {
            Ok(r) => Ok(Some(r.bytes().await?)),
            Err(object_store::Error::NotFound { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn put_thumb(&self, sha256: &str, jpeg: Bytes) -> object_store::Result<()> {
        self.inner.put(&self.thumb_key(sha256), jpeg.into()).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(vars: &[(&str, &str)]) -> anyhow::Result<Backend> {
        backend(|k| vars.iter().find(|(name, _)| *name == k).map(|(_, v)| v.to_string()))
    }

    #[test]
    fn a_local_folder_only_on_purpose() {
        let err = from(&[]).unwrap_err().to_string();
        assert!(err.contains("TINY_FILES_S3_BUCKET") && err.contains("TINY_FILES_DIR"), "{err}");
        assert!(from(&[("TINY_FILES_S3_BUCKET", " "), ("TINY_DEV", "0")]).is_err());
        assert!(matches!(from(&[("TINY_DEV", "1")]), Ok(Backend::Local(d)) if d == "tiny-files-data"));
        assert!(matches!(from(&[("TINY_FILES_DIR", "/srv/files")]), Ok(Backend::Local(d)) if d == "/srv/files"));
        let s3 = from(&[("TINY_FILES_S3_BUCKET", "b"), ("TINY_FILES_DIR", "/srv/files")]);
        assert!(matches!(s3, Ok(Backend::S3(c)) if c.bucket == "b" && c.region == "us-east-1"));
    }
}
