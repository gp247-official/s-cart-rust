//! Which address may name a file at the root of `public/`: the router asks `/{alias}` before the folder, so the
//! storefront middleware serves such files itself (ADR-seo-url-scheme, decision 6).
// @aidlc-unit seo
// @aidlc-story US-seo-public-root-files
// @aidlc-adr ADR-seo-url-scheme

use super::sitemap_plan::is_sitemap_child;

/// Addresses the application answers for each store; a file of that name must not hide them.
const OF_THE_APPLICATION: [&str; 3] = ["robots.txt", "sitemap.xml", "sitemap.css"];

/// The name of the file `path` asks for at the root of `public/`; `None` when it can only be a page. The path is the
/// raw one of the request: an encoded character is refused, so no name can lead out of the folder.
///
/// AI-DLC: unit seo · story US-seo-public-root-files
pub fn public_file_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix('/')?;
    let plain = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    // WHY the last dot: Windows ignores it, so `robots.txt.` would open `robots.txt`.
    if !plain || !name.contains('.') || name.starts_with('.') || name.ends_with('.') {
        return None;
    }
    // WHY without case: on Windows and macOS `ROBOTS.TXT` is the same file.
    let lower = name.to_ascii_lowercase();
    (!OF_THE_APPLICATION.contains(&lower.as_str()) && !is_sitemap_child(&lower)).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_file_name_at_the_root_is_accepted() {
        for name in [
            "favicon.ico",
            "ads.txt",
            "google1a2b3c.html",
            "BingSiteAuth.xml",
            "app-ads_2.txt",
        ] {
            assert_eq!(public_file_name(&format!("/{name}")), Some(name));
        }
    }

    #[test]
    fn pages_hidden_files_and_ways_out_of_the_folder_are_refused() {
        for path in [
            "/",
            "",
            "/about-us",
            "/.env",
            "/..",
            "/../.env",
            "/a/b.txt",
            "/a\\b.txt",
            "/%2e%2e%2fsecret.txt",
            "/a%00.txt",
            "/C:.txt",
            "/robots.txt.",
            "/caf\u{e9}.txt",
        ] {
            assert_eq!(public_file_name(path), None, "{path}");
        }
    }

    #[test]
    fn robots_and_sitemaps_belong_to_the_application() {
        for path in [
            "/robots.txt",
            "/ROBOTS.txt",
            "/sitemap.xml",
            "/sitemap.css",
            "/sitemap-pages-1.xml",
            "/Sitemap-Pages-1.XML",
        ] {
            assert_eq!(public_file_name(path), None, "{path}");
        }
    }
}
