//! What leaves the server of a photo or a PDF: upright, smaller pictures.
//! Whatever else a file holds stays here, such as where a photo was taken
//! or what is attached to a PDF or hidden in it.

use std::io::Cursor;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage};
use lopdf::{dictionary, Document, Object, Stream};
use tokio::sync::Semaphore;

/// Enough to read small print, and what the test was done with.
const LONG_SIDE: u32 = 2000;
/// A till receipt as a PDF is one narrow, long page: it stays this wide,
/// up to a length of [`MAX_LENGTH`].
const NARROW: f32 = 800.0;
const MAX_LENGTH: f32 = 6000.0;
const QUALITY: u8 = 85;
/// Phones reach 200 megapixels, but save 12 to 50 unless told otherwise.
const MAX_PIXELS: u64 = 64_000_000;
const MAX_SIDE: u32 = 20_000;
const MAX_ALLOC: u64 = 300_000_000;
/// The files come from strangers: one that takes longer isn't read.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A page as a JPEG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub jpeg: Vec<u8>,
    width: u32,
    height: u32,
}

/// The pages to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pages {
    pub sent: Vec<Page>,
    /// How many the file has.
    pub total: usize,
}

/// `None`: nothing we can or want to open. One file at a time, because an
/// open photo takes up to [`MAX_ALLOC`] of memory.
pub async fn prepare(content: Vec<u8>, max: usize) -> Option<Pages> {
    static SLOT: LazyLock<Arc<Semaphore>> = LazyLock::new(|| Arc::new(Semaphore::new(1)));
    let work = async {
        let slot = SLOT.clone().acquire_owned().await.ok()?;
        let work = move || {
            // Held until the work is done, also when nobody waits any more.
            let _slot = slot;
            if content.starts_with(b"%PDF-") {
                of_pdf(content, max)
            } else {
                smaller(&content).map(|page| Pages { sent: vec![page], total: 1 })
            }
        };
        tokio::task::spawn_blocking(work).await.ok()?
    };
    tokio::time::timeout(TIMEOUT, work).await.ok()?
}

/// Which of `total` pages are read when at most `max` may be: the first
/// ones, and the last, where the total often is.
fn chosen(total: usize, max: usize) -> Vec<usize> {
    if total <= max {
        return (0..total).collect();
    }
    let first = if max > 1 { max - 1 } else { 1 };
    (0..first).chain((max > 1).then_some(total - 1)).collect()
}

fn of_pdf(content: Vec<u8>, max: usize) -> Option<Pages> {
    let start = Instant::now();
    let pdf = Pdf::new(content).ok()?;
    let pages = pdf.pages();
    let (cache, settings) = (RenderCache::new(), InterpreterSettings::default());
    let mut sent = Vec::new();
    for at in chosen(pages.len(), max) {
        if start.elapsed() > TIMEOUT {
            return None;
        }
        let page = pages.get(at)?;
        let (width, height) = page.render_dimensions();
        let (long, short) = (width.max(height), width.min(height));
        if !(short >= 1.0 && long.is_finite()) {
            return None;
        }
        let scale = (LONG_SIDE as f32 / long).max(NARROW / short).min(MAX_LENGTH / long);
        let look = RenderSettings { x_scale: scale, y_scale: scale, bg_color: WHITE, ..Default::default() };
        let picture = hayro::render(page, &cache, &settings, &look);
        let (width, height) = (u32::from(picture.width()), u32::from(picture.height()));
        // On white nothing is transparent any more.
        let rgb = picture.data_as_u8_slice().as_chunks::<4>().0.iter().flat_map(|[r, g, b, _]| [*r, *g, *b]).collect();
        sent.push(encode(&RgbImage::from_raw(width, height, rgb)?)?);
    }
    (!sent.is_empty()).then_some(Pages { sent, total: pages.len() })
}

fn encode(picture: &RgbImage) -> Option<Page> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, QUALITY).encode_image(picture).ok()?;
    Some(Page { jpeg, width: picture.width(), height: picture.height() })
}

/// The pictures as one PDF, for a provider that takes one file.
pub fn as_pdf(pages: &[Page]) -> Option<Vec<u8>> {
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let mut kids: Vec<Object> = Vec::new();
    for p in pages {
        let (width, height) = (i64::from(p.width), i64::from(p.height));
        let look = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => width, "Height" => height,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
        };
        let picture = doc.add_object(Stream::new(look, p.jpeg.clone()).with_compression(false));
        let draw = doc.add_object(Stream::new(dictionary! {}, format!("q {width} 0 0 {height} 0 0 cm /P Do Q").into_bytes()));
        let page = dictionary! {
            "Type" => "Page", "Parent" => tree, "Contents" => draw,
            "MediaBox" => vec![0.into(), 0.into(), width.into(), height.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "P" => picture } },
        };
        kids.push(doc.add_object(page).into());
    }
    let count = kids.len() as i64;
    doc.objects.insert(tree, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).ok()?;
    Some(out)
}

fn smaller(content: &[u8]) -> Option<Page> {
    let format = image::guess_format(content).ok().filter(|f| matches!(f, ImageFormat::Jpeg | ImageFormat::Png))?;
    let mut reader = ImageReader::with_format(Cursor::new(content), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let upright = decoder.orientation().ok();
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if width.max(height) > LONG_SIDE {
        picture = picture.resize(LONG_SIDE, LONG_SIDE, image::imageops::FilterType::Triangle);
    }
    if let Some(upright) = upright {
        picture.apply_orientation(upright);
    }
    encode(&picture.into_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        JpegEncoder::new(&mut out).encode_image(&image::RgbImage::new(width, height)).unwrap();
        out
    }

    /// An EXIF block that says "turn right" and carries a text.
    fn with_exif(jpeg: &[u8]) -> Vec<u8> {
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0".to_vec();
        exif.extend_from_slice(b"N 52.5 E 13.4");
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xFF, 0xE1]);
        out.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(&exif);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn upright_small_and_without_metadata() {
        let photo = with_exif(&jpeg(3000, 1500));
        let sent = smaller(&photo).unwrap().jpeg;
        let picture = image::load_from_memory(&sent).unwrap();
        assert_eq!((picture.width(), picture.height()), (1000, 2000));
        let has = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).any(|w| w == what);
        assert!(has(&photo, b"N 52.5") && !has(&sent, b"N 52.5") && !has(&sent, b"Exif"));
    }

    #[test]
    fn a_small_one_keeps_its_size() {
        let picture = image::load_from_memory(&smaller(&jpeg(400, 900)).unwrap().jpeg).unwrap();
        assert_eq!((picture.width(), picture.height()), (400, 900));
    }

    #[test]
    fn what_is_too_large_or_no_picture_stays_here() {
        // A PNG header is enough to claim any size.
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::new(1, 1).write_to(&mut png, ImageFormat::Png).unwrap();
        let mut png = png.into_inner();
        png[16..24].copy_from_slice(&[0, 0, 0x40, 0, 0, 0, 0x40, 0]);
        for bad in [&png[..], &[0xFF, 0xD8, 0xFF, 0xE0], b"%PDF-1.7", b""] {
            assert_eq!(smaller(bad), None);
        }
    }

    fn page(width: u32, height: u32) -> Page {
        encode(&RgbImage::from_pixel(width, height, image::Rgb([200, 0, 0]))).unwrap()
    }

    #[test]
    fn a_long_pdf_is_read_at_both_ends() {
        assert_eq!(chosen(3, 10), [0, 1, 2]);
        assert_eq!(chosen(10, 10).len(), 10);
        assert_eq!(chosen(12, 4), [0, 1, 2, 11]);
        assert_eq!(chosen(12, 1), [0]);
        assert_eq!(chosen(0, 4), [0; 0]);
    }

    #[test]
    fn pages_of_a_pdf_become_pictures() {
        // A4 upright, then a narrow till receipt.
        let pdf = as_pdf(&[page(595, 842), page(200, 1000), page(595, 842)]).unwrap();
        let pages = of_pdf(pdf.clone(), 10).unwrap();
        let sizes: Vec<_> = pages.sent.iter().map(|p| (p.width, p.height)).collect();
        assert_eq!((pages.total, sizes.len()), (3, 3));
        assert!((1400..=1420).contains(&sizes[0].0) && (1999..=2000).contains(&sizes[0].1), "{sizes:?}");
        assert!((799..=800).contains(&sizes[1].0) && (3999..=4000).contains(&sizes[1].1), "{sizes:?}");
        let look = image::load_from_memory(&pages.sent[0].jpeg).unwrap().into_rgb8();
        let middle = look.get_pixel(700, 1000).0;
        assert!(middle[0] > 180 && middle[1] < 30 && middle[2] < 30, "{middle:?}");

        let short = of_pdf(pdf, 2).unwrap();
        assert_eq!((short.sent.len(), short.total), (2, 3));
    }

    #[test]
    fn a_broken_pdf_stays_here() {
        let whole = as_pdf(&[page(100, 100)]).unwrap();
        for bad in [b"%PDF-1.7".to_vec(), whole[..60].to_vec(), as_pdf(&[]).unwrap()] {
            assert_eq!(of_pdf(bad, 10), None);
        }
    }
}
