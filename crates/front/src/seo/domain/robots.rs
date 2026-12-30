//! The robots directive of a page and the "filtered listing" test shared with the canonical URL (PHP
//! `SeoMeta::robotsFor`, `hasFilterParameter`, `SeoContentMeta::robotsDirective`).
// @aidlc-unit seo
// @aidlc-story US-SEO-robots-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-adr ADR-seo-head-resolution

use super::route_pattern::{RoutePattern, matches_any};

/// Directive the registries give: keep crawling links, do not index the page.
pub const NOINDEX_FOLLOW: &str = "noindex, follow";

/// Query parameters that never make a page "filtered", whatever a crate registers.
pub const NEVER_FILTER_PARAMS: [&str; 2] = ["page", "lang"];

/// Whether the query string carries a filter parameter with a value (`brand[]=x` counts as `brand`).
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
pub fn has_filter_parameter(query: &[(String, String)], filter_params: &[String]) -> bool {
    query.iter().any(|(key, value)| {
        let name = key.split('[').next().unwrap_or_default();
        !value.is_empty() && !NEVER_FILTER_PARAMS.contains(&name) && filter_params.iter().any(|param| param == name)
    })
}

/// Directive the registries give for a page: `noindex, follow` when its route matches a noindex pattern or its
/// query has a filter parameter; nothing otherwise (no tag is printed).
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
pub fn registry_directive(
    route: Option<&str>,
    query: &[(String, String)],
    noindex_routes: &[RoutePattern],
    filter_params: &[String],
) -> Option<&'static str> {
    let by_route = route.is_some_and(|name| matches_any(name, noindex_routes));
    (by_route || has_filter_parameter(query, filter_params)).then_some(NOINDEX_FOLLOW)
}

/// Directive combining the content's own flags with the registries' one: a content flag only adds a restriction,
/// it never lifts one the registries set; no flag keeps the registries' answer as it is.
///
/// AI-DLC: unit seo · story US-SEO-content-index-control
pub fn content_directive(flags: Option<(bool, bool)>, fallback: Option<&str>) -> Option<String> {
    match flags {
        None | Some((false, false)) => fallback.map(str::to_string),
        Some((noindex, nofollow)) => {
            let lower = fallback.unwrap_or_default().to_ascii_lowercase();
            let noindex = noindex || lower.contains("noindex");
            let nofollow = nofollow || lower.contains("nofollow");
            Some(format!(
                "{}, {}",
                if noindex { "noindex" } else { "index" },
                if nofollow { "nofollow" } else { "follow" }
            ))
        }
    }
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

    fn params() -> Vec<String> {
        ["filter_sort", "price", "brand", "keyword"].map(String::from).to_vec()
    }

    #[test]
    fn search_and_filtered_listings_are_noindex() {
        let routes = vec![
            RoutePattern::parse("front.search").unwrap(),
            RoutePattern::parse("cart*").unwrap(),
        ];
        assert_eq!(
            registry_directive(Some("front.search"), &[], &routes, &params()),
            Some(NOINDEX_FOLLOW)
        );
        assert_eq!(
            registry_directive(Some("cart"), &[], &routes, &params()),
            Some(NOINDEX_FOLLOW)
        );
        assert_eq!(
            registry_directive(Some("product.all"), &query(&[("brand", "zz")]), &routes, &params()),
            Some(NOINDEX_FOLLOW)
        );
        assert_eq!(
            registry_directive(Some("product.all"), &query(&[("brand[]", "zz")]), &routes, &params()),
            Some(NOINDEX_FOLLOW)
        );
        assert_eq!(
            registry_directive(Some("product.all"), &query(&[("page", "2")]), &routes, &params()),
            None
        );
        assert_eq!(
            registry_directive(Some("product.all"), &query(&[("brand", "")]), &routes, &params()),
            None
        );
        assert_eq!(registry_directive(None, &[], &routes, &params()), None);
    }

    #[test]
    fn page_and_lang_never_count_as_filters_even_when_registered() {
        let registered = vec!["page".to_string(), "lang".to_string()];
        assert!(!has_filter_parameter(
            &query(&[("page", "3"), ("lang", "vi")]),
            &registered
        ));
    }

    #[test]
    fn content_flags_only_add_restrictions() {
        assert_eq!(content_directive(None, Some("x")), Some("x".into()));
        assert_eq!(content_directive(Some((false, false)), None), None);
        assert_eq!(
            content_directive(Some((true, false)), None),
            Some("noindex, follow".into())
        );
        assert_eq!(
            content_directive(Some((false, true)), None),
            Some("index, nofollow".into())
        );
        assert_eq!(
            content_directive(Some((true, true)), None),
            Some("noindex, nofollow".into())
        );
        assert_eq!(
            content_directive(Some((false, true)), Some(NOINDEX_FOLLOW)),
            Some("noindex, nofollow".into())
        );
    }
}
