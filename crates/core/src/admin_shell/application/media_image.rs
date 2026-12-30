//! Reading pictures of the media library: their size from the header, and small copies for the grid. Pictures come from
//! the outside, so every decoder runs with limits and off the request threads.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use std::io::{BufRead, Cursor, Seek};
use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, ImageResult, Limits, Rgb, RgbImage};
use laravel::storage::Bytes;

use crate::admin_shell::domain::media_library::{MAX_IMAGE_SIDE, MediaKind, THUMB_SIDE, check_dimensions};

/// Most memory one picture may take while it is unpacked.
const MAX_DECODE_BYTES: u64 = 128 * 1024 * 1024;
/// Most memory reading the header of a picture may take.
const MAX_HEADER_BYTES: u64 = 8 * 1024 * 1024;
/// Bytes per pixel the JPEG and WebP decoders may hold besides the picture itself (coefficients of a progressive JPEG,
/// the canvas and frame of an animation); they do not count them against the limit they are given.
const WORK_BYTES_PER_PIXEL: u64 = 8;
/// JPEG quality of a thumbnail.
const THUMB_QUALITY: u8 = 80;

/// The decoder of a kind of picture; `None` for a document.
const fn format_of(kind: MediaKind) -> Option<ImageFormat> {
    match kind {
        MediaKind::Jpeg => Some(ImageFormat::Jpeg),
        MediaKind::Png => Some(ImageFormat::Png),
        MediaKind::Gif => Some(ImageFormat::Gif),
        MediaKind::Webp => Some(ImageFormat::WebP),
        MediaKind::Pdf | MediaKind::Docx | MediaKind::Xlsx => None,
    }
}

/// Width and height of the picture in the file at `path`, read from its header; `None` when it is no readable picture of
/// `kind`.
///
/// # Errors
///
/// The background thread was cancelled.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn dimensions(path: PathBuf, kind: MediaKind) -> laravel::Result<Option<(u32, u32)>> {
    let Some(format) = format_of(kind) else {
        return Ok(None);
    };
    let read = laravel::task::spawn_blocking(move || {
        let mut reader = ImageReader::open(path).ok()?;
        reader.set_format(format);
        Some(header(reader).ok()?.dimensions())
    });
    Ok(read.await?)
}

/// The decoder of a picture once its header is read, within [`MAX_HEADER_BYTES`]: a colour profile of half a megabyte in the
/// file may unpack into gigabytes. One that does not fit is left out; the size is still read.
fn header<R: BufRead + Seek + 'static>(mut reader: ImageReader<R>) -> ImageResult<impl ImageDecoder> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_HEADER_BYTES);
    reader.limits(limits);
    reader.into_decoder()
}

/// A JPEG copy of the picture in `bytes`, at most [`THUMB_SIDE`] pixels on its longest side and turned the way its
/// camera noted; `None` when it cannot be read within the limits.
///
/// # Errors
///
/// The background thread was cancelled.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn thumbnail(bytes: Bytes) -> laravel::Result<Option<Vec<u8>>> {
    Ok(laravel::task::spawn_blocking(move || shrink(&bytes)).await?)
}

/// The work of [`thumbnail`].
fn shrink(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let format = reader.format()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    check_dimensions(width, height).ok()?;
    // WHY checked here too: not every decoder keeps to the limit by itself.
    let work = match format {
        ImageFormat::Jpeg | ImageFormat::WebP => u64::from(width) * u64::from(height) * WORK_BYTES_PER_PIXEL,
        _ => 0,
    };
    if decoder.total_bytes().saturating_add(work) > MAX_DECODE_BYTES {
        return None;
    }
    // WHY not for WebP: its decoder reserves as much memory as the file says its camera notes take, up to 4 GB, and a
    // worker that cannot get it is ended by the system.
    let orientation = match format {
        ImageFormat::Jpeg => decoder.orientation().ok()?,
        _ => Orientation::NoTransforms,
    };
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    if width.max(height) > THUMB_SIDE {
        picture = picture.thumbnail(THUMB_SIDE, THUMB_SIDE);
    }
    picture.apply_orientation(orientation);
    let mut out = Vec::new();
    on_white(&picture)
        .write_with_encoder(JpegEncoder::new_with_quality(&mut out, THUMB_QUALITY))
        .ok()?;
    Some(out)
}

/// The picture on a white background: JPEG has no transparency, and dropping it would turn clear areas black.
fn on_white(picture: &DynamicImage) -> RgbImage {
    let source = picture.to_rgba8();
    RgbImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, alpha] = source.get_pixel(x, y).0;
        let alpha = u32::from(alpha);
        let blend = |channel: u8| {
            let mixed = (u32::from(channel) * alpha + 255 * (255 - alpha)) / 255;
            u8::try_from(mixed).unwrap_or(u8::MAX)
        };
        Rgb([blend(r), blend(g), blend(b)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn encoded(picture: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, format).expect("encode");
        out.into_inner()
    }

    fn decoded(bytes: &[u8]) -> RgbImage {
        image::load_from_memory_with_format(bytes, ImageFormat::Jpeg)
            .expect("a JPEG")
            .to_rgb8()
    }

    /// A PNG chunk of type `kind`.
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(data);
        let length = u32::try_from(data.len()).expect("a small chunk").to_be_bytes();
        [&length, &kind[..], data, &crc.sum().to_be_bytes()].concat()
    }

    /// A small PNG whose colour profile unpacks into `size` zeros.
    fn with_profile(size: usize) -> Vec<u8> {
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::copy(&mut std::io::Read::take(std::io::repeat(0), size as u64), &mut packed).expect("pack");
        let profile = [&b"p\0\0"[..], &packed.finish().expect("packed")].concat();
        let png = encoded(&DynamicImage::new_rgb8(4, 3), ImageFormat::Png);
        // After the signature (8 bytes) and the header chunk (25).
        [&png[..33], &chunk(b"iCCP", &profile), &png[33..]].concat()
    }

    #[test]
    fn a_profile_that_unpacks_without_end_is_left_out() {
        let open = |bytes: Vec<u8>| ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
        let mut small = header(open(with_profile(1000))).expect("a picture");
        assert_eq!(
            small.icc_profile().expect("read").map(|profile| profile.len()),
            Some(1000)
        );
        let bomb = with_profile(64 * 1024 * 1024);
        assert!(bomb.len() < 200_000, "{} bytes in the file", bomb.len());
        let mut large = header(open(bomb)).expect("still a picture");
        assert_eq!(large.dimensions(), (4, 3));
        assert!(large.icc_profile().ok().flatten().is_none());
    }

    #[test]
    fn a_large_picture_shrinks_and_keeps_its_shape() {
        let picture = DynamicImage::new_rgb8(1600, 800);
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Gif, ImageFormat::WebP] {
            let thumb = decoded(&shrink(&encoded(&picture, format)).expect("thumbnail"));
            assert_eq!(thumb.dimensions(), (THUMB_SIDE, THUMB_SIDE / 2), "{format:?}");
        }
    }

    #[test]
    fn a_small_picture_is_not_enlarged() {
        let thumb = shrink(&encoded(&DynamicImage::new_rgb8(20, 10), ImageFormat::Png)).expect("thumbnail");
        assert_eq!(decoded(&thumb).dimensions(), (20, 10));
    }

    #[test]
    fn clear_areas_become_white() {
        let clear = DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([0, 0, 0, 0])));
        let thumb = decoded(&shrink(&encoded(&clear, ImageFormat::Png)).expect("thumbnail"));
        assert!(
            thumb.get_pixel(4, 4).0.iter().all(|c| *c > 250),
            "{:?}",
            thumb.get_pixel(4, 4)
        );
    }

    #[test]
    fn what_is_no_picture_gives_no_thumbnail() {
        assert_eq!(shrink(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        let mut cut = encoded(&DynamicImage::new_rgb8(400, 400), ImageFormat::Png);
        cut.truncate(60);
        assert_eq!(shrink(&cut), None);
        assert_eq!(shrink(&[]), None);
    }

    #[test]
    fn a_picture_that_needs_more_memory_than_the_limit_is_left_alone() {
        let grey = |width, height, format| encoded(&DynamicImage::new_luma8(width, height), format);
        assert!(
            shrink(&grey(6_000, 4_000, ImageFormat::Png)).is_some(),
            "24 MB of grey fits"
        );
        assert_eq!(
            shrink(&grey(6_000, 4_000, ImageFormat::Jpeg)),
            None,
            "a JPEG may need nine times that"
        );
        assert_eq!(
            shrink(&encoded(&DynamicImage::new_rgb8(9_000, 6_000), ImageFormat::Png)),
            None
        );
    }

    #[test]
    fn a_picture_is_turned_the_way_its_camera_noted() {
        // One EXIF entry: orientation (0x0112) 6, "turn a quarter to the right".
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new(&mut out);
        image::ImageEncoder::set_exif_metadata(&mut encoder, exif).expect("camera notes");
        DynamicImage::new_rgb8(40, 20)
            .write_with_encoder(encoder)
            .expect("encode");
        assert_eq!(decoded(&shrink(&out).expect("thumbnail")).dimensions(), (20, 40));
    }

    #[test]
    fn a_webp_with_lying_camera_notes_costs_nothing() {
        let plain = encoded(&DynamicImage::new_rgb8(2, 2), ImageFormat::WebP);
        let mut lying = b"RIFF\xff\xff\xff\x7fWEBPVP8X\x0a\0\0\0\x08\0\0\0\x01\0\0\x01\0\0".to_vec();
        lying.extend_from_slice(&plain[12..]);
        lying.extend_from_slice(b"EXIF\xff\xff\xff\x7f");
        // Reading the two gigabytes of notes it announces would fail, and there would be no thumbnail.
        assert!(shrink(&lying).is_some());
    }

    #[test]
    fn documents_have_no_picture_format() {
        assert!(format_of(MediaKind::Pdf).is_none());
    }
}
