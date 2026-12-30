//! Plain text as it is stored (US-CMP-text-stored-as-typed, S-Cart PHP `gp247_text_plain`): never
//! HTML-encoded on write; only characters that never belong in stored text are dropped.
// @aidlc-unit admin-shell
// @aidlc-story US-CMP-text-stored-as-typed
// @aidlc-story US-UI-003

/// `raw` without control characters (tab, line feed and carriage return stay) and without white space
/// (Unicode spaces, NBSP, BOM) at both ends. Markup is kept: output is escaped where it is shown.
///
/// AI-DLC: unit admin-shell · story US-CMP-text-stored-as-typed
pub fn plain_text(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r') || !c.is_control())
        .collect();
    kept.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_kept_and_only_control_characters_and_outer_spaces_go() {
        assert_eq!(plain_text("  <b>R&D</b> \"x\"\u{a0}"), "<b>R&D</b> \"x\"");
        assert_eq!(plain_text("a\u{0}b\u{7f}c\u{85}d"), "abcd");
        assert_eq!(plain_text("\u{feff}line 1\nline\t2\r\n"), "line 1\nline\t2");
        assert_eq!(plain_text(" \u{3000} "), "");
    }
}
