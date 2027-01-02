//! HTML written by administrators (content pages, product content) cleaned before templates print it as a `*_html`
//! field, shared by every crate with storefront screens: formatting kept, scripts, event handlers, frames and unsafe URLs
//! removed. Of a style only the colours, the size and the alignment of the text are kept, rebuilt from values this module
//! understands (ADR-storefront-rich-content-output).
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-rich-content-output

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Tags kept.
const TAGS: [&str; 42] = [
    "a",
    "abbr",
    "b",
    "blockquote",
    "br",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "ins",
    "li",
    "ol",
    "p",
    "pre",
    "s",
    "small",
    "span",
    "strong",
    "sub",
    "sup",
    "table",
    "tbody",
    "td",
    "u",
];
/// Table tags kept in addition to [`TAGS`].
const TABLE_TAGS: [&str; 4] = ["tfoot", "th", "thead", "tr"];
/// Attributes kept on every tag.
const GENERIC_ATTRIBUTES: [&str; 3] = ["class", "style", "title"];
/// Ways text can be aligned.
const ALIGNMENTS: [&str; 6] = ["center", "end", "justify", "left", "right", "start"];
/// Units a text size can have, with the smallest and the largest size kept: small enough to stay readable in one, large
/// enough to push the rest of the page away in the other.
const FONT_SIZES: [(&str, f64, f64); 5] = [
    ("px", 8.0, 72.0),
    ("pt", 6.0, 54.0),
    ("rem", 0.5, 4.5),
    ("em", 0.5, 4.5),
    ("%", 50.0, 450.0),
];
/// Longest colour name of CSS (`lightgoldenrodyellow`).
const COLOR_NAME_MAX: usize = 20;
/// URL schemes kept in `href` / `src`; relative URLs are kept too.
const URL_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// The configured cleaner, built once.
static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut tag_attributes: HashMap<&'static str, HashSet<&'static str>> = HashMap::new();
    tag_attributes.insert("a", HashSet::from(["href", "target"]));
    tag_attributes.insert("img", HashSet::from(["src", "alt", "width", "height", "loading"]));
    tag_attributes.insert("td", HashSet::from(["colspan", "rowspan"]));
    tag_attributes.insert("th", HashSet::from(["colspan", "rowspan"]));
    let mut builder = ammonia::Builder::default();
    builder
        .tags(TAGS.iter().chain(TABLE_TAGS.iter()).copied().collect())
        .generic_attributes(HashSet::from(GENERIC_ATTRIBUTES))
        .tag_attributes(tag_attributes)
        .url_schemes(HashSet::from(URL_SCHEMES))
        .url_relative(ammonia::UrlRelative::PassThrough)
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(|_, attribute, value| match attribute {
            "style" => kept_style(value).map(Cow::Owned),
            _ => Some(Cow::Borrowed(value)),
        })
        .strip_comments(true);
    builder
});

/// The part of a `style` that is kept, written anew; `None` when nothing is.
fn kept_style(style: &str) -> Option<String> {
    let kept: Vec<String> = style
        .split(';')
        .filter_map(|rule| {
            let (property, value) = rule.split_once(':')?;
            let property = property.trim().to_ascii_lowercase();
            let value = value.trim().to_ascii_lowercase();
            keeps(&property, &value).then(|| format!("{property}: {value}"))
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("; "))
}

/// Whether a style may set `property` to `value`, both in lower case; anything else could move content over the page or
/// load a file.
fn keeps(property: &str, value: &str) -> bool {
    match property {
        "color" | "background-color" => is_color(value),
        "font-size" => is_font_size(value),
        "text-align" => ALIGNMENTS.contains(&value),
        _ => false,
    }
}

/// Whether `value` is a size of text within the bounds of its unit.
fn is_font_size(value: &str) -> bool {
    FONT_SIZES.iter().any(|(unit, least, most)| {
        value
            .strip_suffix(unit)
            // WHY checked: a number may also be written `1e1` or `inf`, which is nobody's text size.
            .filter(|number| number.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.'))
            .and_then(|number| number.parse::<f64>().ok())
            .is_some_and(|number| (*least..=*most).contains(&number))
    })
}

/// Whether `value` (in lower case) is a colour: a name, `#rgb`…`#rrggbbaa`, or `rgb()` / `rgba()` of plain numbers.
///
/// WHY a list of what is allowed: a CSS value can also hold `url(…)`, `var(…)` or an escape that hides either.
fn is_color(value: &str) -> bool {
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    }
    let numbers = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'));
    match numbers {
        Some(numbers) => {
            let parts: Vec<&str> = numbers.split(',').map(str::trim).collect();
            matches!(parts.len(), 3 | 4)
                && parts
                    .iter()
                    .all(|part| (1..=5).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        }
        None => (3..=COLOR_NAME_MAX).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_lowercase()),
    }
}

/// Cleaned copy of `html`, safe to print unescaped.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn clean(html: &str) -> String {
    CLEANER.clean(html).to_string()
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn scripts_handlers_and_unsafe_urls_are_removed() {
        for payload in [
            "<script>alert(1)</script>",
            "<img src=x onerror=alert(1)>",
            "<a href=\"JaVaScRiPt:alert(1)\">x</a>",
            "<a href=\"&#106;avascript:alert(1)\">x</a>",
            "<svg onload=alert(1)>",
            "<a href=\"data:text/html,<script>alert(1)</script>\">x</a>",
            "<p style=\"background:url(javascript:alert(1))\">x</p>",
            "<iframe src=\"https://evil.example\"></iframe>",
        ] {
            let cleaned = clean(payload).to_lowercase();
            for bad in [
                "<script",
                "onerror",
                "onload",
                "javascript:",
                "data:",
                "style=",
                "<iframe",
                "<svg",
            ] {
                assert!(!cleaned.contains(bad), "{payload} -> {cleaned}");
            }
        }
    }

    #[test]
    fn formatting_and_plain_links_stay() {
        let cleaned = clean(
            "<h2>Size</h2><p><strong>Soft</strong> <a href=\"/care\">care</a></p><img src=\"/data/a.jpg\" alt=\"A\">",
        );
        assert!(cleaned.contains("<h2>Size</h2>"));
        assert!(cleaned.contains("<strong>Soft</strong>"));
        assert!(cleaned.contains("href=\"/care\""));
        assert!(cleaned.contains("rel=\"noopener noreferrer\""));
        assert!(cleaned.contains("src=\"/data/a.jpg\""));
    }

    #[test]
    fn the_colours_of_the_text_and_its_background_stay() {
        for (style, kept) in [
            ("color: #9E0B0F;", "color: #9e0b0f"),
            ("COLOR:Red", "color: red"),
            ("color: rgb(158, 11, 15)", "color: rgb(158, 11, 15)"),
            (
                "background-color: rgba(255,212,59,0.5)",
                "background-color: rgba(255,212,59,0.5)",
            ),
            (
                "color: #fff; position: fixed; background-color: #1b1b1c",
                "color: #fff; background-color: #1b1b1c",
            ),
        ] {
            let cleaned = clean(&format!("<p><span style=\"{style}\">Soft</span></p>"));
            assert_eq!(cleaned, format!("<p><span style=\"{kept}\">Soft</span></p>"));
        }
    }

    #[test]
    fn the_size_the_alignment_and_the_strike_of_the_text_stay() {
        for kept in [
            "text-align: center",
            "text-align: justify",
            "font-size: 20px",
            "font-size: 13.5pt",
            "font-size: 1.25rem",
            "font-size: 1.5em",
            "font-size: 120%",
            "font-size: 18px; color: #9e0b0f; text-align: right",
        ] {
            assert_eq!(
                clean(&format!("<p style=\"{kept}\">Soft</p>")),
                format!("<p style=\"{kept}\">Soft</p>")
            );
        }
        assert_eq!(clean("<p><s>12</s> 9</p>"), "<p><s>12</s> 9</p>");
    }

    #[test]
    fn a_style_nested_very_deeply_is_dropped_and_breaks_nothing() {
        let deep = format!("{}1px{}", "calc(".repeat(5_000), ")".repeat(5_000));
        for style in [
            format!("font-size: {deep}"),
            format!("width: {deep}"),
            format!("color: {}", "rgb(".repeat(5_000)),
        ] {
            assert_eq!(clean(&format!("<p style=\"{style}\">Soft</p>")), "<p>Soft</p>");
            assert_eq!(
                clean(&format!("<p style=\"{style}; color: red\">Soft</p>")),
                "<p style=\"color: red\">Soft</p>"
            );
        }
    }

    #[test]
    fn nothing_else_a_style_can_do_stays() {
        for style in [
            "font-size: 900px",
            "font-size: 1px",
            "font-size: 0",
            "font-size: 1e1px",
            "font-size: infpx",
            "font-size: -20px",
            "font-size: calc(20px * 9)",
            "font-size: 20vw",
            "font-size: px",
            "font-size: 20px url(x)",
            "text-align: url(x)",
            "text-align: center !important",
            "float: left",
            "text-decoration: line-through",
            "position: fixed; inset: 0; z-index: 99",
            "background: url(https://evil.example/x.png)",
            "background-color: url(https://evil.example/x.png)",
            "color: expression(alert(1))",
            "color: var(--secret)",
            "color: red url(//evil.example)",
            "color: \\75 rl(x)",
            "color: red !important",
            "color: rgb(1, 2, 3) url(x)",
            "color: rgb(url(x), 2, 3)",
            "color: #12345",
            "color: attr(title)",
            "color:",
            "--x: red",
            "line-height: 90px; display: none",
            "color/**/: red",
        ] {
            let cleaned = clean(&format!("<p style='{style}'>x</p>"));
            assert_eq!(cleaned, "<p>x</p>", "{style}");
        }
    }
}
