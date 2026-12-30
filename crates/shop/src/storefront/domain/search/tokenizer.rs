//! Text → search terms, the same way for product texts (index) and the shopper's keyword (search), so the two
//! always meet. A port of S-Cart PHP `GP247\Shop\Search\Tokenizer`, checked with the shared vectors: full-width ASCII
//! to half-width, kana to full-width katakana, lower case, accents removed from Latin letters only (`đ` → `d`),
//! every non-letter / non-digit separates words, CJK runs become bigrams (plus each character on the index side).
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-adr ADR-storefront-product-search-index

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

/// Longest stored term, in characters (`gp247_shop_search_term.term`).
pub const MAX_TERM: usize = 64;
/// Longest keyword read, in characters, before it is split.
pub const MAX_KEYWORD: usize = 100;
/// Terms of a keyword that are used; the rest is ignored.
pub const MAX_KEYWORD_TERMS: usize = 8;

/// CJK scripts (Han, Hiragana, Katakana incl. the long vowel mark, Hangul, half-width katakana): runs split into
/// bigrams.
const CJK: &str = r"\x{3005}\x{3006}\x{3040}-\x{30FF}\x{3400}-\x{4DBF}\x{4E00}-\x{9FFF}\x{F900}-\x{FAFF}\x{AC00}-\x{D7AF}\x{1100}-\x{11FF}\x{FF66}-\x{FF9F}";

/// Built once; the patterns are constants, so building cannot fail.
static SEPARATORS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("constant pattern"));
static MARKS_AFTER_ASCII: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([a-z])\p{Mn}+").expect("constant pattern"));
static CJK_RUNS: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!("[{CJK}]+")).expect("constant pattern"));

/// Accented lower-case Latin letters and the letters they fold to (PHP `Tokenizer::foldMap`).
const FOLD_GROUPS: [(&str, &str); 19] = [
    ("a", "àáâãäåāăąǎǟǡǻȁȃȧạảấầẩẫậắằẳẵặ"),
    ("c", "çćĉċč"),
    ("d", "ďđ"),
    ("e", "èéêëēĕėęěȅȇȩẹẻẽếềểễệ"),
    ("g", "ĝğġģǧǵ"),
    ("h", "ĥħȟḥ"),
    ("i", "ìíîïĩīĭįǐȉȋịỉ"),
    ("j", "ĵǰ"),
    ("k", "ķǩ"),
    ("l", "ĺļľŀł"),
    ("n", "ñńņňǹ"),
    ("o", "òóôõöōŏőơǒǫǭȍȏȫȭȯȱọỏốồổỗộớờởỡợ"),
    ("r", "ŕŗřȑȓ"),
    ("s", "śŝşšșṡ"),
    ("t", "ţťŧțṫ"),
    ("u", "ùúûüũūŭůűųưǔǖǘǚǜȕȗụủứừửữự"),
    ("w", "ŵẁẃẅ"),
    ("y", "ýÿŷȳỳỵỷỹ"),
    ("z", "źżžẓ"),
];

/// Single letters that fold to more than one letter or to a letter outside their group.
const FOLD_SPECIAL: [(char, &str); 9] = [
    ('đ', "d"),
    ('ð', "d"),
    ('ø', "o"),
    ('ł', "l"),
    ('ß', "ss"),
    ('æ', "ae"),
    ('œ', "oe"),
    ('þ', "th"),
    ('ı', "i"),
];

/// Half-width katakana and punctuation U+FF61–U+FF9F to their full-width forms (PHP `mb_convert_kana` `K`).
const HALF_WIDTH_KANA: [u32; 63] = [
    0x3002, 0x300C, 0x300D, 0x3001, 0x30FB, 0x30F2, 0x30A1, 0x30A3, 0x30A5, 0x30A7, 0x30A9, 0x30E3, 0x30E5, 0x30E7,
    0x30C3, 0x30FC, 0x30A2, 0x30A4, 0x30A6, 0x30A8, 0x30AA, 0x30AB, 0x30AD, 0x30AF, 0x30B1, 0x30B3, 0x30B5, 0x30B7,
    0x30B9, 0x30BB, 0x30BD, 0x30BF, 0x30C1, 0x30C4, 0x30C6, 0x30C8, 0x30CA, 0x30CB, 0x30CC, 0x30CD, 0x30CE, 0x30CF,
    0x30D2, 0x30D5, 0x30D8, 0x30DB, 0x30DE, 0x30DF, 0x30E0, 0x30E1, 0x30E2, 0x30E4, 0x30E6, 0x30E8, 0x30E9, 0x30EA,
    0x30EB, 0x30EC, 0x30ED, 0x30EF, 0x30F3, 0x309B, 0x309C,
];

/// Half-width voiced sound mark (dakuten).
const HALF_VOICED: char = '\u{FF9E}';
/// Half-width semi-voiced sound mark (handakuten).
const HALF_SEMI_VOICED: char = '\u{FF9F}';

/// Normalises a text: width, kana, case, Latin accents, spaces.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn normalize(text: &str) -> String {
    let widened: String = text
        .chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(u32::from(c) - 0xFEE0).unwrap_or(c),
            '\u{3000}' | '\u{00A0}' => ' ',
            _ => c,
        })
        .collect();
    let lowered = convert_kana(&widened).to_lowercase();
    let mut folded = String::with_capacity(lowered.len());
    for c in lowered.chars() {
        match fold(c) {
            Some(base) => folded.push_str(base),
            None => folded.push(c),
        }
    }
    MARKS_AFTER_ASCII.replace_all(&folded, "$1").into_owned()
}

/// Words of a normalised text, in order, duplicates kept.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn words(text: &str) -> Vec<String> {
    SEPARATORS
        .split(text)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// Terms of a product text (index side), duplicates removed, order kept.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn terms(text: &str) -> Vec<String> {
    tokens(text, true)
}

/// Terms of a keyword (search side): the first 100 characters, at most 8 terms, one-character Latin / digit terms
/// dropped while other terms remain. Empty when the keyword holds no letter or digit.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn query_terms(keyword: &str) -> Vec<String> {
    let cut: String = keyword.chars().take(MAX_KEYWORD).collect();
    let all = tokens(&cut, false);
    let long: Vec<String> = all
        .iter()
        .filter(|term| term.chars().count() > 1 || CJK_RUNS.is_match(term))
        .cloned()
        .collect();
    let mut chosen = if long.is_empty() { all } else { long };
    chosen.truncate(MAX_KEYWORD_TERMS);
    chosen
}

/// Keyword as the search reads it: PHP `trim` (space, tab, line breaks, NUL, vertical tab — not NBSP), then the first
/// 100 characters.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn keyword(raw: &str) -> String {
    raw.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{0B}'])
        .chars()
        .take(MAX_KEYWORD)
        .collect()
}

/// Compact form of a code (SKU): normalised, every separator removed — `ZZ-BYSKU-001` → `zzbysku001`.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn compact(code: &str) -> String {
    words(&normalize(code)).concat().chars().take(MAX_TERM).collect()
}

/// Terms with or without the single characters of CJK runs.
fn tokens(text: &str, index: bool) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for word in words(&normalize(text)) {
        for term in split(&word, index) {
            if seen.insert(term.clone()) {
                out.push(term);
            }
        }
    }
    out
}

/// One word: CJK runs into bigrams (plus each character on the index side), other chunks kept whole, cut to 64.
fn split(word: &str, index: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = 0;
    for run in CJK_RUNS.find_iter(word) {
        if run.start() > last {
            out.push(word[last..run.start()].chars().take(MAX_TERM).collect());
        }
        let chars: Vec<char> = run.as_str().chars().collect();
        if let [single] = chars.as_slice() {
            out.push(single.to_string());
        } else {
            out.extend(chars.windows(2).map(|pair| pair.iter().collect::<String>()));
            if index {
                out.extend(chars.iter().map(char::to_string));
            }
        }
        last = run.end();
    }
    if last < word.len() {
        out.push(word[last..].chars().take(MAX_TERM).collect());
    }
    out
}

/// Base letter(s) of an accented lower-case Latin letter.
fn fold(c: char) -> Option<&'static str> {
    if let Some((_, base)) = FOLD_SPECIAL.iter().find(|(letter, _)| *letter == c) {
        return Some(base);
    }
    FOLD_GROUPS
        .iter()
        .find(|(_, letters)| letters.contains(c))
        .map(|(base, _)| *base)
}

/// PHP `mb_convert_kana($text, 'KVC')`: half-width katakana to full-width (a following half-width voiced mark joined
/// when the kana takes one), then hiragana to katakana.
fn convert_kana(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let Some(full) = half_width_kana(c) else {
            out.push(hiragana_to_katakana(c));
            continue;
        };
        let joined = chars.peek().and_then(|next| voiced(full, *next));
        match joined {
            Some(voiced) => {
                chars.next();
                out.push(voiced);
            }
            None => out.push(full),
        }
    }
    out
}

/// Full-width form of a half-width katakana or punctuation character.
fn half_width_kana(c: char) -> Option<char> {
    let index = u32::from(c).checked_sub(0xFF61)?;
    let code = HALF_WIDTH_KANA.get(usize::try_from(index).ok()?)?;
    char::from_u32(*code)
}

/// The voiced form of full-width katakana `kana` followed by half-width mark `mark`, when it has one.
fn voiced(kana: char, mark: char) -> Option<char> {
    let code = u32::from(kana);
    let offset = match mark {
        HALF_VOICED if code == 0x30A6 => return Some('\u{30F4}'),
        HALF_VOICED if (0x30AB..=0x30C2).contains(&code) && code % 2 == 1 => 1,
        HALF_VOICED if (0x30C4..=0x30C8).contains(&code) && code % 2 == 0 => 1,
        HALF_VOICED if (0x30CF..=0x30DB).contains(&code) && (code - 0x30CF) % 3 == 0 => 1,
        HALF_SEMI_VOICED if (0x30CF..=0x30DB).contains(&code) && (code - 0x30CF) % 3 == 0 => 2,
        _ => return None,
    };
    char::from_u32(code + offset)
}

/// Katakana form of a hiragana letter (and of the hiragana iteration marks); other characters unchanged.
fn hiragana_to_katakana(c: char) -> char {
    match c {
        '\u{3041}'..='\u{3096}' | '\u{309D}' | '\u{309E}' => char::from_u32(u32::from(c) + 0x60).unwrap_or(c),
        _ => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_text_folds_to_plain_latin() {
        assert_eq!(normalize("ĐIỆN THOẠI di động"), "dien thoai di dong");
        assert_eq!(query_terms("Áo sơ mi nữ"), ["ao", "so", "mi", "nu"]);
    }

    #[test]
    fn half_width_katakana_and_hiragana_meet() {
        assert_eq!(normalize("ｶﾞｷﾞ"), "ガギ");
        assert_eq!(normalize("ﾊﾟﾝ"), "パン");
        assert_eq!(normalize("ひらがな"), "ヒラガナ");
    }

    #[test]
    fn cjk_runs_become_bigrams_and_single_characters_on_the_index_side() {
        assert_eq!(terms("東京都"), ["東京", "京都", "東", "京", "都"]);
        assert_eq!(query_terms("東京都"), ["東京", "京都"]);
    }

    #[test]
    fn one_letter_terms_are_dropped_while_others_remain() {
        assert_eq!(query_terms("a shirt"), ["shirt"]);
        assert_eq!(query_terms("a b"), ["a", "b"]);
        assert!(query_terms("%_%").is_empty());
    }

    #[test]
    fn codes_compact_without_separators() {
        assert_eq!(compact("ZZ-BYSKU-001"), "zzbysku001");
        assert_eq!(keyword("  shirt \u{00A0}"), "shirt \u{00A0}");
    }
}
