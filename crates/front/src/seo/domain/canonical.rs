//! Canonical URL of a page: the page's own URL without its query, keeping `?page=N` for N > 1 (PHP
//! `SeoMeta::canonicalUrl`), and when a content's own canonical applies (first page, no filter).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-content-index-control
// @aidlc-adr ADR-seo-head-resolution

use super::robots::has_filter_parameter;

/// Listing page number carried by the query when it is a plain number above 1 (`02` reads as 2).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn listing_page(query: &[(String, String)]) -> Option<u64> {
    query
        .iter()
        .find(|(key, _)| key == "page")
        .map(|(_, value)| value.as_str())
        .filter(|value| !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|value| value.trim_start_matches('0').parse::<u64>().ok())
        .filter(|page| *page > 1)
}

/// Canonical URL: `page_url` (no query) plus `?page=N` when the query asks for a later page.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn canonical_url(page_url: &str, query: &[(String, String)]) -> String {
    match listing_page(query) {
        Some(page) => format!("{page_url}?page={page}"),
        None => page_url.to_string(),
    }
}

/// Whether a content's own canonical applies: no filter parameter and no later page.
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
pub fn is_plain_first_page(query: &[(String, String)], filter_params: &[String]) -> bool {
    !has_filter_parameter(query, filter_params) && listing_page(query).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    #[test]
    fn the_canonical_keeps_only_a_later_page() {
        let base = "http://localhost/product.html";
        assert_eq!(canonical_url(base, &query(&[("page", "2")])), format!("{base}?page=2"));
        assert_eq!(canonical_url(base, &query(&[("page", "1"), ("x", "y")])), base);
        assert_eq!(
            canonical_url(
                base,
                &query(&[("page", "3"), ("filter_sort", "price_asc"), ("utm_source", "zz")])
            ),
            format!("{base}?page=3")
        );
        for bad in ["0", "-2", "abc", "", "2x"] {
            assert_eq!(canonical_url(base, &query(&[("page", bad)])), base, "{bad}");
        }
        assert_eq!(canonical_url(base, &query(&[("page", "02")])), format!("{base}?page=2"));
        assert_eq!(canonical_url(base, &query(&[("page[]", "2")])), base);
    }

    #[test]
    fn the_own_canonical_applies_only_on_the_plain_first_page() {
        let params = vec!["brand".to_string()];
        assert!(is_plain_first_page(&query(&[("utm", "x")]), &params));
        assert!(!is_plain_first_page(&query(&[("page", "2")]), &params));
        assert!(!is_plain_first_page(&query(&[("brand", "x")]), &params));
    }
}
