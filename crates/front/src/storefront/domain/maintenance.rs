//! Where the reminder administrators see goes in a page (ADR-storefront-maintenance-mode): right after the `<body>`
//! tag, whatever template wrote the page.
// @aidlc-unit storefront
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-storefront-maintenance-mode

/// `page` with `strip` right after its `<body …>` tag; unchanged when it has none (a fragment, not a page).
///
/// AI-DLC: unit storefront · story US-DEP-005
pub fn insert_after_body_tag(page: &str, strip: &str) -> String {
    let Some(at) = end_of_body_tag(page) else {
        return page.to_owned();
    };
    let mut whole = String::with_capacity(page.len() + strip.len());
    whole.push_str(&page[..at]);
    whole.push_str(strip);
    whole.push_str(&page[at..]);
    whole
}

/// Offset just after the `>` that ends the `<body` tag; a `>` inside a quoted attribute does not end it.
fn end_of_body_tag(page: &str) -> Option<usize> {
    const TAG: &str = "<body";
    let bytes = page.as_bytes();
    let start = (0..bytes.len().saturating_sub(TAG.len())).find(|&at| {
        bytes[at..at + TAG.len()].eq_ignore_ascii_case(TAG.as_bytes())
            && matches!(bytes[at + TAG.len()], b'>' | b' ' | b'\t' | b'\n' | b'\r')
    })?;
    let mut quote = None;
    for (offset, &byte) in bytes[start..].iter().enumerate() {
        match (quote, byte) {
            (None, b'>') => return Some(start + offset + 1),
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::insert_after_body_tag;

    #[test]
    fn the_strip_follows_the_body_tag() {
        for (page, expected) in [
            ("<html><body><p>x</p></body>", "<html><body>|<p>x</p></body>"),
            (
                "<BODY class=\"a > b\" data-x='>'>é</BODY>",
                "<BODY class=\"a > b\" data-x='>'>|é</BODY>",
            ),
            ("<body\n id=a>\n<p>", "<body\n id=a>|\n<p>"),
        ] {
            assert_eq!(insert_after_body_tag(page, "|"), expected);
        }
    }

    #[test]
    fn a_fragment_or_a_broken_tag_is_left_alone() {
        for page in ["", "<p>x</p>", "<bodyguard>", "<body", "<body class=\"open>"] {
            assert_eq!(insert_after_body_tag(page, "|"), page);
        }
    }
}
