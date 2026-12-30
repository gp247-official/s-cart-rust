//! Open Graph pieces: `og:type` from the route (registry, else `website`) and the page image (an empty value or the
//! platform's placeholder image means "no image").
// @aidlc-unit seo
// @aidlc-story US-SEO-001
// @aidlc-adr ADR-seo-head-resolution

use super::route_pattern::RoutePattern;

/// `og:type` when nothing else applies.
pub const DEFAULT_OG_TYPE: &str = "website";

/// Suffix of the placeholder image a product without picture shows (S-Cart PHP); never shared as a page image.
const PLACEHOLDER_SUFFIX: &str = "GP247/Core/images/no-image.jpg";

/// Whether `value` is an `og:type`: a lower-case letter then at most 30 letters or dots.
///
/// AI-DLC: unit seo · story US-SEO-001
pub fn is_og_type(value: &str) -> bool {
    let mut bytes = value.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && value.len() <= 31
        && bytes.all(|b| b.is_ascii_lowercase() || b == b'.')
}

/// The type registered for `route`, first match in registration order.
///
/// AI-DLC: unit seo · story US-SEO-001
pub fn og_type_for<'a>(route: Option<&str>, registry: &'a [(RoutePattern, String)]) -> Option<&'a str> {
    let route = route?;
    registry
        .iter()
        .find(|(pattern, _)| pattern.matches(route))
        .map(|(_, og_type)| og_type.as_str())
}

/// The page's own image: `None` for an empty value or the placeholder.
///
/// AI-DLC: unit seo · story US-SEO-001
pub fn page_image(image: Option<&str>) -> Option<&str> {
    image
        .map(str::trim)
        .filter(|image| !image.is_empty() && !image.ends_with(PLACEHOLDER_SUFFIX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn og_types_are_lower_case_words_with_dots() {
        assert!(is_og_type("article"));
        assert!(is_og_type("music.song"));
        assert!(!is_og_type("Article"));
        assert!(!is_og_type(".x"));
        assert!(!is_og_type(""));
        assert!(!is_og_type(&format!("a{}", "b".repeat(31))));
    }

    #[test]
    fn the_first_registered_type_for_the_route_wins() {
        let registry = vec![
            (RoutePattern::parse("news.*").unwrap(), "article".to_string()),
            (RoutePattern::parse("news.content").unwrap(), "book".to_string()),
        ];
        assert_eq!(og_type_for(Some("news.content"), &registry), Some("article"));
        assert_eq!(og_type_for(Some("product.detail"), &registry), None);
        assert_eq!(og_type_for(None, &registry), None);
    }

    #[test]
    fn placeholder_and_blank_images_are_no_image() {
        assert_eq!(page_image(Some("  ")), None);
        assert_eq!(page_image(Some("https://s/GP247/Core/images/no-image.jpg")), None);
        assert_eq!(page_image(Some("/data/product/1/a.jpg")), Some("/data/product/1/a.jpg"));
        assert_eq!(page_image(None), None);
    }
}
