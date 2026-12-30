//! What a storefront partial of a declarative plugin, or the view of a template, makes the shopper's browser do: run script (script-like
//! tags, `on*` handlers, `javascript:` URLs…) or load from another address (any absolute or protocol-relative
//! URL). The package must declare `storefront.scripts` / `storefront.external_origins` for what it uses; this
//! scan is the static half of that rule (the browser-side half is the storefront CSP).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces
// @aidlc-adr ADR-plugin-manager-declared-permission-approval

use std::collections::BTreeSet;

use super::permissions::normalize_origin;

/// Tags that run script or embed another document.
const ACTIVE_TAGS: [&str; 10] = [
    "script", "iframe", "frame", "frameset", "object", "embed", "applet", "base", "meta", "portal",
];
/// URL schemes that run script or render a document.
const ACTIVE_SCHEMES: [&str; 3] = ["javascript:", "vbscript:", "data:text/html"];
/// Characters of a host and port after `//`.
const HOST_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789.-:";

/// What one partial uses.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkupUse {
    /// Why the partial runs script (`<script>`, `onclick`, `javascript:`…); empty when it does not.
    pub scripts: BTreeSet<String>,
    /// `https://host[:port]` origins the partial loads from or links to.
    pub origins: BTreeSet<String>,
    /// Addresses that can never be declared (`http://`, a host built by the template…).
    pub undeclarable: BTreeSet<String>,
}

/// Scans `source` (HTML with Jinja) for script and external addresses.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn scan_markup(source: &str) -> MarkupUse {
    // WHY: browsers treat `\` as `/` in URLs and drop tabs / newlines inside a scheme, so the scan does too.
    let lower = source.to_ascii_lowercase().replace('\\', "/");
    let mut found = MarkupUse::default();
    scan_tags(&lower, Page::Partial, &mut found);
    scan_schemes(&lower, &mut found);
    scan_urls(&lower, &mut found);
    found
}

/// Why the view of a template runs script; empty when it does not. The rules of [`scan_markup`] for script, fitted to
/// whole pages: every page has `<meta>` tags, so one counts only when it acts as a header (`http-equiv`), and a word
/// of a Jinja expression inside a tag is not a handler unless a value is assigned to it.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-template-inline-script-permission
pub fn scan_template(source: &str) -> BTreeSet<String> {
    let lower = source.to_ascii_lowercase().replace('\\', "/");
    let mut found = MarkupUse::default();
    scan_tags(&lower, Page::Whole, &mut found);
    scan_schemes(&lower, &mut found);
    found.scripts
}

/// What kind of HTML is scanned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    /// A piece put into a page.
    Partial,
    /// The page itself.
    Whole,
}

/// URL schemes that run script, wherever they are written.
fn scan_schemes(lower: &str, found: &mut MarkupUse) {
    let squeezed: String = lower.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    for scheme in ACTIVE_SCHEMES {
        if squeezed.contains(scheme) {
            found.scripts.insert(scheme.trim_end_matches(':').to_string());
        }
    }
}

/// Script-like tags, `on*` / `srcdoc` attributes and character references inside tags.
///
/// WHY every `<` is looked at, even inside what seems to be a value or a comment: guessing wrong where a quote ends
/// would hide the script behind it, while a needless permission costs nothing.
fn scan_tags(lower: &str, page: Page, found: &mut MarkupUse) {
    let bytes = lower.as_bytes();
    for (open, _) in lower.match_indices('<') {
        let start = open + 1;
        let name_len = bytes[start..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-')
            .count();
        let name = &lower[start..start + name_len];
        if written_by_jinja(&lower[start..], name) {
            found.scripts.insert("tag named by the template".to_string());
        }
        if name_len == 0 {
            continue;
        }
        let inside = &lower[start + name_len..tag_end(bytes, start + name_len)];
        let ordinary_meta = page == Page::Whole && name == "meta" && !inside.contains("http-equiv");
        if ACTIVE_TAGS.contains(&name) && !ordinary_meta {
            found.scripts.insert(format!("<{name}>"));
        }
        // WHY a second look: `{% if a %}onclick{% endif %}="…"` is a handler once rendered.
        for attribute in assigned_names(inside)
            .into_iter()
            .chain(assigned_names(&without_jinja(inside)))
        {
            if attribute.starts_with("on") || attribute == "srcdoc" {
                found.scripts.insert(attribute);
            }
        }
        if has_built_name(inside) {
            found.scripts.insert("attribute named by the template".to_string());
        }
        if inside.contains("&#") || inside.contains("&colon;") || inside.contains("&tab;") {
            // WHY: character references inside a tag only serve to hide a scheme or a handler.
            found.scripts.insert("character reference in a tag".to_string());
        }
    }
}

/// Longest Jinja comment or statement looked for inside a tag name.
const NAME_MARK_MAX: usize = 4096;

/// Whether Jinja takes part in the tag name `rest` begins with, in a way that may make one of [`ACTIVE_TAGS`]: `<{{ tag }}`,
/// `<scr{# #}ipt`. A name that stands on its own before a statement (`<a{% if on %} class="on"{% endif %}>`) stays harmless;
/// what an expression right behind a name may write besides is for [`has_built_name`].
fn written_by_jinja(rest: &str, name: &str) -> bool {
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    if !["{{", "{%", "{#"]
        .iter()
        .any(|open| rest[name.len().min(rest.len())..].starts_with(open))
    {
        return false;
    }
    let head = tag_head(rest);
    match head.split_once("{{") {
        Some((before, _)) => ACTIVE_TAGS.iter().any(|tag| tag.starts_with(before)),
        // The name is put together from the pieces the statements choose from.
        None => ACTIVE_TAGS.iter().any(|tag| head.contains(tag)),
    }
}

/// The tag name `rest` begins with, without the statements and comments inside it; `{{` stands for what an expression, or a
/// mark without an end, may write.
fn tag_head(mut rest: &str) -> String {
    let mut head = String::new();
    loop {
        let closing = match rest.as_bytes() {
            [b'{', b'{', ..] => return head + "{{",
            [b'{', b'%', ..] => "%}",
            [b'{', b'#', ..] => "#}",
            _ => match rest.chars().next() {
                Some(symbol) if !symbol.is_whitespace() && !matches!(symbol, '>' | '/') => {
                    head.push(symbol);
                    rest = &rest[symbol.len_utf8()..];
                    continue;
                }
                _ => return head,
            },
        };
        let within = rest.as_bytes().windows(2).take(NAME_MARK_MAX);
        match within.enumerate().skip(2).find(|(_, pair)| *pair == closing.as_bytes()) {
            Some((end, _)) => rest = &rest[end + 2..],
            None => return head + "{{",
        }
    }
}

/// Whether a Jinja expression inside a tag writes more than the value of a quoted attribute: it may write a handler, in full
/// (`{{ attrs }}`), in part (`{{ 'on' }}click=`), or behind a value without quotes, which a space ends. A fixed word, as in
/// `{{ 'selected' if on }}`, is harmless.
fn has_built_name(inside: &str) -> bool {
    let plain = without_statements(inside);
    let bytes = plain.as_bytes();
    let (mut quote, mut after_equals, mut at) = (None, false, 0);
    while at < bytes.len() {
        if plain[at..].starts_with("{{") {
            let end = plain[at..].find("}}").map_or(plain.len(), |end| at + end + 2);
            if quote.is_none() {
                let Some(word) = fixed_word(&plain[at + 2..end.saturating_sub(2).max(at + 2)]) else {
                    return true;
                };
                let before = at.checked_sub(1).and_then(|index| bytes.get(index));
                let joined_before = before.is_some_and(|byte| !byte.is_ascii_whitespace() && !b"\"'=".contains(byte));
                let joined_after = bytes
                    .get(end)
                    .is_some_and(|byte| !byte.is_ascii_whitespace() && *byte != b'/');
                if (joined_before && !word.starts_with(' ')) || (joined_after && !word.ends_with(' ')) {
                    return true;
                }
            }
            at = end;
            after_equals = false;
            continue;
        }
        let byte = bytes[at];
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if after_equals && (byte == b'"' || byte == b'\'') => quote = Some(byte),
            None => {}
        }
        after_equals = quote.is_none() && (byte == b'=' || (after_equals && byte.is_ascii_whitespace()));
        // WHY whole characters: a name or value may hold any letter, and an index inside one would panic.
        at += plain[at..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The word the Jinja `expression` prints, when it is one written in the template, perhaps under a condition.
fn fixed_word(expression: &str) -> Option<&str> {
    let expression = expression.trim().trim_matches('-').trim();
    let quote = expression
        .chars()
        .next()
        .filter(|symbol| matches!(symbol, '"' | '\''))?;
    let (word, rest) = expression[1..].split_once(quote)?;
    let rest = rest.trim();
    let letters = word
        .trim()
        .chars()
        .all(|symbol| symbol.is_ascii_alphanumeric() || symbol == '-');
    let alone = rest.is_empty() || (rest.starts_with("if ") && !rest.contains(" else "));
    (letters && alone).then_some(word)
}

/// `text` without its Jinja statements and comments; expressions stay.
fn without_statements(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = ["{%", "{#"].iter().filter_map(|mark| rest.find(mark)).min() {
        kept.push_str(&rest[..open]);
        let closing = if rest[open..].starts_with("{%") { "%}" } else { "#}" };
        rest = rest[open..].find(closing).map_or("", |end| &rest[open + end + 2..]);
    }
    kept.push_str(rest);
    kept
}

/// `text` without its Jinja statements, expressions and comments.
fn without_jinja(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let closing = match rest.as_bytes().get(open + 1) {
            Some(b'%') => "%}",
            Some(b'{') => "}}",
            Some(b'#') => "#}",
            _ => {
                kept.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
                continue;
            }
        };
        kept.push_str(&rest[..open]);
        rest = rest[open..]
            .find(closing)
            .map_or("", |end| &rest[open + end + closing.len()..]);
    }
    kept.push_str(rest);
    kept
}

/// Index of the `>` closing a tag whose attributes start at `from`; the end of input when unclosed. As in a browser, a
/// quote opens a value only right after `=`: the apostrophe of `title=it's` does not.
fn tag_end(bytes: &[u8], from: usize) -> usize {
    let mut quote = None;
    let mut after_equals = false;
    for (index, byte) in bytes.iter().enumerate().skip(from) {
        match (quote, *byte) {
            (Some(open), close) if open == close => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') if after_equals => quote = Some(*byte),
            (None, b'>') => return index,
            _ => {}
        }
        after_equals = *byte == b'=' || (after_equals && byte.is_ascii_whitespace());
    }
    bytes.len()
}

/// Names of the attributes given a value inside a tag (the values themselves are skipped).
fn assigned_names(inside: &str) -> Vec<String> {
    let bytes = inside.as_bytes();
    let spaces = |from: usize| bytes[from..].iter().take_while(|b| b.is_ascii_whitespace()).count();
    let mut names = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_alphabetic() {
            index += 1;
            continue;
        }
        let end = index
            + bytes[index..]
                .iter()
                .take_while(|b| !b.is_ascii_whitespace() && !b"=/>\"'".contains(b))
                .count();
        let equals = end + spaces(end);
        if bytes.get(equals) != Some(&b'=') || bytes.get(equals + 1) == Some(&b'=') {
            index = end;
            continue;
        }
        names.push(inside[index..end].to_string());
        let value = equals + 1 + spaces(equals + 1);
        index = value
            + match bytes.get(value) {
                Some(quote @ (b'"' | b'\'')) => bytes[value + 1..]
                    .iter()
                    .position(|b| b == quote)
                    .map_or(bytes.len() - value, |length| length + 2),
                _ => bytes[value..].iter().take_while(|b| !b.is_ascii_whitespace()).count(),
            };
    }
    names
}

/// Absolute (`http(s)://`) and protocol-relative (`//host`) addresses.
fn scan_urls(lower: &str, found: &mut MarkupUse) {
    let bytes = lower.as_bytes();
    let mut at = 0;
    while let Some(offset) = lower[at..].find("//") {
        let slashes = at + offset;
        at = slashes + 2;
        let before = &bytes[..slashes];
        let secure = before.ends_with(b"https:");
        let plain = before.ends_with(b"http:");
        let relative = before
            .last()
            .is_some_and(|b| b"\"'=(,".contains(b) || b.is_ascii_whitespace());
        if !(secure || plain || relative) {
            continue;
        }
        let host_len = bytes[at..].iter().take_while(|b| HOST_CHARS.contains(b)).count();
        let host = &lower[at..at + host_len];
        if host.is_empty() && relative {
            continue;
        }
        let origin = format!("https://{host}");
        match normalize_origin(&origin) {
            Some(origin) if !plain => {
                found.origins.insert(origin);
            }
            _ if plain => {
                found.undeclarable.insert(format!("http://{host}"));
            }
            _ => {
                found.undeclarable.insert(format!("{origin}…"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn plain_markup_with_shop_data_uses_nothing() {
        let found = scan_markup(r#"<div class="promo"><a href="/cart">{{ product.name }}</a> 2 // 3</div>"#);
        assert_eq!(found, MarkupUse::default());
    }

    #[test]
    fn script_tags_handlers_and_script_urls_are_scripts() {
        assert_eq!(scan_markup("<SCRIPT>alert(1)</script>").scripts, set(&["<script>"]));
        assert_eq!(
            scan_markup(r#"<img src="/a.png" onerror="x()">"#).scripts,
            set(&["onerror"])
        );
        assert_eq!(
            scan_markup("<a href=\"java\tscript:x()\">a</a>").scripts,
            set(&["javascript"])
        );
        assert_eq!(
            scan_markup(r#"<iframe srcdoc="<b>"></iframe>"#).scripts,
            set(&["<iframe>", "srcdoc"])
        );
        assert_eq!(
            scan_markup(r#"<a href="&#106;avascript:x()">a</a>"#).scripts,
            set(&["character reference in a tag"])
        );
        assert_eq!(scan_markup(r#"<p title="a > b onclick=">ok</p>"#).scripts, set(&[]));
    }

    #[test]
    fn a_tag_or_handler_put_together_by_jinja_is_a_script() {
        for source in [
            "<{{ 'script' }}>x()</{{ 'script' }}>",
            "<scr{# #}ipt>x()</script>",
            "<{% if a %}b{% else %}script{% endif %}>",
            "<if{# never closed",
        ] {
            let found = scan_markup(source).scripts;
            assert!(found.contains("tag named by the template"), "{source}: {found:?}");
        }
        for source in [
            "<b {{ 'onclick' }}=\"x()\">",
            "<b data-a=\"1\" {{ 'on' }}click = 'x()'>",
            "<b {% if a %}on{% endif %}{{ 'click' }}=\"x()\">",
            "<img {{ 'src=x on' ~ 'error=alert(1)' }}>",
            "<b class={{ 'a on' ~ 'click=alert(1)' }}>",
            "<input value={{ v }} name=\"q\">",
            "<b {{ attrs }}>",
            "<h{{ level }}>",
        ] {
            let found = scan_markup(source).scripts;
            assert!(found.contains("attribute named by the template"), "{source}: {found:?}");
        }
        for source in [
            "<h{{ '2' }} class=\"{{ a }}\">{{ b }}</h2>",
            "<option value=\"{{ v }}\" {{ 'selected' if on }}>",
            "<option value=\"{{ v }}\"{{ ' selected' if v == \"a\" }}>",
            "<input value=\"{{ v }}\" {{ \"checked\" if on }}/>",
            "<a href=\"/x?a={{ a }}&b={{ b }}=\" title='{{ t }}'>",
            "<a{% if on %} aria-current=\"page\"{% endif %} href=\"{{ url }}\">",
            "<p{# note #} class=\"{{ a }}\" title=\"é\">é</p>",
        ] {
            assert_eq!(scan_markup(source).scripts, set(&[]), "{source}");
        }
    }

    #[test]
    fn a_quote_out_of_place_hides_no_script_of_a_partial() {
        for source in [
            "<!-- don't --><script>x()</script>",
            "<p title=it's>a</p><script>x()</script>",
            "{{ don't }}<b x='>'><script>",
        ] {
            assert!(scan_markup(source).scripts.contains("<script>"), "{source}");
        }
        assert_eq!(
            scan_markup("<option value=one {{ 'only' if one }} selected>a</option>").scripts,
            set(&[])
        );
    }

    #[test]
    fn external_addresses_are_origins_or_undeclarable() {
        let found = scan_markup(
            r#"<img src="https://CDN.example.com/a.png?{{ q }}"><img src='//img.example.org:8443/x'>
               <style>.a{background:url(https://bg.example.net/x.png)}</style><a href="http://plain.example.com">x</a>
               <img src="https://{{ host }}/x"> <img src="\\evil.example.com/x">"#,
        );
        assert_eq!(
            found.origins,
            set(&[
                "https://bg.example.net",
                "https://cdn.example.com",
                "https://evil.example.com",
                "https://img.example.org:8443"
            ])
        );
        assert_eq!(found.undeclarable, set(&["http://plain.example.com", "https://…"]));
    }

    #[test]
    fn the_view_of_a_template_runs_script_as_a_partial_does() {
        for (source, why) in [
            ("<script>x()</script>", "<script>"),
            ("{% raw %}{{ <SCRIPT src=/a.js> }}{% endraw %}", "<script>"),
            ("<img src=x {% if a %}onerror{% endif %} = 'x()'>", "onerror"),
            ("<meta http-equiv=\"refresh\" content=\"0;url=/x\">", "<meta>"),
            ("<iframe src=/x></iframe>", "<iframe>"),
            ("<!-- don't --><script>x()</script>", "<script>"),
            ("<p title=it's>a</p><script>x()</script>", "<script>"),
            ("<p title=it's onclick=x()>a</p>", "onclick"),
            ("<b {{ a }}onclick{# c #}={{ code }}>", "onclick"),
            ("<a href=\"java\nscript:x()\">a</a>", "javascript"),
        ] {
            assert!(
                scan_template(source).contains(why),
                "{source}: {:?}",
                scan_template(source)
            );
        }
    }

    #[test]
    fn an_ordinary_page_runs_no_script() {
        let page = r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=1">
            <link rel="stylesheet" href="{{ asset('css/a.css') }}"></head><body>
            <option value="1" {% if only == 1 or on_sale %}selected{% endif %}>one</option>
            <svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>
            <a href="https://social.example/x">us</a></body></html>"#;
        assert_eq!(scan_template(page), set(&[]));
    }
}
