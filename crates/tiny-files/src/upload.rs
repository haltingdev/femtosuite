//! Receiving an upload: the content streams to a temporary file while
//! it is hashed and counted, so memory stays flat and the size limit
//! holds before anything reaches the store. The type is sniffed from
//! the first bytes; the browser's claim is ignored.

use std::path::PathBuf;

use futures::{Stream, TryStreamExt};
use sha1::{Digest, Sha1};

/// Why an upload was not taken: too large, the request broke off, or
/// the temporary file could not be written.
pub use fundament_files::upload::StageError;

/// An upload waiting in a temporary file. The file is removed on drop.
pub struct Staged {
    pub path: PathBuf,
    pub sha256: String,
    pub sha1: String,
    pub size: i64,
    pub content_type: String,
    /// Owns the temporary file and removes it.
    _file: fundament_files::upload::Staged,
}

/// Where uploads are staged: `TINY_FILES_TMP_DIR`, else the system
/// temp folder. Uploads can be several GB, so in a container this
/// belongs on the data volume, not the root disk.
pub fn staging_dir() -> std::path::PathBuf {
    std::env::var_os("TINY_FILES_TMP_DIR").filter(|v| !v.is_empty()).map(Into::into).unwrap_or_else(std::env::temp_dir)
}

/// Write `field` to a temporary file, at most `max_bytes`. The
/// staging is fundament's (`fundament_files::upload::stage`, ADR 73):
/// the file is readable by this process's user only. The type is
/// sniffed here ([`sniff`]), and the SHA-1 computed on the way: sync
/// clients compare that one (ADR 81). Files are named by the SHA-256.
pub async fn stage(field: axum::extract::multipart::Field<'_>, max_bytes: i64) -> Result<Staged, StageError> {
    stage_stream(field, max_bytes).await
}

/// [`stage`] for any stream of chunks, such as the body of a `PUT`.
pub async fn stage_stream<S, E>(content: S, max_bytes: i64) -> Result<Staged, StageError>
where
    S: Stream<Item = Result<bytes::Bytes, E>> + Unpin,
    E: std::fmt::Display,
{
    let max_bytes = u64::try_from(max_bytes).unwrap_or(0);
    let mut sha1 = Sha1::new();
    let body = content.inspect_ok(|chunk| sha1.update(chunk));
    let mut file = fundament_files::upload::stage(body, max_bytes, &staging_dir()).await?;
    Ok(Staged {
        path: file.path.clone(),
        sha256: std::mem::take(&mut file.sha256),
        sha1: hex(sha1),
        // Within `max_bytes`, which came from an i64.
        size: i64::try_from(file.size).unwrap_or(i64::MAX),
        content_type: sniff(&file.head),
        _file: file,
    })
}

/// The hex SHA-1 of a stored content.
pub async fn sha1_of<E>(mut content: impl Stream<Item = Result<bytes::Bytes, E>> + Unpin) -> Result<String, E> {
    let mut sha1 = Sha1::new();
    while let Some(chunk) = content.try_next().await? {
        sha1.update(&chunk);
    }
    Ok(hex(sha1))
}

fn hex(sha1: Sha1) -> String {
    format!("{:x}", sha1.finalize())
}

/// The content type from the first bytes: a known signature, else text
/// when it is valid UTF-8 without NULs, else `application/octet-stream`.
/// SVG comes out as `text/plain`; HTML and XML keep their own type.
/// Neither is ever rendered: downloads are sent as attachments with a
/// sandbox (`api::content_response`).
///
/// Ours, not fundament's `sniff`: that one names HTML and XML
/// `text/plain` and knows fewer formats (an older `infer`), which would
/// change the type shown for files (ADR 73).
pub fn sniff(head: &[u8]) -> String {
    if let Some(kind) = infer::get(head) {
        return kind.mime_type().to_string();
    }
    if head.is_empty() {
        return "text/plain".into();
    }
    // A UTF-8 sequence may be cut at the end of the sample.
    let valid = match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 >= head.len(),
    };
    if valid && !head.contains(&0) {
        "text/plain".into()
    } else {
        "application/octet-stream".into()
    }
}

#[cfg(test)]
mod tests {
    use super::sniff;

    #[test]
    fn sniffing() {
        assert_eq!(sniff(b"%PDF-1.7\n..."), "application/pdf");
        assert_eq!(sniff(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0]), "image/png");
        assert_eq!(sniff("Grüße, plain text".as_bytes()), "text/plain");
        assert_eq!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'><script>x</script></svg>"), "text/plain");
        assert_eq!(sniff(&[0, 1, 2, 3, 255]), "application/octet-stream");
        // Named for what they are; never rendered (see `sniff`).
        assert_eq!(sniff(b"<!DOCTYPE html><html><script>x</script></html>"), "text/html");
        assert_eq!(sniff(b"<?xml version=\"1.0\"?><a/>"), "text/xml");
    }
}
