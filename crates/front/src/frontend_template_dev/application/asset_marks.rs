//! The mark a package file carries in its address (`?id=…`), taken from its contents, so a browser that keeps a file
//! for a year asks for it again as soon as it changes, whatever the version of the package says. Same form as the mark
//! the framework gives the files of crates (`vendor_asset`).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use gp247_core::plugin_manager::application::verifier::sha256_hex;

/// Length of a mark.
const MARK_LENGTH: usize = 16;
/// Most marks remembered; the memory starts again beyond, which only costs reading the files once more.
const MOST_MARKS: usize = 4096;

/// What a file looked like when its mark was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    modified: SystemTime,
    length: u64,
}

/// Marks by file, so a page does not read its stylesheet to print the address.
static MARKS: LazyLock<Mutex<HashMap<PathBuf, (Look, String)>>> = LazyLock::new(Mutex::default);

/// The mark of a file with these `contents`.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn mark_of(contents: &[u8]) -> String {
    let mut mark = sha256_hex(contents);
    mark.truncate(MARK_LENGTH);
    mark
}

/// `url` with the mark of `file`, the file it leads to; `url` alone when the file cannot be read, so it still loads and
/// is only kept for a shorter time. Blocking I/O.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn marked(url: &str, file: &Path) -> String {
    file_mark(file).map_or_else(|| url.to_string(), |mark| format!("{url}?id={mark}"))
}

/// The mark of `file`, taken again when the file was written since.
fn file_mark(file: &Path) -> Option<String> {
    let metadata = std::fs::metadata(file).ok()?;
    let look = Look {
        modified: metadata.modified().ok()?,
        length: metadata.len(),
    };
    let known = |marks: &HashMap<PathBuf, (Look, String)>| {
        marks
            .get(file)
            .filter(|(seen, _)| *seen == look)
            .map(|(_, mark)| mark.clone())
    };
    if let Some(mark) = known(&MARKS.lock().unwrap_or_else(PoisonError::into_inner)) {
        return Some(mark);
    }
    let mark = mark_of(&std::fs::read(file).ok()?);
    let mut marks = MARKS.lock().unwrap_or_else(PoisonError::into_inner);
    if marks.len() >= MOST_MARKS {
        marks.clear();
    }
    marks.insert(file.to_path_buf(), (look, mark.clone()));
    Some(mark)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_follows_the_contents() {
        let file = std::env::temp_dir().join(format!("gp247-asset-mark-{}.css", std::process::id()));
        std::fs::write(&file, "p{}").unwrap();
        let first = marked("/a.css", &file);
        assert_eq!(first, format!("/a.css?id={}", mark_of(b"p{}")));
        assert_eq!(first.len(), "/a.css?id=".len() + MARK_LENGTH);
        assert_eq!(marked("/a.css", &file), first);
        std::fs::write(&file, "p{color:red}").unwrap();
        assert_eq!(
            marked("/a.css", &file),
            format!("/a.css?id={}", mark_of(b"p{color:red}"))
        );
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_has_no_mark() {
        assert_eq!(marked("/a.css", Path::new("no/such/file.css")), "/a.css");
    }
}
