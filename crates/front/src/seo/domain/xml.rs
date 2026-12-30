//! Sitemap XML written piece by piece (header, one `<url>` at a time, footer) so a large sitemap is streamed to a
//! file without holding the whole document; every value is escaped here (PHP left plugin fields unescaped).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-sitemap-build

/// Processing instruction pointing browsers at the human-readable stylesheet.
pub const STYLESHEET_PI: &str = "<?xml-stylesheet type=\"text/css\" href=\"/sitemap.css\"?>";

/// One `<url>` entry.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlEntry {
    /// Absolute URL.
    pub loc: String,
    /// `Y-m-d` of the last change, when known.
    pub lastmod: Option<String>,
    /// `changefreq` (one of [`CHANGEFREQS`]).
    pub changefreq: Option<&'static str>,
    /// `priority` (`0.0`–`1.0`).
    pub priority: Option<String>,
    /// `(hreflang, href)` alternates, `x-default` included.
    pub alternates: Vec<(String, String)>,
}

/// Values sitemaps accept for `changefreq`.
pub const CHANGEFREQS: [&str; 7] = ["always", "hourly", "daily", "weekly", "monthly", "yearly", "never"];

/// `value` escaped for XML text and attributes.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// A plugin's `changefreq` when it is one sitemaps accept.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn changefreq(value: &str) -> Option<&'static str> {
    let value = value.trim().to_ascii_lowercase();
    CHANGEFREQS.iter().copied().find(|known| *known == value)
}

/// A plugin's `priority` when it is a number from 0.0 to 1.0 (kept with one decimal).
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn priority(value: &str) -> Option<String> {
    let number: f32 = value.trim().parse().ok()?;
    (0.0..=1.0).contains(&number).then(|| format!("{number:.1}"))
}

/// `Y-m-d` when `value` starts with a date in that form.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn lastmod(value: &str) -> Option<String> {
    let date = value.trim().get(..10)?;
    let bytes = date.as_bytes();
    let ok = bytes.iter().enumerate().all(|(i, b)| match i {
        4 | 7 => *b == b'-',
        _ => b.is_ascii_digit(),
    });
    ok.then(|| date.to_string())
}

/// Start of a `<urlset>` document.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn urlset_open(multilingual: bool) -> String {
    let xhtml = if multilingual {
        "\n  xmlns:xhtml=\"http://www.w3.org/1999/xhtml\""
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{STYLESHEET_PI}\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\"{xhtml}>\n"
    )
}

/// One `<url>` element.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn url(entry: &UrlEntry) -> String {
    let mut out = format!("  <url>\n    <loc>{}</loc>\n", escape(&entry.loc));
    if let Some(lastmod) = &entry.lastmod {
        out.push_str(&format!("    <lastmod>{}</lastmod>\n", escape(lastmod)));
    }
    if let Some(changefreq) = entry.changefreq {
        out.push_str(&format!("    <changefreq>{changefreq}</changefreq>\n"));
    }
    if let Some(priority) = &entry.priority {
        out.push_str(&format!("    <priority>{}</priority>\n", escape(priority)));
    }
    for (hreflang, href) in &entry.alternates {
        out.push_str(&format!(
            "    <xhtml:link rel=\"alternate\" hreflang=\"{}\" href=\"{}\"/>\n",
            escape(hreflang),
            escape(href)
        ));
    }
    out.push_str("  </url>\n");
    out
}

/// End of a `<urlset>` document.
pub const URLSET_CLOSE: &str = "</urlset>";

/// A whole `<sitemapindex>` listing `locs`.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn sitemap_index(locs: &[String]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{STYLESHEET_PI}\n<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n"
    );
    for loc in locs {
        out.push_str(&format!("  <sitemap>\n    <loc>{}</loc>\n  </sitemap>\n", escape(loc)));
    }
    out.push_str("</sitemapindex>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_url_sitemap_matches_the_php_layout() {
        let entry = UrlEntry {
            loc: "http://localhost".into(),
            lastmod: None,
            changefreq: Some("daily"),
            priority: Some("1.0".into()),
            alternates: Vec::new(),
        };
        let document = format!("{}{}{}", urlset_open(false), url(&entry), URLSET_CLOSE);
        assert_eq!(
            document,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<?xml-stylesheet type=\"text/css\" href=\"/sitemap.css\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n  <url>\n    <loc>http://localhost</loc>\n    <changefreq>daily</changefreq>\n    <priority>1.0</priority>\n  </url>\n</urlset>"
        );
    }

    #[test]
    fn plugin_values_are_checked_and_escaped() {
        assert_eq!(changefreq("Weekly"), Some("weekly"));
        assert_eq!(changefreq("<x/>"), None);
        assert_eq!(priority("0.75"), Some("0.8".into()));
        assert_eq!(priority("2"), None);
        assert_eq!(priority("</priority><evil/>"), None);
        assert_eq!(lastmod("2026-12-10 10:00:00"), Some("2026-12-10".into()));
        assert_eq!(lastmod("yesterday"), None);
        assert_eq!(escape("a&b<\"c'>"), "a&amp;b&lt;&quot;c&apos;&gt;");
    }

    #[test]
    fn multilingual_entries_carry_alternates() {
        let entry = UrlEntry {
            loc: "https://s/vi/a.html".into(),
            lastmod: Some("2026-12-10".into()),
            changefreq: None,
            priority: None,
            alternates: vec![
                ("vi".into(), "https://s/vi/a.html".into()),
                ("x-default".into(), "https://s/en/a.html".into()),
            ],
        };
        let text = url(&entry);
        assert!(text.contains("<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"https://s/en/a.html\"/>"));
        assert!(urlset_open(true).contains("xmlns:xhtml"));
        assert!(sitemap_index(&["https://s/sitemap-products-1.xml".into()]).ends_with("</sitemapindex>"));
    }
}
