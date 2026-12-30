//! Takes the notes of the camera out of a picture before the shop publishes it: a photo of a phone says where and when it
//! was taken, and with what. How the picture is turned is kept, or it would show lying on its side.
//!
//! Only the boxes around the picture are read; the picture itself is copied as it is, so nothing is lost. A file that is not
//! built as expected is left alone (`None`).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use crate::admin_shell::domain::media_library::MediaKind;

/// Start of the camera notes inside a JPEG segment.
const EXIF: &[u8] = b"Exif\0\0";
/// First bytes of every PNG.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// PNG chunks holding texts, camera notes and dates.
const PNG_NOTES: [&[u8]; 5] = [b"eXIf", b"tEXt", b"zTXt", b"iTXt", b"tIME"];
/// Bits of the WebP header saying that the file has camera notes and an XMP text.
const WEBP_EXIF: u8 = 0x08;
const WEBP_XMP: u8 = 0x04;
/// Tag of the orientation.
const ORIENTATION: u16 = 0x0112;

/// A picture whose notes were found but could not be taken out: its file is not built as it should.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the camera notes of the picture cannot be taken out")]
pub struct NotesStay;

/// `bytes` of a picture of `kind` without what its camera or editor noted, except how it is turned; `None` when there is
/// nothing to take out.
///
/// # Errors
///
/// [`NotesStay`] for a broken file that holds such notes.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub fn without_notes(kind: MediaKind, bytes: &[u8]) -> Result<Option<Vec<u8>>, NotesStay> {
    let (clean, marks): (_, &[&[u8]]) = match kind {
        MediaKind::Jpeg => (jpeg(bytes), &[EXIF, b"http://ns.adobe.com/xap/"]),
        MediaKind::Png => (png(bytes), &[b"eXIf", b"iTXt", b"tEXt", b"zTXt"]),
        MediaKind::Webp => (webp(bytes), &[b"EXIF", b"XMP "]),
        _ => return Ok(None),
    };
    match clean {
        Some(clean) => Ok((clean != bytes).then_some(clean)),
        None if marks
            .iter()
            .any(|mark| bytes.windows(mark.len()).any(|part| part == *mark)) =>
        {
            Err(NotesStay)
        }
        None => Ok(None),
    }
}

/// The two bytes at `at`, most significant first.
fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(usize::from(u16::from_be_bytes(pair.try_into().ok()?)))
}

/// A JPEG up to the end of its picture: what follows is a second one, or the film of a "live" photo, with notes of its own.
fn jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut out = vec![0xff, 0xd8];
    let mut at = 2;
    loop {
        // Fill bytes may stand before a marker.
        while bytes.get(at) == Some(&0xff) && bytes.get(at + 1) == Some(&0xff) {
            at += 1;
        }
        if bytes.get(at) != Some(&0xff) {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        if marker == 0xd9 {
            out.extend([0xff, 0xd9]);
            return Some(out);
        }
        let end = (at + 2).checked_add(be16(bytes, at + 2)?)?;
        let segment = bytes.get(at..end)?;
        let body = segment.get(4..)?;
        match marker {
            0xe1 if body.starts_with(EXIF) => {
                if let Some(turned) = orientation(&body[EXIF.len()..]) {
                    let notes = [EXIF, &oriented(turned)].concat();
                    out.extend([0xff, 0xe1]);
                    out.extend(u16::try_from(notes.len() + 2).ok()?.to_be_bytes());
                    out.extend(notes);
                }
            }
            // XMP; the list of pictures behind this one; the notes of editors and press agencies; comments.
            0xe1 | 0xed | 0xfe => {}
            0xe2 if body.starts_with(b"MPF\0") => {}
            _ => out.extend(segment),
        }
        at = end;
        if marker == 0xda {
            let picture = at;
            // Inside the picture 0xff is followed by a zero or a restart marker; anything else is the next segment.
            loop {
                match (bytes.get(at), bytes.get(at + 1)) {
                    (Some(0xff), Some(next)) if !matches!(next, 0x00 | 0xd0..=0xd7 | 0xff) => break,
                    (Some(_), Some(_)) => at += 1,
                    // Cut off, or without its end mark: browsers show it all the same.
                    _ => {
                        out.extend(&bytes[picture..]);
                        out.extend([0xff, 0xd9]);
                        return Some(out);
                    }
                }
            }
            out.extend(&bytes[picture..at]);
        }
    }
}

/// A PNG up to its last chunk.
fn png(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = bytes.strip_prefix(PNG).map(|_| PNG.to_vec())?;
    let mut at = PNG.len();
    loop {
        let length = usize::try_from(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?)).ok()?;
        let end = at.checked_add(12)?.checked_add(length)?;
        let chunk = bytes.get(at..end)?;
        let (kind, data) = (&chunk[4..8], &chunk[8..8 + length]);
        if !PNG_NOTES.contains(&kind) {
            out.extend(chunk);
        } else if let (b"eXIf", Some(turned)) = (kind, orientation(data)) {
            let named = [&b"eXIf"[..], &oriented(turned)].concat();
            let mut crc = flate2::Crc::new();
            crc.update(&named);
            out.extend(u32::try_from(named.len() - 4).ok()?.to_be_bytes());
            out.extend(named);
            out.extend(crc.sum().to_be_bytes());
        }
        at = end;
        // Without its last chunk a picture still shows.
        if kind == b"IEND" || at == bytes.len() {
            return Some(out);
        }
    }
}

/// A WebP: a list of chunks behind a header with their total size.
fn webp(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WEBP" {
        return None;
    }
    // What stands behind the size the file gives itself is not part of the picture.
    let size = usize::try_from(u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?)).ok()?;
    let bytes = bytes.get(..size.checked_add(8)?).unwrap_or(bytes);
    let mut chunks: Vec<u8> = Vec::with_capacity(bytes.len());
    let (mut at, mut flags_at, mut kept) = (12, None, false);
    while at < bytes.len() {
        let length = usize::try_from(u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?)).ok()?;
        let data = bytes.get(at + 8..(at + 8).checked_add(length)?)?;
        // Chunks of an odd size are followed by a zero.
        let end = at + 8 + length + length % 2;
        match bytes.get(at..at + 4)? {
            b"EXIF" => {
                if let Some(turned) = orientation(data.strip_prefix(EXIF).unwrap_or(data)) {
                    let notes = oriented(turned);
                    chunks.extend(b"EXIF");
                    chunks.extend(u32::try_from(notes.len()).ok()?.to_le_bytes());
                    chunks.extend(notes);
                    kept = true;
                }
            }
            b"XMP " => {}
            name => {
                if name == b"VP8X" && length > 0 {
                    flags_at = Some(chunks.len() + 8);
                }
                chunks.extend(&bytes[at..at + 8 + length]);
                chunks.resize(chunks.len() + length % 2, 0);
            }
        }
        at = end;
    }
    if let Some(flags) = flags_at.and_then(|at| chunks.get_mut(at)) {
        *flags &= !(WEBP_XMP | if kept { 0 } else { WEBP_EXIF });
    }
    let size = u32::try_from(chunks.len() + 4).ok()?;
    Some([&b"RIFF"[..], &size.to_le_bytes(), b"WEBP", &chunks].concat())
}

/// How the picture is turned, from its camera notes; `None` when it stands as it is.
fn orientation(notes: &[u8]) -> Option<u8> {
    let little = match notes.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let pair: [u8; 2] = notes.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    };
    let first: [u8; 4] = notes.get(4..8)?.try_into().ok()?;
    let list = if little {
        u32::from_le_bytes(first)
    } else {
        u32::from_be_bytes(first)
    };
    let list = usize::try_from(list).ok()?;
    (0..usize::from(short(list)?))
        .map(|entry| list.checked_add(2 + entry * 12))
        .find(|at| at.and_then(short) == Some(ORIENTATION))
        .flatten()
        .and_then(|at| short(at.checked_add(8)?))
        .and_then(|turned| u8::try_from(turned).ok())
        .filter(|turned| (2..=8).contains(turned))
}

/// Camera notes saying only that the picture is `turned`.
fn oriented(turned: u8) -> [u8; 26] {
    let mut notes = *b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\0\0\0\0\0\0\0\0";
    notes[18] = turned;
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::metadata::Orientation;
    use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageFormat, ImageReader};
    use std::io::Cursor;

    /// Camera notes with an orientation and a text standing for a place, in the byte order of most cameras.
    fn notes(turned: u8) -> Vec<u8> {
        let mut notes = b"MM\0*\0\0\0\x08\0\x02\x01\x0f\0\x02\0\0\0\x0a\0\0\0\x26\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        notes.extend([turned, 0, 0, 0, 0, 0, 0]);
        notes.extend(b"HANOI 21.0\0");
        notes
    }

    fn picture() -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(31, 17, |x, y| {
            image::Rgb([u8::try_from(x * 7).unwrap(), u8::try_from(y * 9).unwrap(), 90])
        }))
    }

    fn holds(bytes: &[u8], text: &[u8]) -> bool {
        bytes.windows(text.len()).any(|part| part == text)
    }

    /// Orientation and pixels as a program showing the picture reads them.
    fn shown(bytes: &[u8], format: ImageFormat) -> (Orientation, DynamicImage) {
        let mut decoder = ImageReader::with_format(Cursor::new(bytes), format)
            .into_decoder()
            .expect("a picture");
        let turned = decoder.orientation().expect("orientation");
        (turned, DynamicImage::from_decoder(decoder).expect("pixels"))
    }

    #[test]
    fn a_photo_keeps_its_picture_and_how_it_is_turned_but_not_where_it_was_taken() {
        let rgb = picture().to_rgb8();
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(notes(6)).expect("notes");
        encoder
            .write_image(&rgb, 31, 17, image::ExtendedColorType::Rgb8)
            .expect("encode");
        // A second picture behind the first, as phones add.
        jpeg.extend(b"\xff\xd8\xff\xe1\0\x12Exif\0\0HANOI 21.0\xff\xd9");
        assert!(holds(&jpeg, b"HANOI"));
        let clean = without_notes(MediaKind::Jpeg, &jpeg)
            .expect("readable")
            .expect("cleaned");
        assert!(!holds(&clean, b"HANOI"));
        assert_eq!(shown(&clean, ImageFormat::Jpeg), shown(&jpeg, ImageFormat::Jpeg));
        assert_eq!(shown(&clean, ImageFormat::Jpeg).0, Orientation::Rotate90);
        assert_eq!(
            without_notes(MediaKind::Jpeg, &clean),
            Ok(None),
            "nothing left to take out"
        );
    }

    #[test]
    fn png_and_webp_lose_their_notes_too() {
        let mut png = Cursor::new(Vec::new());
        picture().write_to(&mut png, ImageFormat::Png).expect("encode");
        let png = png.into_inner();
        let note = |kind: &[u8], data: &[u8]| {
            let mut crc = flate2::Crc::new();
            crc.update(kind);
            crc.update(data);
            [
                &u32::try_from(data.len()).unwrap().to_be_bytes()[..],
                kind,
                data,
                &crc.sum().to_be_bytes(),
            ]
            .concat()
        };
        let noted = [
            &png[..33],
            &note(b"eXIf", &notes(3)),
            &note(b"tEXt", b"Comment\0HANOI"),
            &png[33..],
        ]
        .concat();
        let clean = without_notes(MediaKind::Png, &noted)
            .expect("readable")
            .expect("cleaned");
        assert!(!holds(&clean, b"HANOI") && holds(&clean, b"eXIf"));
        assert_eq!(shown(&clean, ImageFormat::Png).1, picture());

        let mut webp = Cursor::new(Vec::new());
        picture().write_to(&mut webp, ImageFormat::WebP).expect("encode");
        let plain = webp.into_inner();
        let riff = |kind: &[u8], data: &[u8]| {
            let mut chunk = [kind, &u32::try_from(data.len()).unwrap().to_le_bytes(), data].concat();
            chunk.resize(chunk.len() + data.len() % 2, 0);
            chunk
        };
        let header = riff(b"VP8X", &[WEBP_EXIF | WEBP_XMP, 0, 0, 0, 30, 0, 0, 16, 0, 0]);
        let chunks = [
            header,
            plain[12..].to_vec(),
            riff(b"EXIF", &notes(6)),
            riff(b"XMP ", b"HANOI"),
        ]
        .concat();
        let size = u32::try_from(chunks.len() + 4).unwrap().to_le_bytes();
        let noted = [&b"RIFF"[..], &size, b"WEBP", &chunks].concat();
        let clean = without_notes(MediaKind::Webp, &noted)
            .expect("readable")
            .expect("cleaned");
        assert!(!holds(&clean, b"HANOI") && !holds(&clean, b"XMP "));
        assert_eq!(shown(&clean, ImageFormat::WebP), (Orientation::Rotate90, picture()));
        assert_eq!(without_notes(MediaKind::Webp, &plain), Ok(None));
        let trailing = [&noted[..], b"\0"].concat();
        assert_eq!(without_notes(MediaKind::Webp, &trailing), Ok(Some(clean)));
    }

    #[test]
    fn a_broken_file_is_left_alone_unless_it_tells_a_place() {
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(notes(6)).expect("notes");
        encoder
            .write_image(&picture().to_rgb8(), 31, 17, image::ExtendedColorType::Rgb8)
            .expect("encode");
        for end in 0..jpeg.len() {
            match without_notes(MediaKind::Jpeg, &jpeg[..end]) {
                Ok(Some(clean)) => assert!(!holds(&clean, b"HANOI"), "{end}"),
                Ok(None) => assert!(!holds(&jpeg[..end], EXIF), "{end}"),
                Err(NotesStay) => {}
            }
        }
        // Its end mark is missing, as some programs leave it.
        let open = without_notes(MediaKind::Jpeg, &jpeg[..jpeg.len() - 2])
            .expect("readable")
            .expect("cleaned");
        assert_eq!(
            open,
            without_notes(MediaKind::Jpeg, &jpeg)
                .expect("readable")
                .expect("cleaned")
        );
        for kind in [MediaKind::Png, MediaKind::Webp, MediaKind::Gif, MediaKind::Pdf] {
            assert_eq!(without_notes(kind, b"no picture"), Ok(None));
        }
        assert_eq!(orientation(b"II*\0\xff\xff\xff\xff"), None);
    }
}
