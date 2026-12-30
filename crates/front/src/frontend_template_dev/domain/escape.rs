//! HTML escaping with the framework's rules, so theme output matches framework views.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

/// Escapes `& < > " '` as the framework does (`&#039;` for the apostrophe, `/` left as is).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 8);
    for character in input.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_the_five_entities_like_the_framework() {
        assert_eq!(
            escape_html(r#"<a href="x">Tom & 'Jerry'</a>/"#),
            "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#039;Jerry&#039;&lt;/a&gt;/"
        );
    }

    #[test]
    fn leaves_plain_text_and_unicode_alone() {
        assert_eq!(escape_html("Áo thun 100%"), "Áo thun 100%");
        assert_eq!(escape_html(""), "");
    }
}
