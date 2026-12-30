//! Where a storefront switch (language, currency) or cart form goes back to: a path on the same site, never another
//! host (the PHP `back()` followed any `Referer`, an open redirect — Logical Design §11 #8).
// @aidlc-unit storefront
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-interaction-endpoints

/// The longest return path kept.
const MAX_PATH: usize = 2048;

/// The path (with query) to go back to: a relative `return` value starting with one `/`, else the `Referer` when it
/// is on `origin` (`https://shop.test` or `http://shop.test:8080`, as the request reports it), else `fallback`.
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub fn back_path(returned: Option<&str>, referer: Option<&str>, origin: &str, fallback: &str) -> String {
    if let Some(path) = returned.and_then(local_path) {
        return path.to_string();
    }
    referer
        .and_then(|referer| same_origin_path(referer, origin))
        .unwrap_or_else(|| fallback.to_string())
}

/// `value` when it is a plain path on this site (`/x?y`), not `//host`, `/\host` or a path with control characters.
fn local_path(value: &str) -> Option<&str> {
    let ok = value.starts_with('/')
        && !value.starts_with("//")
        && !value.starts_with("/\\")
        && value.len() <= MAX_PATH
        && !value.chars().any(|c| c.is_control() || c == '\\');
    ok.then_some(value)
}

/// The path of `url` when it starts with `origin` followed by `/` (or nothing).
fn same_origin_path(url: &str, origin: &str) -> Option<String> {
    let rest = url
        .get(..origin.len())
        .filter(|head| head.eq_ignore_ascii_case(origin))
        .map(|_| &url[origin.len()..])?;
    match rest {
        "" => Some("/".to_string()),
        path => local_path(path).map(str::to_string),
    }
}

#[cfg(test)]
mod tests {
    use super::back_path;

    #[test]
    fn a_local_return_path_wins() {
        assert_eq!(
            back_path(Some("/cart?x=1"), Some("http://shop.test/a"), "http://shop.test", "/"),
            "/cart?x=1"
        );
    }

    #[test]
    fn foreign_or_tricky_targets_fall_back() {
        for returned in ["//evil.test/x", "/\\evil.test", "https://evil.test/", "cart", "/a\nb"] {
            assert_eq!(
                back_path(Some(returned), None, "http://shop.test", "/"),
                "/",
                "{returned:?}"
            );
        }
    }

    #[test]
    fn the_referer_counts_only_on_the_same_origin() {
        let origin = "https://shop.test";
        assert_eq!(
            back_path(None, Some("https://shop.test/product/a?p=2"), origin, "/"),
            "/product/a?p=2"
        );
        assert_eq!(back_path(None, Some("https://SHOP.test"), origin, "/x"), "/");
        assert_eq!(back_path(None, Some("https://evil.test/product"), origin, "/"), "/");
        assert_eq!(back_path(None, Some("https://shop.test.evil.test/x"), origin, "/"), "/");
        assert_eq!(back_path(None, Some("https://shop.test@evil.test/x"), origin, "/"), "/");
        assert_eq!(back_path(None, Some("http://shop.test/x"), origin, "/home"), "/home");
        assert_eq!(
            back_path(None, Some("https://shop.test//evil.test"), origin, "/home"),
            "/home"
        );
    }
}
