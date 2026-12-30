//! Alias exclusion patterns of the sitemap (`seo.sitemap_exclude_aliases`, one per line): shell-style globs as PHP
//! `fnmatch` without flags — `*` matches any text including `/`, `?` one character, `[...]` / `[!...]` a class, `\`
//! escapes; case-sensitive. A pattern becomes an anchored PostgreSQL regular expression so the database excludes the
//! rows when counting and listing alike.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-sitemap-build

/// The patterns of the setting: one per line, trimmed, blank lines dropped.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn patterns(setting: &str) -> Vec<String> {
    setting
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `text` matches the glob `pattern`.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    match_from(&pattern, &text)
}

/// Whether `alias` matches one of `patterns`.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn is_excluded(alias: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pattern| matches(pattern, alias))
}

/// The pattern as an anchored POSIX regular expression for PostgreSQL's `~` operator; `None` for a pattern that
/// matches nothing (an unclosed `[`, as PHP `fnmatch`), which then excludes nothing.
///
/// AI-DLC: unit seo · story US-SEO-004
pub fn to_regex(pattern: &str) -> Option<String> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::from("^");
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '\\' if index + 1 < chars.len() => {
                index += 1;
                push_literal(&mut out, chars[index]);
            }
            '[' => {
                // WHY: an unclosed class matches nothing (PHP fnmatch), so the pattern has no expression.
                let end = class_end(&chars, index)?;
                out.push('[');
                let mut inner = index + 1;
                if chars.get(inner) == Some(&'!') {
                    out.push('^');
                    inner += 1;
                }
                // WHY: a descending range (`[z-a]`) matches nothing in `fnmatch` but is an error for PostgreSQL,
                // which would fail the whole sitemap query; such a pattern has no expression.
                if has_descending_range(&chars[inner..end]) {
                    return None;
                }
                for c in &chars[inner..end] {
                    if *c == '\\' || *c == '[' {
                        out.push('\\');
                    }
                    out.push(*c);
                }
                out.push(']');
                index = end;
            }
            c => push_literal(&mut out, c),
        }
        index += 1;
    }
    out.push('$');
    Some(out)
}

/// Whether the inside of a character class holds a range whose end sorts before its start.
fn has_descending_range(class: &[char]) -> bool {
    class.windows(3).any(|window| window[1] == '-' && window[0] > window[2])
}

/// A `LIKE` pattern matching values that contain `search` as typed (`%`, `_` and `\` escaped with `\`).
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn like_contains(search: &str) -> String {
    let mut out = String::with_capacity(search.len() + 2);
    out.push('%');
    for c in search.trim().chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// Appends `c` to a regular expression, escaped when it has a meaning there.
fn push_literal(out: &mut String, c: char) {
    if ".^$|()[]{}*+?\\".contains(c) {
        out.push('\\');
    }
    out.push(c);
}

/// Index of the `]` closing the class opened at `start`, if any (a `]` right after `[` or `[!` is literal).
fn class_end(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start + 1;
    if chars.get(index) == Some(&'!') {
        index += 1;
    }
    if chars.get(index) == Some(&']') {
        index += 1;
    }
    chars[index.min(chars.len())..]
        .iter()
        .position(|c| *c == ']')
        .map(|offset| index + offset)
}

/// Recursive-free glob matcher with backtracking on the last `*`.
fn match_from(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if let Some(next_p) = step(pattern, p, text[t]) {
            p = next_p;
            t += 1;
        } else if pattern.get(p) == Some(&'*') {
            star = Some((p, t));
            p += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p.min(pattern.len())..].iter().all(|c| *c == '*')
}

/// When the pattern element at `p` (not `*`) matches `c`: the next pattern index.
fn step(pattern: &[char], p: usize, c: char) -> Option<usize> {
    match pattern.get(p)? {
        '*' => None,
        '?' => Some(p + 1),
        '\\' if p + 1 < pattern.len() => (pattern[p + 1] == c).then_some(p + 2),
        '[' => match class_end(pattern, p) {
            Some(end) => {
                let mut inner = p + 1;
                let negated = pattern.get(inner) == Some(&'!');
                if negated {
                    inner += 1;
                }
                let set = &pattern[inner..end];
                let mut hit = false;
                let mut i = 0;
                while i < set.len() {
                    if i + 2 < set.len() && set[i + 1] == '-' {
                        hit |= set[i] <= c && c <= set[i + 2];
                        i += 3;
                    } else {
                        hit |= set[i] == c;
                        i += 1;
                    }
                }
                (hit != negated).then_some(end + 1)
            }
            None => None,
        },
        literal => (*literal == c).then_some(p + 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_match_like_fnmatch_without_flags() {
        assert!(matches("zz-cat-*", "zz-cat-shoes"));
        assert!(matches("*", "a/b"));
        assert!(matches("a?c", "abc"));
        assert!(!matches("a?c", "ac"));
        assert!(matches("[ab]x", "bx"));
        assert!(!matches("[!ab]x", "ax"));
        assert!(matches("[a-c]1", "b1"));
        assert!(matches(r"a\*", "a*"));
        assert!(!matches(r"a\*", "ab"));
        assert!(!matches("Abc", "abc"));
        assert!(matches("*-sale-*", "x-sale-y-sale-z"));
        assert!(matches("exact-alias", "exact-alias"));
        assert!(!matches("exact-alias", "exact-alias-2"));
    }

    #[test]
    fn search_text_is_escaped_for_like() {
        assert_eq!(like_contains(" 50%_off "), "%50\\%\\_off%");
        assert_eq!(like_contains("a\\b"), "%a\\\\b%");
        assert_eq!(like_contains(""), "%%");
    }

    #[test]
    fn settings_are_split_per_line() {
        assert_eq!(patterns(" a* \n\n b \r\n"), ["a*", "b"]);
    }

    #[test]
    fn a_descending_range_has_no_expression() {
        assert_eq!(to_regex("[z-a]*"), None);
        assert_eq!(to_regex("[a-z]*"), Some("^[a-z].*$".to_string()));
        assert_eq!(to_regex("[-a]"), Some("^[-a]$".to_string()));
    }

    #[test]
    fn patterns_become_anchored_regular_expressions() {
        assert_eq!(to_regex("zz-cat-*").as_deref(), Some("^zz-cat-.*$"));
        assert_eq!(to_regex("a.b?").as_deref(), Some("^a\\.b.$"));
        assert_eq!(to_regex("[!ab]x").as_deref(), Some("^[^ab]x$"));
        assert_eq!(to_regex(r"a\*(b)").as_deref(), Some("^a\\*\\(b\\)$"));
        assert_eq!(to_regex("[oops"), None);
        assert!(!matches("[oops", "[oops"));
    }
}
