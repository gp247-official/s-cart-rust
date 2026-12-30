//! Which "not found" answers go to the 404 log (PHP `NotFoundLog::shouldRecord`, `cleanReferer`): storefront
//! `GET` / `HEAD` only, never the admin, the API, assets, vulnerability probes or hidden files; the referrer is kept
//! without query or fragment (they may carry search words or personal data).
// @aidlc-unit seo
// @aidlc-story US-SEO-not-found-log
// @aidlc-adr ADR-seo-redirect-and-not-found

/// Longest path or referrer kept.
pub const MAX_LEN: usize = 500;

/// First path segments that are never storefront pages (compared lower-case).
const SKIP_PREFIXES: [&str; 9] = [
    "api",
    "gp247",
    "vendor",
    "storage",
    "build",
    "theme-assets",
    "plugin-assets",
    "livewire",
    "filemanager",
];

/// Extensions of static files.
const ASSET_EXTENSIONS: [&str; 15] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "css", "js", "map", "woff", "woff2", "ttf", "eot", "avif",
];

/// Extensions vulnerability scanners probe for.
const PROBE_EXTENSIONS: [&str; 16] = [
    "php", "asp", "aspx", "jsp", "cgi", "env", "sql", "bak", "old", "ini", "log", "git", "yml", "yaml", "xml~", "swp",
];

/// Whether a 404 answer to `method path` is logged.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub fn should_record(method: &str, path: &str, admin_prefix: &str) -> bool {
    if !matches!(method, "GET" | "HEAD") {
        return false;
    }
    let trimmed = path.trim_matches('/');
    let segments: Vec<&str> = trimmed.split('/').filter(|s| !s.is_empty()).collect();
    let first = segments.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let admin = admin_prefix.trim_matches('/').to_ascii_lowercase();
    if (!admin.is_empty() && first == admin) || SKIP_PREFIXES.contains(&first.as_str()) {
        return false;
    }
    if segments.iter().any(|segment| segment.starts_with('.')) {
        return false;
    }
    let base = segments.last().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let extension = base
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_string())
        .unwrap_or_default();
    !ASSET_EXTENSIONS.contains(&extension.as_str()) && !PROBE_EXTENSIONS.contains(&extension.as_str())
}

/// The path as logged: leading `/`, at most 500 characters.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub fn logged_path(path: &str) -> String {
    let path = format!("/{}", path.trim_start_matches('/'));
    path.chars().take(MAX_LEN).collect()
}

/// The referrer as logged: scheme, host, port and path only; `None` when it has no host.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub fn clean_referer(referer: Option<&str>) -> Option<String> {
    let value = referer?.trim();
    let (scheme, rest) = value.split_once("://")?;
    if scheme.is_empty()
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    let host_port = authority.rsplit('@').next().unwrap_or_default();
    if host_port.is_empty() || host_port.starts_with(':') {
        return None;
    }
    let cleaned = format!("{}://{host_port}{path}", scheme.to_ascii_lowercase());
    Some(cleaned.chars().take(MAX_LEN).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_storefront_pages_are_logged() {
        for path in ["/missing.html", "/product/zz-gone.html", "/x/y"] {
            assert!(should_record("GET", path, "gp247_admin"), "{path}");
        }
        assert!(should_record("HEAD", "/x", "gp247_admin"));
        for path in [
            "/gp247_admin/x",
            "/api/v1/x",
            "/GP247/Core/a.png",
            "/x.jpg",
            "/wp-login.php",
            "/x/.env",
            "/.git/config",
            "/.well-known/x",
            "/vendor/core/app.css",
            "/theme-assets/a/b",
            "/plugin-assets/a/b",
        ] {
            assert!(!should_record("GET", path, "gp247_admin"), "{path}");
        }
        assert!(!should_record("POST", "/x", "gp247_admin"));
    }

    #[test]
    fn referrers_lose_their_query_and_credentials() {
        assert_eq!(
            clean_referer(Some("https://ref.example.test/search?q=private&email=a@b.test")),
            Some("https://ref.example.test/search".into())
        );
        assert_eq!(
            clean_referer(Some("https://u:p@h:8080/a#f")),
            Some("https://h:8080/a".into())
        );
        assert_eq!(clean_referer(Some("not a url")), None);
        assert_eq!(clean_referer(Some("  ")), None);
        assert_eq!(clean_referer(None), None);
        assert_eq!(logged_path("a/b"), "/a/b");
        assert_eq!(logged_path(&"x".repeat(600)).chars().count(), 500);
    }
}
