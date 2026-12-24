//! Thumbnails for images (plan files.md step 3, ADR 45): made on first
//! request, at most 256 px on the longer side, as JPEG on white, and
//! kept in the store next to the blob, so every file with that content
//! shares one. A picture that can't be decoded gets none (the UI shows
//! the icon); decoding runs off the async threads, with limits against
//! decompression bombs: a pixel budget per picture, few decodes at a
//! time, and one per content however many ask for it.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock};

use bytes::Bytes;
use image::ImageDecoder;
use tokio::sync::Semaphore;

use crate::AppState;

/// The longer side of a thumbnail, in pixels.
pub const SIZE: u32 = 256;
/// Larger pictures are not decoded (bytes).
const MAX_SOURCE: i64 = 50_000_000;
/// Largest width or height that is decoded.
const MAX_SIDE: u32 = 16_000;
/// Most pixels that are decoded (a 40 megapixel photo).
const MAX_PIXELS: u64 = 40_000_000;
/// Most memory one decode may take: `MAX_PIXELS` as RGBA, 8 bits each,
/// and some room.
const MAX_ALLOC: u64 = 192 * 1024 * 1024;
/// Decodes at the same time, in the whole process.
const MAX_DECODES: usize = 2;

/// Whether a type gets a thumbnail.
pub fn supported(content_type: &str) -> bool {
    matches!(content_type, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/bmp")
}

/// Contents that failed to decode in this process: not tried again.
fn failed() -> &'static Mutex<HashSet<String>> {
    static FAILED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    FAILED.get_or_init(|| Mutex::new(HashSet::new()))
}

fn decodes() -> &'static Semaphore {
    static DECODES: Semaphore = Semaphore::const_new(MAX_DECODES);
    &DECODES
}

/// Contents whose thumbnail is being made: one lock each.
fn in_flight() -> &'static Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>> {
    static IN_FLIGHT: OnceLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    IN_FLIGHT.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A place in [`in_flight`]; the entry goes with its last holder, also
/// when the request is dropped half-way.
struct Turn {
    sha256: String,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Turn {
    fn of(sha256: &str) -> Self {
        let lock = in_flight().lock().unwrap().entry(sha256.to_string()).or_default().clone();
        Self { sha256: sha256.to_string(), lock }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut map = in_flight().lock().unwrap();
        // The map's and ours: nobody else is waiting.
        if Arc::strong_count(&self.lock) <= 2 {
            map.remove(&self.sha256);
        }
    }
}

/// The stored thumbnail, if there is one.
async fn stored(state: &AppState, sha256: &str) -> Option<Bytes> {
    match state.store.get_thumb(sha256).await {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!("thumbnail of {sha256} unreadable: {e}");
            None
        }
    }
}

fn has_failed(sha256: &str) -> bool {
    failed().lock().unwrap().contains(sha256)
}

/// The thumbnail of a content (`None`: this one gets none).
pub async fn get(state: &AppState, sha256: &str, content_type: &str, size: i64) -> Option<Bytes> {
    if !supported(content_type) || size > MAX_SOURCE || has_failed(sha256) {
        return None;
    }
    if let Some(b) = stored(state, sha256).await {
        return Some(b);
    }
    // One request per content makes it, the others wait for the result;
    // and only a few contents at a time, before the source is loaded.
    let turn = Turn::of(sha256);
    let _mine = turn.lock.lock().await;
    let _permit = decodes().acquire().await.ok()?;
    if has_failed(sha256) {
        return None;
    }
    if let Some(b) = stored(state, sha256).await {
        return Some(b);
    }
    let source = state.store.get_bytes(sha256).await.ok()?;
    let made = tokio::task::spawn_blocking(move || make(&source)).await.ok().flatten();
    let Some(jpeg) = made else {
        failed().lock().unwrap().insert(sha256.to_string());
        return None;
    };
    let jpeg = Bytes::from(jpeg);
    if let Err(e) = state.store.put_thumb(sha256, jpeg.clone()).await {
        // Served anyway; made again next time.
        tracing::warn!("thumbnail of {sha256} not stored: {e}");
    }
    Some(jpeg)
}

/// Decode, shrink, flatten onto white, encode as JPEG.
pub fn make(source: &[u8]) -> Option<Vec<u8>> {
    let mut reader = image::ImageReader::new(Cursor::new(source)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    // Checked before any pixel is decoded.
    let decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > MAX_PIXELS || decoder.total_bytes() > MAX_ALLOC {
        return None;
    }
    let img = image::DynamicImage::from_decoder(decoder).ok()?;
    let small = img.thumbnail(SIZE, SIZE).to_rgba8();
    let mut flat = image::RgbImage::new(small.width(), small.height());
    for (x, y, p) in small.enumerate_pixels() {
        let a = p[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        flat.put_pixel(x, y, image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])]));
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&flat).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_and_flattens() {
        let mut img = image::RgbaImage::new(1000, 500);
        for p in img.pixels_mut() {
            *p = image::Rgba([255, 0, 0, 0]);
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let jpeg = make(&png).unwrap();
        let back = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        assert_eq!((back.width(), back.height()), (256, 128));
        // Fully transparent becomes white, not black.
        assert!(back.get_pixel(10, 10)[1] > 240, "{:?}", back.get_pixel(10, 10));
        assert!(make(b"not an image").is_none());
    }

    #[test]
    fn over_the_pixel_budget_gets_none() {
        let png = |w, h| {
            let mut out = Vec::new();
            image::DynamicImage::ImageLuma8(image::GrayImage::new(w, h))
                .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        assert!(make(&png(8000, 5000)).is_some(), "40 megapixels");
        assert!(make(&png(8000, 5001)).is_none());
    }
}
