//! Storefront paths of redirects: one normalisation used when a redirect is written and when a request is matched
//! (S-Cart PHP `FrontRedirect::normalizePath` / `findActive`), and the safety rules of paths written by the system or
//! typed by an administrator.
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-legacy-path-redirect
// @aidlc-adr ADR-seo-redirect-and-not-found

/// Longest redirect path or target (`gp247_front_redirects.from` / `to` are `varchar(500)`).
pub const MAX_PATH_LEN: usize = 500;

/// `path` with empty segments dropped, every segment percent-decoded then encoded again (RFC 3986 unreserved
/// characters kept, the rest as upper-case `%XX`) and no trailing `/` (except the root). A value that is empty or
/// does not start with `/` comes back unchanged.
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn normalize_path(path: &str) -> String {
    if !path.starts_with('/') {
        return path.to_string();
    }
    let segments: Vec<String> = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| encode(&decode(segment)))
        .collect();
    format!("/{}", segments.join("/"))
}

/// Values a request path is looked up under, in order of preference: as received, normalised, normalised with a
/// trailing `/` (not for the root). Duplicates and empty values are dropped.
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn lookup_candidates(path: &str) -> Vec<String> {
    let normal = normalize_path(path);
    let slashed = (normal != "/").then(|| format!("{normal}/"));
    let mut candidates: Vec<String> = Vec::with_capacity(3);
    for value in [Some(path.to_string()), Some(normal), slashed].into_iter().flatten() {
        if !value.is_empty() && !candidates.contains(&value) {
            candidates.push(value);
        }
    }
    candidates
}

/// Whether a redirect target is a path on this site: starts with one `/` (not `//`, a protocol-relative URL).
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub fn is_local_target(value: &str) -> bool {
    value.starts_with('/') && !value.starts_with("//")
}

/// Whether `path` may be the source of a redirect the system writes for an import or a plugin (PHP
/// `isSafeLegacyPath`): a local path of at most 500 bytes, without query or fragment, control characters,
/// backslashes, nor `.` / `..` segments (checked before and after percent-decoding).
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
pub fn is_safe_local_path(path: &str) -> bool {
    if path.is_empty() || path.len() > MAX_PATH_LEN || !is_local_target(path) || path.contains(['?', '#']) {
        return false;
    }
    // WHY: the stored form is percent-encoded, so a short path of non-ASCII text may outgrow the column.
    if normalize_path(path).len() > MAX_PATH_LEN {
        return false;
    }
    let decoded = decode(path);
    let unsafe_byte = |b: &u8| *b < 0x20 || *b == 0x7f || *b == b'\\';
    if path.as_bytes().iter().any(unsafe_byte) || decoded.iter().any(unsafe_byte) {
        return false;
    }
    !decoded
        .split(|b| *b == b'/')
        .any(|segment| segment == b"." || segment == b"..")
}

/// Whether an administrator's redirect target is accepted: a safe local path (queries allowed) or an absolute
/// `http` / `https` URL. Other schemes (`javascript:`, `data:`) and protocol-relative URLs are refused.
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn is_acceptable_target(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_PATH_LEN || value.chars().any(|c| c.is_control() || c == '\\') {
        return false;
    }
    if is_local_target(value) {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    ["http://", "https://"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| rest.split(['/', '?', '#']).next().is_some_and(|host| !host.is_empty()))
    })
}

/// Percent-decodes `value` byte for byte (PHP `rawurldecode`: `+` stays `+`, a malformed `%` stays as is).
pub fn decode(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) = (
                bytes.get(index + 1).and_then(|b| hex_value(*b)),
                bytes.get(index + 2).and_then(|b| hex_value(*b)),
            )
        {
            out.push(high * 16 + low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// Percent-encodes every byte outside the RFC 3986 unreserved set (PHP `rawurlencode`).
pub fn encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    out
}

/// Value of one hexadecimal digit.
fn hex_value(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_normalise_one_way_as_in_php() {
        for (input, expected) in [
            ("/", "/"),
            ("/a//b/", "/a/b"),
            ("/%e3%81%82", "/%E3%81%82"),
            ("/あ", "/%E3%81%82"),
            ("/a b", "/a%20b"),
            ("/a%2fb", "/a%2Fb"),
            ("/Ab-c_d.html", "/Ab-c_d.html"),
            ("", ""),
            ("abc", "abc"),
            ("/a+b", "/a%2Bb"),
            ("/~x", "/~x"),
            ("//", "/"),
            ("/50%", "/50%25"),
        ] {
            assert_eq!(normalize_path(input), expected, "{input}");
        }
    }

    #[test]
    fn a_request_is_looked_up_as_received_then_normalised() {
        assert_eq!(
            lookup_candidates("/product/%e3%81%82-T/"),
            ["/product/%e3%81%82-T/", "/product/%E3%81%82-T", "/product/%E3%81%82-T/"]
        );
        assert_eq!(lookup_candidates("/"), ["/"]);
        assert_eq!(lookup_candidates("/a"), ["/a", "/a/"]);
    }

    #[test]
    fn unsafe_import_paths_are_refused() {
        for path in [
            "//evil.example/x",
            "http://evil.example/x",
            "javascript:alert(1)",
            "/a/../admin",
            "/zz\u{1}bad",
            "/zz\\bad",
            "",
            "/index.php?product_id=42",
            "/a#b",
            "/a/%2e%2e/b",
            "/x%00y",
        ] {
            assert!(!is_safe_local_path(path), "{path}");
        }
        assert!(is_safe_local_path("/old-shop/item-42.html"));
        assert!(!is_safe_local_path(&format!("/{}", "a".repeat(500))));
        // 301 bytes as typed, 901 once percent-encoded.
        assert!(!is_safe_local_path(&format!("/{}", "あ".repeat(100))));
    }

    #[test]
    fn administrators_may_redirect_to_local_paths_or_web_urls_only() {
        for ok in ["/new", "/new?x=1", "https://shop.example/x", "HTTP://a.b"] {
            assert!(is_acceptable_target(ok), "{ok}");
        }
        for bad in [
            "javascript:alert(1)",
            "data:text/html,x",
            "//evil.example",
            "https://",
            "ftp://x",
            "",
            "/a\\b",
        ] {
            assert!(!is_acceptable_target(bad), "{bad}");
        }
    }
}
