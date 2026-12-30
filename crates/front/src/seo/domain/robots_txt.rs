//! `robots.txt`: the owner's text or the default, always pointing at the sitemap, and the audit's "blocks the whole
//! site" test (PHP `SeoController::robots`, `SeoAudit::robotsBlocksSite`).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-audit
// @aidlc-adr ADR-seo-sitemap-build

/// Longest `robots.txt` the owner may save, in characters.
pub const MAX_LEN: usize = 500;

/// Default text: every crawler kept out of the admin area.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn default_text(admin_prefix: &str) -> String {
    let prefix = admin_prefix.trim_matches('/');
    if prefix.is_empty() || prefix == "admin" {
        "User-agent: *\nDisallow: /admin/\n".to_string()
    } else {
        format!("User-agent: *\nDisallow: /admin/\nDisallow: /{prefix}/\n")
    }
}

/// The file served: `custom` (default when blank), with a `Sitemap:` line appended when none is there.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn served(custom: Option<&str>, admin_prefix: &str, sitemap_url: &str) -> String {
    let mut text = custom
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| default_text(admin_prefix), str::to_string);
    let has_sitemap = text
        .lines()
        .any(|line| line.trim_start().to_ascii_lowercase().starts_with("sitemap:"));
    if !has_sitemap {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("Sitemap: {sitemap_url}\n"));
    }
    text
}

/// Whether `text` disallows the whole site for every crawler (`User-agent: *` group with `Disallow: /` or `/*`).
/// Consecutive `User-agent` lines form one group.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub fn blocks_whole_site(text: &str) -> bool {
    let mut group_for_all = false;
    let mut in_agent_lines = false;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let Some((field, value)) = line.split_once(':') else {
            continue;
        };
        let (field, value) = (field.trim().to_ascii_lowercase(), value.trim());
        if field == "user-agent" {
            if !in_agent_lines {
                group_for_all = false;
            }
            in_agent_lines = true;
            group_for_all |= value == "*";
            continue;
        }
        in_agent_lines = false;
        if field == "disallow" && group_for_all && matches!(value, "/" | "/*") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_keeps_crawlers_out_of_the_admin_and_points_at_the_sitemap() {
        assert_eq!(
            served(None, "gp247_admin", "http://localhost/sitemap.xml"),
            "User-agent: *\nDisallow: /admin/\nDisallow: /gp247_admin/\nSitemap: http://localhost/sitemap.xml\n"
        );
        assert_eq!(
            served(Some("User-agent: *\nDisallow:"), "admin", "http://h/sitemap.xml"),
            "User-agent: *\nDisallow:\nSitemap: http://h/sitemap.xml\n"
        );
        assert_eq!(served(Some("sitemap: x\n"), "admin", "y"), "sitemap: x\n");
        assert_eq!(served(Some("0"), "admin", "y"), "0\nSitemap: y\n");
        assert!(served(Some("  \n"), "admin", "y").starts_with("User-agent: *"));
    }

    #[test]
    fn blocking_the_whole_site_is_detected() {
        assert!(blocks_whole_site("User-agent: *\nDisallow: /"));
        assert!(blocks_whole_site("User-agent: *\nUser-agent: Googlebot\nDisallow: /*"));
        assert!(!blocks_whole_site("User-agent: *\nDisallow: /cart"));
        assert!(!blocks_whole_site("User-agent: Googlebot\nDisallow: /"));
        assert!(!blocks_whole_site("User-agent: *\nAllow: /\n# Disallow: /"));
    }
}
