//! Path rules and size limits shared by zip and directory packages of every tier, and the files a declarative
//! (P1) package may contain. Template (P0) files are checked by the template validator of `gp247-front`.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-zip-intake-hardening

use std::collections::BTreeSet;

use super::errors::{PackageProblem, ProblemCode};

/// Most entries (files and directories) in one package.
pub const MAX_ENTRIES: usize = 2000;
/// Largest single file, in bytes, counted on the bytes really read.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Largest package once extracted, in bytes.
pub const MAX_PACKAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Largest zip accepted, in bytes.
pub const MAX_ZIP_BYTES: u64 = 25 * 1024 * 1024;
/// Highest expansion of one entry (uncompressed / compressed).
pub const MAX_COMPRESSION_RATIO: u64 = 100;
/// Deepest path, counted in segments (`views/blocks/a.html` is 3).
pub const MAX_DEPTH: usize = 8;
/// The manifest at the package root.
pub const MANIFEST_FILE: &str = "gp247.json";
/// The signed list of file checksums.
pub const CHECKSUMS_FILE: &str = "checksums.json";
/// The signature over `checksums.json`.
pub const SIGNATURE_FILE: &str = "signature";

/// Extensions a package may serve under `public/` (same list as the template asset route).
pub const ASSET_EXTENSIONS: [&str; 18] = [
    "css", "js", "mjs", "map", "png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico", "woff", "woff2", "ttf",
    "otf", "json", "txt",
];

/// Checks that `path` is a plain relative path: only `[A-Za-z0-9_./-]`, no empty, `.` or `..` segment, no segment
/// starting with a dot, at most [`MAX_DEPTH`] segments. Returns the path unchanged when acceptable.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn plain_path(path: &str) -> Option<&str> {
    if path.is_empty() || !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(&b)) {
        return None;
    }
    let mut depth = 0;
    for segment in path.split('/') {
        depth += 1;
        if segment.is_empty() || segment.starts_with('.') {
            return None;
        }
    }
    (depth <= MAX_DEPTH).then_some(path)
}

/// Whether `path` is `checksums.json` or `signature` (integrity files, not covered by the checksums).
pub fn is_integrity_file(path: &str) -> bool {
    path == CHECKSUMS_FILE || path == SIGNATURE_FILE
}

/// Lower-case extension of the last segment, `None` when it has none or the stem is empty.
fn extension(path: &str) -> Option<String> {
    let file = path.rsplit('/').next()?;
    let (stem, ext) = file.rsplit_once('.')?;
    (!stem.is_empty()).then(|| ext.to_ascii_lowercase())
}

/// Whether `path` runs in the shopper's browser (`.js` / `.mjs`), which needs `storefront.scripts`.
pub fn is_script(path: &str) -> bool {
    matches!(extension(path).as_deref(), Some("js" | "mjs"))
}

/// Whether `path` (under `public/`) has an allowed asset extension.
pub fn is_asset(path: &str) -> bool {
    path.strip_prefix("public/")
        .and_then(extension)
        .is_some_and(|ext| ASSET_EXTENSIONS.contains(&ext.as_str()))
}

/// What a file of a declarative (P1) package is.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclarativeFile {
    /// `gp247.json`, `checksums.json`, `signature`.
    Meta,
    /// `views/blocks/<name>.html` or `views/hooks/<name>.html`: a storefront partial.
    Partial,
    /// `lang/<locale>.json`.
    Lang,
    /// `public/**` with an allowed extension.
    Asset,
}

/// Classifies a file of a declarative package; `None` when the tier does not allow it (code, scripts outside
/// `public/`, views outside blocks / hooks…).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn declarative_file(path: &str) -> Option<DeclarativeFile> {
    let path = plain_path(path)?;
    if path == MANIFEST_FILE || is_integrity_file(path) {
        return Some(DeclarativeFile::Meta);
    }
    let single = |rest: &str, suffix: &str| !rest.contains('/') && rest.len() > suffix.len() && rest.ends_with(suffix);
    if let Some(rest) = path
        .strip_prefix("views/blocks/")
        .or_else(|| path.strip_prefix("views/hooks/"))
    {
        return single(rest, ".html").then_some(DeclarativeFile::Partial);
    }
    if let Some(rest) = path.strip_prefix("lang/") {
        return single(rest, ".json").then_some(DeclarativeFile::Lang);
    }
    is_asset(path).then_some(DeclarativeFile::Asset)
}

/// Running count of a package's entries and bytes, refusing a package as soon as it breaks a limit.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Default)]
pub struct PackageTally {
    names: BTreeSet<String>,
    entries: usize,
    bytes: u64,
}

impl PackageTally {
    /// Counts one entry named `path` (a file or a directory): the name must be plain and not equal, ignoring
    /// case, to an earlier file name.
    ///
    /// # Errors
    ///
    /// `unsafe_entry`, `duplicate_entry` or `package_too_large`.
    pub fn admit(&mut self, path: &str, is_dir: bool) -> Result<(), PackageProblem> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(PackageProblem::new(
                ProblemCode::PackageTooLarge,
                format!("more than {MAX_ENTRIES} entries"),
            ));
        }
        let trimmed = if is_dir { path.trim_end_matches('/') } else { path };
        if plain_path(trimmed).is_none() {
            return Err(PackageProblem::new(ProblemCode::UnsafeEntry, sanitize(path)));
        }
        if !is_dir && !self.names.insert(trimmed.to_ascii_lowercase()) {
            return Err(PackageProblem::new(ProblemCode::DuplicateEntry, trimmed));
        }
        Ok(())
    }

    /// Counts `more` bytes read for the file `path`, whose total so far is `file_total`.
    ///
    /// # Errors
    ///
    /// `package_too_large` when the file or the package grows past its limit.
    pub fn add_bytes(&mut self, path: &str, file_total: u64, more: u64) -> Result<(), PackageProblem> {
        if file_total > MAX_FILE_BYTES {
            return Err(PackageProblem::new(ProblemCode::PackageTooLarge, path));
        }
        self.bytes = self.bytes.saturating_add(more);
        if self.bytes > MAX_PACKAGE_BYTES {
            return Err(PackageProblem::new(ProblemCode::PackageTooLarge, "package"));
        }
        Ok(())
    }

    /// Bytes counted so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// Whether an entry that `compressed` bytes expand to `declared` bytes stays within the allowed ratio.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn ratio_allowed(compressed: u64, declared: u64) -> bool {
    compressed == 0 || declared <= compressed.saturating_mul(MAX_COMPRESSION_RATIO)
}

/// A name safe to show in a message: control characters replaced, at most 120 characters.
pub fn sanitize(name: &str) -> String {
    name.chars()
        .take(120)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_paths_are_relative_and_simple() {
        assert_eq!(plain_path("views/blocks/a-1_b.html"), Some("views/blocks/a-1_b.html"));
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a/./b",
            "a//b",
            "a\\b",
            "C:/x",
            "C:x",
            ".env",
            "a/.git/x",
            "a b",
            "é.txt",
            "a/b/c/d/e/f/g/h/i",
        ] {
            assert!(plain_path(bad).is_none(), "{bad}");
        }
        assert!(plain_path("a/b/c/d/e/f/g/h").is_some());
    }

    #[test]
    fn declarative_packages_hold_only_partials_lang_assets_and_metadata() {
        assert_eq!(declarative_file("gp247.json"), Some(DeclarativeFile::Meta));
        assert_eq!(declarative_file("signature"), Some(DeclarativeFile::Meta));
        assert_eq!(
            declarative_file("views/blocks/top.html"),
            Some(DeclarativeFile::Partial)
        );
        assert_eq!(
            declarative_file("views/hooks/footer.html"),
            Some(DeclarativeFile::Partial)
        );
        assert_eq!(declarative_file("lang/vi.json"), Some(DeclarativeFile::Lang));
        assert_eq!(declarative_file("public/js/app.js"), Some(DeclarativeFile::Asset));
        for refused in [
            "views/screen/home.html",
            "views/blocks/a/b.html",
            "views/blocks/.html",
            "lang/vi/x.json",
            "plugin.so",
            "src/lib.rs",
            "AppConfig.php",
            "run.sh",
            "public/x.php",
            "app.js",
            "views/blocks/a.js",
        ] {
            assert_eq!(declarative_file(refused), None, "{refused}");
        }
    }

    #[test]
    fn scripts_and_assets_are_recognised_by_extension() {
        assert!(is_script("public/a.JS") && is_script("public/a.mjs"));
        assert!(!is_script("public/a.json") && !is_script("public/.js"));
        assert!(is_asset("public/fonts/a.woff2") && !is_asset("views/a.css") && !is_asset("public/a.exe"));
    }

    #[test]
    fn the_tally_refuses_unsafe_duplicate_and_oversized_entries() {
        let mut tally = PackageTally::default();
        tally.admit("views/", true).unwrap();
        tally.admit("views/A.html", false).unwrap();
        assert_eq!(
            tally.admit("views/a.html", false).unwrap_err().code,
            ProblemCode::DuplicateEntry
        );
        assert_eq!(tally.admit("../x", false).unwrap_err().code, ProblemCode::UnsafeEntry);
        assert_eq!(
            tally.add_bytes("big", MAX_FILE_BYTES + 1, 1).unwrap_err().code,
            ProblemCode::PackageTooLarge
        );
        tally.add_bytes("x", 10, 10).unwrap();
        assert_eq!(tally.bytes(), 10);
        assert_eq!(
            tally.add_bytes("y", 1, MAX_PACKAGE_BYTES).unwrap_err().detail,
            "package"
        );
    }

    #[test]
    fn the_tally_stops_after_the_entry_limit() {
        let mut tally = PackageTally::default();
        for i in 0..MAX_ENTRIES {
            tally.admit(&format!("f{i}"), false).unwrap();
        }
        assert_eq!(
            tally.admit("last", false).unwrap_err().code,
            ProblemCode::PackageTooLarge
        );
    }

    #[test]
    fn compression_ratio_and_message_names() {
        assert!(ratio_allowed(0, 10));
        assert!(ratio_allowed(10, 1000));
        assert!(!ratio_allowed(10, 1001));
        assert_eq!(sanitize("a\u{0}b"), "a?b");
        assert_eq!(sanitize(&"x".repeat(200)).len(), 120);
    }
}
