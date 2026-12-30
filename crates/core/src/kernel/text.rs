//! Text helpers shared by every crate, without I/O: the URL slug of S-Cart PHP (`gp247_word_format_url`) and the
//! display-width cut of `Str::limit`. Catalog aliases (shop) and custom field codes (core) use them.
// @aidlc-unit compat-foundation
// @aidlc-story US-SADM-001
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-adr ADR-compat-foundation-shared-kernel-types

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

/// Characters a run of which becomes one `-` (the PHP class `[\s\-/\\?()~.\[\]%*#@$^&!'"`;:]`, `\s` in byte mode).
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
/// spaces and punctuation turned into one `-`. Other characters (CJK, `_`, `+`, `,`…) are kept.
///
/// AI-DLC: unit compat-foundation · story US-SADM-001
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

/// Display width of a character as `mb_strwidth` counts it: East Asian wide and full-width characters take two
/// columns.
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
