//! Which files a template package may contain, and how paths inside it are written.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-template-package-format
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

/// Most files in one package.
pub const MAX_FILES: usize = 2000;
/// Largest single file, in bytes.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Largest package, in bytes.
pub const MAX_PACKAGE_BYTES: u64 = 20 * 1024 * 1024;
/// Deepest path, counted in segments (`views/screen/home.html` is 3).
pub const MAX_DEPTH: usize = 8;

/// File extensions allowed under `public/`, with the content type the asset route answers with.
pub const ASSET_TYPES: [(&str, &str); 18] = [
    ("css", "text/css; charset=utf-8"),
    ("js", "text/javascript; charset=utf-8"),
    ("mjs", "text/javascript; charset=utf-8"),
    ("map", "application/json"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("woff", "font/woff"),
    ("woff2", "font/woff2"),
    ("ttf", "font/ttf"),
    ("otf", "font/otf"),
    ("json", "application/json"),
    ("txt", "text/plain; charset=utf-8"),
];

/// What a file in a package is, by its path.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFile {
    /// `gp247.json`.
    Manifest,
    /// `views/**/*.html`.
    View,
    /// `public/**` with an allowed extension.
    Asset,
    /// `lang/**/*.json`.
    Lang,
    /// `checksums.json` / `signature` at the root: the package's signed file list (checked by the plugin manager).
    Integrity,
}

/// Checks that `path` is a plain relative path: only `[A-Za-z0-9_./-]`, no empty, `.` or `..` segment, no
/// segment starting with a dot, at most [`MAX_DEPTH`] segments.
///
/// Returns the path unchanged when it is acceptable, so callers can join it safely under a root.
pub fn plain_path(path: &str) -> Option<&str> {
    if path.is_empty()
        || !path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_./-".contains(&byte))
    {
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

/// Classifies a package-relative path (with `/` separators), or `None` when the file is not allowed.
pub fn classify(path: &str) -> Option<PackageFile> {
    let path = plain_path(path)?;
    if path == "gp247.json" {
        return Some(PackageFile::Manifest);
    }
    if path == "checksums.json" || path == "signature" {
        return Some(PackageFile::Integrity);
    }
    let (root, rest) = path.split_once('/')?;
    match root {
        "views" if rest.ends_with(".html") && rest.len() > ".html".len() => Some(PackageFile::View),
        "public" if asset_content_type(rest).is_some() => Some(PackageFile::Asset),
        "lang" if rest.ends_with(".json") && rest.len() > ".json".len() => Some(PackageFile::Lang),
        _ => None,
    }
}

/// The name a view is loaded by (`screen/home.html`), checked like a package path and ending in `.html`.
pub fn view_name(name: &str) -> Option<&str> {
    let name = plain_path(name)?;
    (name.ends_with(".html") && name.len() > ".html".len()).then_some(name)
}

/// The content type of an asset under `public/`, or `None` when its extension is not allowed.
pub fn asset_content_type(path: &str) -> Option<&'static str> {
    let file = path.rsplit('/').next()?;
    let (stem, extension) = file.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let extension = extension.to_ascii_lowercase();
    ASSET_TYPES
        .iter()
        .find(|(allowed, _)| *allowed == extension)
        .map(|(_, content_type)| *content_type)
}

/// Whether `key` is a valid template key (`configKey`): a letter, then 1–63 letters, digits, `_` or `-`.
pub fn valid_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    (2..=64).contains(&bytes.len())
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_relative_paths() {
        assert_eq!(plain_path("views/screen/home.html"), Some("views/screen/home.html"));
        assert_eq!(
            plain_path("public/css/app-1.2_min.css"),
            Some("public/css/app-1.2_min.css")
        );
    }

    #[test]
    fn rejects_traversal_absolute_hidden_and_odd_characters() {
        for bad in [
            "",
            "/etc/passwd",
            "../.env",
            "views/../../.env",
            "views/./home.html",
            "views//home.html",
            "views/.hidden.html",
            ".env",
            r"views\home.html",
            "C:/x.html",
            "views/home.html ",
            "views/hôme.html",
            "a/b/c/d/e/f/g/h/i.html",
        ] {
            assert!(plain_path(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn classifies_allowed_files() {
        assert_eq!(classify("gp247.json"), Some(PackageFile::Manifest));
        assert_eq!(classify("views/layout.html"), Some(PackageFile::View));
        assert_eq!(classify("public/img/logo.SVG"), Some(PackageFile::Asset));
        assert_eq!(classify("lang/vi.json"), Some(PackageFile::Lang));
        assert_eq!(classify("checksums.json"), Some(PackageFile::Integrity));
        assert_eq!(classify("signature"), Some(PackageFile::Integrity));
        assert_eq!(classify("views/signature"), None);
    }

    #[test]
    fn rejects_code_scripts_and_unknown_places() {
        for bad in [
            "Provider.php",
            "views/home.blade.php",
            "views/.html",
            "public/run.sh",
            "public/app.wasm",
            "public/index.html",
            "public/.htaccess",
            "lang/vi.php",
            "README.md",
            "views",
        ] {
            assert_eq!(classify(bad), None, "{bad}");
        }
    }

    #[test]
    fn view_names_must_be_plain_html_paths() {
        assert_eq!(view_name("screen/home.html"), Some("screen/home.html"));
        assert_eq!(view_name("../views/x.html"), None);
        assert_eq!(view_name("screen/home.txt"), None);
    }

    #[test]
    fn asset_types_are_fixed_by_extension() {
        assert_eq!(asset_content_type("css/app.css"), Some("text/css; charset=utf-8"));
        assert_eq!(asset_content_type("logo.svg"), Some("image/svg+xml"));
        assert_eq!(asset_content_type(".css"), None);
        assert_eq!(asset_content_type("noext"), None);
    }

    #[test]
    fn template_keys_follow_the_manifest_rule() {
        assert!(valid_key("GP247Front"));
        assert!(valid_key("my-theme_2"));
        for bad in ["", "a", "1theme", "my theme", "thème", &"a".repeat(65), "../x"] {
            assert!(!valid_key(bad), "{bad}");
        }
    }
}
