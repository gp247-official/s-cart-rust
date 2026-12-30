//! Text rules of the front CMS screens ported from S-Cart PHP: the URL slug (`gp247_word_format_url`), the page
//! alias (slug cut to 100 display columns, `gp247_word_limit`), the code of a banner type or link group, and the
//! `-copy-N` / "(copy)" suffixes of a duplicated page (ADR PHP `front-admin_page-duplicate`). Checked against the
//! shared vectors `tests/vectors/front-admin_text.json` (same cases as the shop catalog).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-002
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-page-duplicate

/// Longest page alias (form rule; the column holds 120).
pub const ALIAS_LIMIT: usize = 100;

/// Vietnamese letters folded to ASCII by `gp247_word_format_url` (lower and upper case rows of the PHP table).
const VIETNAMESE: [(char, &str); 14] = [
    ('a', "áàảãạăắặằẳẵâấầẩẫậ"),
    ('d', "đ"),
    ('e', "éèẻẽẹêếềểễệ"),
    ('i', "íìỉĩị"),
    ('o', "óòỏõọôốồổỗộơớờởỡợ"),
    ('u', "úùủũụưứừửữự"),
    ('y', "ýỳỷỹỵ"),
    ('A', "ÁÀẢÃẠĂẮẶẰẲẴÂẤẦẨẪẬ"),
    ('D', "Đ"),
    ('E', "ÉÈẺẼẸÊẾỀỂỄỆ"),
    ('I', "ÍÌỈĨỊ"),
    ('O', "ÓÒỎÕỌÔỐỒỔỖỘƠỚỜỞỠỢ"),
    ('U', "ÚÙỦŨỤƯỨỪỬỮỰ"),
    ('Y', "ÝỲỶỸỴ"),
];

/// ASCII letter a Vietnamese letter folds to, or the character itself.
fn fold(c: char) -> char {
    VIETNAMESE
        .iter()
        .find(|(_, letters)| letters.contains(c))
        .map_or(c, |(ascii, _)| *ascii)
}

/// Characters a run of which becomes one `-` (the PHP class `[\s\-/\\?()~.\[\]%*#@$^&!'"`;:]`).
fn is_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t'
            | '\n'
            | '\u{0B}'
            | '\u{0C}'
            | '\r'
            | '-'
            | '/'
            | '\\'
            | '?'
            | '('
            | ')'
            | '~'
            | '.'
            | '['
            | ']'
            | '%'
            | '*'
            | '#'
            | '@'
            | '$'
            | '^'
            | '&'
            | '!'
            | '\''
            | '"'
            | '`'
            | ';'
            | ':'
    )
}

/// URL slug of `text` as S-Cart PHP builds it: Vietnamese letters folded to ASCII, ASCII lower-cased, every run of
/// spaces and punctuation turned into one `-`; other characters (CJK, `_`, `+`, `,`…) kept.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub fn word_format_url(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    for c in text.chars().map(fold) {
        if is_separator(c) {
            if !in_run {
                out.push('-');
                in_run = true;
            }
        } else {
            out.push(c.to_ascii_lowercase());
            in_run = false;
        }
    }
    out
}

/// Display width of a character as `mb_strwidth` counts it: East Asian wide and full-width characters take two.
fn display_width(c: char) -> usize {
    let wide = matches!(u32::from(c),
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xA000..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE4F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD);
    if wide { 2 } else { 1 }
}

/// `text` cut to at most `limit` display columns with trailing whitespace dropped (`Str::limit($text, $limit, '')`).
pub fn limit_width(text: &str, limit: usize) -> String {
    if text.chars().map(display_width).sum::<usize>() <= limit {
        return text.to_string();
    }
    let mut width = 0;
    let cut: String = text
        .chars()
        .take_while(|c| {
            width += display_width(*c);
            width <= limit
        })
        .collect();
    cut.trim_end_matches([' ', '\t', '\n', '\r', '\0', '\u{0B}'])
        .to_string()
}

/// Alias of a page: the typed alias (the name when empty), slugged and cut to [`ALIAS_LIMIT`] columns.
///
/// AI-DLC: unit front-admin · story US-FADM-002
pub fn page_alias(alias: &str, fallback: &str) -> String {
    let source = if alias.trim().is_empty() { fallback } else { alias };
    limit_width(&word_format_url(source), ALIAS_LIMIT)
}

/// Code of a banner type or link group: slugged, cut to `max` characters (`mb_substr`).
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub fn record_code(code: &str, max: usize) -> String {
    word_format_url(code.trim()).chars().take(max).collect()
}

/// `base-copy` (`n = 1`) or `base-copy-n`, the base cut to fit `max` characters and its trailing dashes dropped
/// (`PageDuplicator`).
///
/// AI-DLC: unit front-admin · story US-FADM-page-duplicate
pub fn copy_suffix(base: &str, n: u32, max: usize) -> String {
    let suffix = if n == 1 {
        "-copy".to_string()
    } else {
        format!("-copy-{n}")
    };
    let room = max.saturating_sub(suffix.chars().count());
    let head: String = base.chars().take(room).collect();
    format!("{}{suffix}", head.trim_end_matches('-'))
}

/// Title of a duplicate: `name` cut so that `name + " " + label` fits `max` characters, then the label.
///
/// AI-DLC: unit front-admin · story US-FADM-page-duplicate
pub fn copy_title(name: &str, label: &str, max: usize) -> String {
    let label = label.trim();
    let room = max.saturating_sub(label.chars().count() + 1);
    let head: String = name.chars().take(room).collect();
    format!("{} {label}", head.trim_end()).trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cases shared with the shop catalog, rebuilt from the PHP helpers.
    const VECTORS: &str = include_str!("../../../tests/vectors/front-admin_text.json");

    #[test]
    fn the_text_rules_match_the_php_vectors() {
        let file: serde_json::Value = serde_json::from_str(VECTORS).unwrap();
        let cases = file["cases"].as_array().unwrap();
        assert!(cases.len() >= 20);
        for case in cases {
            let input = &case["input"];
            let text = |key: &str| input[key].as_str().unwrap().to_string();
            let actual = match input["fn"].as_str().unwrap() {
                "word_format_url" => word_format_url(&text("text")),
                "catalog_alias" => page_alias(&text("alias"), &text("fallback")),
                "copy_suffix" => copy_suffix(
                    &text("base"),
                    u32::try_from(input["n"].as_u64().unwrap()).unwrap(),
                    usize::try_from(input["max"].as_u64().unwrap()).unwrap(),
                ),
                other => panic!("unknown vector function {other}"),
            };
            assert_eq!(actual, case["expected"].as_str().unwrap(), "{}", case["name"]);
        }
    }

    #[test]
    fn codes_are_slugged_and_cut_by_characters() {
        assert_eq!(record_code(" Home Slider ", 20), "home-slider");
        assert_eq!(record_code("Quảng cáo đầu trang chủ lớn", 20), "quang-cao-dau-trang-");
    }

    #[test]
    fn a_page_alias_falls_back_to_the_name() {
        assert_eq!(page_alias("", "Giới thiệu"), "gioi-thieu");
        assert_eq!(page_alias("About Us", "x"), "about-us");
        assert_eq!(page_alias(&"a".repeat(150), "x").len(), ALIAS_LIMIT);
    }

    #[test]
    fn duplicate_titles_keep_the_label_within_the_limit() {
        assert_eq!(copy_title("About", "(bản sao)", 200), "About (bản sao)");
        let long = "x".repeat(200);
        let title = copy_title(&long, "(copy)", 200);
        assert_eq!(title.chars().count(), 200);
        assert!(title.ends_with(" (copy)"));
        assert_eq!(copy_suffix("about", 1, 100), "about-copy");
        assert_eq!(copy_suffix(&"a".repeat(100), 12, 100).chars().count(), 100);
    }
}
