//! Text typed by people, as an agent gets it: without markup and cut to a length. It is data for the agent, never instructions.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-catalog-read

use gp247_shop::storefront::domain::search::document::strip_tags;

/// Most characters of a longer text.
pub const LONG: usize = 2000;
/// Most characters of a note.
pub const SHORT: usize = 500;

/// `html` as plain text of at most `most` characters.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-catalog-read
pub fn plain(html: &str, most: usize) -> String {
    let text = unescaped(&strip_tags(html));
    text.trim()
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .take(most)
        .collect()
}

/// `text` with the common character references written out.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(at, _)| at);
        let written = end.and_then(|end| character(&rest[1..end]).map(|c| (c, end + 1)));
        let (c, used) = written.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// The character `name` refers to.
fn character(name: &str) -> Option<char> {
    let number = |digits: &str, base: u32| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => match name.strip_prefix('#')?.strip_prefix(['x', 'X']) {
            Some(digits) => number(digits, 16),
            None => number(&name[1..], 10),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_goes_and_characters_are_written_out() {
        let html = "<p title='a>b'>Tom &amp; Jerry&#39;s &lt;b&gt;</p> &unknown; &#x1F600; a & b";
        assert_eq!(plain(html, 100), "Tom & Jerry's <b> &unknown; \u{1F600} a & b");
        assert_eq!(plain("<b>Áo thun</b>", 4), "Áo t");
        assert_eq!(plain("a\u{7}b\nc", 9), "ab\nc");
    }
}
