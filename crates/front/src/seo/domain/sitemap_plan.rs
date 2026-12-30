//! Shape of a store's sitemap: one flat file up to 50 000 URLs, else an index of child files
//! `sitemap-{source}[-{lang}]-{page}.xml` (PHP `SitemapBuilder`). Child names are parsed strictly — one spelling
//! per file — so odd variants cannot multiply cached copies (PHP accepted `products-01`, `products-1x`).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-sitemap-build

/// Most `<url>` entries in one file.
pub const MAX_URLS: u64 = 50_000;

/// A child file of a sitemap index.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Source key (`pages`, `products`, a plugin's key).
    pub source: String,
    /// Language of the file on a multilingual site.
    pub lang: Option<String>,
    /// 1-based page.
    pub page: u64,
}

impl Segment {
    /// File stem without `sitemap-` and `.xml`.
    ///
    /// AI-DLC: unit seo · story US-SEO-004
    pub fn name(&self) -> String {
        match &self.lang {
            Some(lang) => format!("{}-{lang}-{}", self.source, self.page),
            None => format!("{}-{}", self.source, self.page),
        }
    }

    /// Offset of the first entry of this page.
    ///
    /// AI-DLC: unit seo · story US-SEO-004
    pub fn offset(&self) -> u64 {
        self.page.saturating_sub(1).saturating_mul(MAX_URLS)
    }
}

/// Whether `key` may name a sitemap source: 1–30 lower-case letters or digits.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn is_source_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 30 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Pages of a source with `count` entries (always at least one).
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn page_count(count: u64) -> u64 {
    count.div_ceil(MAX_URLS).max(1)
}

/// Whether `total` URLs fit in one flat file.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn is_flat(total: u64) -> bool {
    total <= MAX_URLS
}

/// The child file named `name` (stem between `sitemap-` and `.xml`), when `sources` has its source, `langs` its
/// language (none on a single-language site) and the page is written without a leading zero.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn parse_segment(name: &str, sources: &[&str], langs: &[String]) -> Option<Segment> {
    let (source, rest) = name.split_once('-')?;
    if !sources.contains(&source) {
        return None;
    }
    let (lang, page) = match rest.rsplit_once('-') {
        Some((lang, page)) => (Some(lang), page),
        None => (None, rest),
    };
    if page.is_empty() || page.starts_with('0') || !page.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let page: u64 = page.parse().ok()?;
    let lang = match (lang, langs.is_empty()) {
        (None, true) => None,
        (Some(code), false) if langs.iter().any(|known| known == code) => Some(code.to_string()),
        _ => return None,
    };
    Some(Segment {
        source: source.to_string(),
        lang,
        page,
    })
}

/// Whether `name` looks like a sitemap child file (`sitemap-<a-z 0-9 ->.xml`).
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn is_sitemap_child(name: &str) -> bool {
    name.strip_prefix("sitemap-")
        .and_then(|rest| rest.strip_suffix(".xml"))
        .is_some_and(|stem| !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCES: [&str; 4] = ["pages", "products", "categories", "brands"];

    #[test]
    fn child_names_round_trip() {
        let langs = vec!["vi".to_string(), "pt-BR".to_string()];
        let segment = parse_segment("pages-pt-BR-2", &SOURCES, &langs).unwrap();
        assert_eq!(segment.lang.as_deref(), Some("pt-BR"));
        assert_eq!(segment.name(), "pages-pt-BR-2");
        assert_eq!(segment.offset(), 50_000);
        assert_eq!(parse_segment("products-1", &SOURCES, &[]).unwrap().name(), "products-1");
    }

    #[test]
    fn odd_spellings_are_refused() {
        let langs = vec!["vi".to_string()];
        for bad in [
            "foo-1",
            "products-0",
            "products-01",
            "products-1x",
            "products-abc",
            "products-",
            "products",
        ] {
            assert_eq!(parse_segment(bad, &SOURCES, &[]), None, "{bad}");
        }
        assert_eq!(parse_segment("products-1", &SOURCES, &langs), None);
        assert_eq!(parse_segment("products-en-1", &SOURCES, &langs), None);
        assert_eq!(parse_segment("products-vi-1", &SOURCES, &[]), None);
    }

    #[test]
    fn sizes_decide_the_shape() {
        assert_eq!(page_count(0), 1);
        assert_eq!(page_count(50_000), 1);
        assert_eq!(page_count(50_001), 2);
        assert!(is_flat(50_000));
        assert!(!is_flat(50_001));
        assert!(is_source_key("news2"));
        assert!(!is_source_key("News"));
        assert!(!is_source_key("a-b"));
    }
}
