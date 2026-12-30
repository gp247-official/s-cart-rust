//! Search-engine verification codes (Google, Bing): a pasted `<meta … content="X">` keeps only `X`; only tokens of
//! `A-Z a-z 0-9 _ -` up to 100 characters are saved or printed (PHP `SeoMeta::normalizeVerificationInput`).
// @aidlc-unit seo
// @aidlc-story US-SEO-site-verification
// @aidlc-adr ADR-seo-head-resolution

/// Longest token.
pub const TOKEN_MAX: usize = 100;

/// The token typed or pasted: the `content` attribute of a pasted meta tag, else the trimmed input.
///
/// AI-DLC: unit seo · story US-SEO-site-verification
pub fn normalize_input(raw: &str) -> String {
    let trimmed = raw.trim();
    content_attribute(trimmed).map_or_else(|| trimmed.to_string(), |value| value.trim().to_string())
}

/// Whether `token` may be saved and printed.
///
/// AI-DLC: unit seo · story US-SEO-site-verification
pub fn is_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= TOKEN_MAX
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A stored value as printed: the trimmed token when valid, nothing otherwise.
///
/// AI-DLC: unit seo · story US-SEO-site-verification
pub fn printable(stored: &str) -> Option<String> {
    let token = stored.trim();
    is_token(token).then(|| token.to_string())
}

/// The value of a `content="…"` (or `'…'`) attribute, case-insensitive, spaces allowed around `=`.
fn content_attribute(text: &str) -> Option<&str> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("content") {
        let start = from + found + "content".len();
        let rest = text[start..].trim_start();
        if let Some(after_eq) = rest.strip_prefix('=') {
            let after_eq = after_eq.trim_start();
            let mut chars = after_eq.chars();
            if let Some('"' | '\'') = chars.next() {
                let body = chars.as_str();
                if let Some(end) = body.find(['"', '\'']) {
                    return Some(&body[..end]);
                }
            }
        }
        from = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_meta_tags_keep_only_their_content() {
        assert_eq!(
            normalize_input(r#"<meta name="google-site-verification" content="ZZpasted-Tag_9" />"#),
            "ZZpasted-Tag_9"
        );
        assert_eq!(normalize_input("  ZZgoogle-Code_123 "), "ZZgoogle-Code_123");
        assert_eq!(normalize_input("<meta CONTENT = 'abc'>"), "abc");
    }

    #[test]
    fn only_plain_tokens_are_accepted() {
        assert!(is_token("ZZgoogle-Code_123"));
        assert!(is_token("ZZBING0123456789"));
        assert!(!is_token(r#"zz"><script>alert(1)</script>"#));
        assert!(!is_token(&"a".repeat(101)));
        assert!(!is_token(""));
        assert_eq!(printable(" bad value "), None);
        assert_eq!(printable(" ok "), Some("ok".into()));
    }
}
