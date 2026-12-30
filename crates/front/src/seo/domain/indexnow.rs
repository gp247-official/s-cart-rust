//! IndexNow (PHP `IndexNow`): the store's key (32 lower-case hex characters, public) and the one request that tells
//! the search engines which URLs changed — always to the same host.
// @aidlc-unit seo
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-url-lifecycle-events

use serde_json::{Value, json};

use super::url_scheme::split_origin;

/// The only endpoint URLs are sent to.
pub const ENDPOINT: &str = "https://api.indexnow.org/indexnow";
/// Most URLs in one request.
pub const MAX_URLS: usize = 10_000;
/// Seconds the request may take.
pub const TIMEOUT_SECONDS: i64 = 3;

/// Whether `key` is an IndexNow key of this platform: 32 characters `0-9 a-f`.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub fn is_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The key named by the root file `<key>.txt`, when the name has that shape.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub fn key_of_file(name: &str) -> Option<&str> {
    name.strip_suffix(".txt").filter(|key| is_key(key))
}

/// The request body for `urls` of the store at `base` (`https://shop.example`): unique URLs, at most
/// [`MAX_URLS`]; `None` without a valid key or URL.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub fn payload(base: &str, key: &str, urls: &[String]) -> Option<Value> {
    if !is_key(key) {
        return None;
    }
    let base = base.trim_end_matches('/');
    let host = split_origin(base)
        .0
        .split_once("://")
        .map(|(_, host)| host)
        .filter(|host| !host.is_empty())?;
    let mut unique: Vec<&String> = Vec::new();
    for url in urls {
        if url.starts_with(base) && !unique.contains(&url) {
            unique.push(url);
        }
        if unique.len() == MAX_URLS {
            break;
        }
    }
    if unique.is_empty() {
        return None;
    }
    Some(json!({
        "host": host,
        "key": key,
        "keyLocation": format!("{base}/{key}.txt"),
        "urlList": unique,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn keys_are_32_lower_case_hex_characters() {
        assert!(is_key(KEY));
        assert!(!is_key(&KEY.to_uppercase()));
        assert!(!is_key("0123"));
        assert_eq!(key_of_file(&format!("{KEY}.txt")), Some(KEY));
        assert_eq!(key_of_file("robots.txt"), None);
    }

    #[test]
    fn the_request_names_the_host_the_key_file_and_unique_urls_of_the_store() {
        let urls = vec![
            "https://shop.test/product/a.html".to_string(),
            "https://shop.test/product/a.html".to_string(),
            "https://other.test/x".to_string(),
        ];
        let body = payload("https://shop.test/", KEY, &urls).unwrap();
        assert_eq!(body["host"], "shop.test");
        assert_eq!(body["keyLocation"], format!("https://shop.test/{KEY}.txt"));
        assert_eq!(body["urlList"], json!(["https://shop.test/product/a.html"]));
        assert_eq!(payload("https://shop.test", "bad", &urls), None);
        assert_eq!(payload("https://shop.test", KEY, &[]), None);
    }
}
