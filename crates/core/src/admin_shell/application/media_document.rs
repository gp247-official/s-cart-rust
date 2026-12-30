//! Telling Word and Excel files from any other zip archive: they are archives themselves, and only the list of parts
//! inside says which one it is (ADR-admin-shell-media-manager).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager
// @aidlc-adr ADR-admin-shell-media-manager

use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::PathBuf;

use zip::ZipReadOptions;
use zip::read::Config;
use zip::unstable::read::ZipIterable;

use crate::admin_shell::domain::media_library::MediaKind;

/// The part of an office file that names the type of every other part.
const PARTS_LIST: &str = "[Content_Types].xml";
/// Most bytes read of that list, unpacked.
const MAX_LIST_BYTES: u64 = 256 * 1024;
/// Most entries an office file has.
const MAX_ENTRIES: usize = 10_000;
/// Type of the main part of a Word document and of an Excel workbook. Files with macros have other types and are not
/// taken.
const MAIN_PARTS: [(&str, MediaKind); 2] = [
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        MediaKind::Docx,
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        MediaKind::Xlsx,
    ),
];

/// Kind of the office file at `path`; `None` for any other archive.
///
/// # Errors
///
/// The background thread was cancelled.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-media-manager
pub async fn office_kind(path: PathBuf) -> laravel::Result<Option<MediaKind>> {
    let read = laravel::task::spawn_blocking(move || kind_in(BufReader::new(File::open(path).ok()?)));
    Ok(read.await?)
}

/// The work of [`office_kind`]. The archive is walked entry by entry: its list of entries is the sender's to write, and
/// loading it whole would let a small file take hundreds of megabytes.
fn kind_in(file: impl Read + Seek) -> Option<MediaKind> {
    let mut archive = ZipIterable::try_new(file, Config::default()).ok()?;
    if archive.len() > MAX_ENTRIES {
        return None;
    }
    let files = archive.files().ok()?;
    let mut list = None;
    for entry in files.by_ref() {
        let entry = entry.ok()?;
        let name = entry.name().ok()?.into_owned();
        if name.ends_with("vbaProject.bin") {
            return None;
        }
        if name == PARTS_LIST {
            list = Some(entry);
        }
    }
    let mut parts = String::new();
    list?
        .with_reader(files.reader_mut(), ZipReadOptions::new())
        .ok()?
        .take(MAX_LIST_BYTES)
        .read_to_string(&mut parts)
        .ok()?;
    MAIN_PARTS
        .into_iter()
        .find(|(main, _)| parts.contains(&format!("\"{main}\"")))
        .map(|(_, kind)| kind)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use super::*;

    /// An archive with a list of parts naming `main`, and the entries `others`.
    fn archive(main: &str, others: &[&str]) -> Cursor<Vec<u8>> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        // WHY last: programs order the parts as they like.
        for name in others.iter().chain([&PARTS_LIST]) {
            writer.start_file(*name, options).unwrap();
            write!(writer, "<Types><Override ContentType=\"{main}\"/></Types>").unwrap();
        }
        writer.finish().unwrap()
    }

    #[test]
    fn office_files_are_told_by_their_main_part() {
        for (main, kind) in MAIN_PARTS {
            assert_eq!(kind_in(archive(main, &["docProps/app.xml"])), Some(kind));
        }
    }

    #[test]
    fn other_archives_and_files_with_macros_are_not_office_files() {
        let (word, _) = MAIN_PARTS[0];
        assert_eq!(kind_in(archive("application/java-archive", &["META-INF/a"])), None);
        assert_eq!(kind_in(archive(word, &["word/vbaProject.bin"])), None);
        assert_eq!(
            kind_in(archive("application/vnd.ms-word.document.macroEnabled.main+xml", &[])),
            None
        );
        assert_eq!(kind_in(Cursor::new(b"PK\x03\x04 cut short".to_vec())), None);
        let mut many = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..=MAX_ENTRIES {
            many.start_file(format!("{index}"), zip::write::SimpleFileOptions::default())
                .unwrap();
        }
        assert_eq!(kind_in(many.finish().unwrap()), None);
        let empty = zip::ZipWriter::new(Cursor::new(Vec::new())).finish().unwrap();
        assert_eq!(kind_in(empty), None);
    }
}
