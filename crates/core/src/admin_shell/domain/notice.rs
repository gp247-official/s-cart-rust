//! Notices for administrators (`gp247_admin_notice`, S-Cart PHP `gp247_notice_add`): what a row says, stored as a
//! translation key with its values so that everybody reads it in their own language, and how long rows are kept.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use std::fmt;

/// `status` of a notice nobody read yet.
pub const UNREAD: i32 = 0;
/// `status` of a read notice.
pub const READ: i32 = 1;
/// Longest record id a row holds.
pub const MAX_ID: usize = 36;
/// Longest value kept in a notice.
const MAX_VALUE: usize = 500;
/// Days a read notice is kept when the site says nothing.
pub const DEFAULT_READ_KEEP_DAYS: u32 = 90;
/// Days an unread notice is kept when the site says nothing.
pub const DEFAULT_KEEP_DAYS: u32 = 365;
/// Fewest days any notice is kept.
pub const MIN_KEEP_DAYS: u32 = 7;
/// Value shown when its text has no translation.
pub const FALLBACK: &str = "detail";

/// Separates the key and each value in a stored text.
const PART: &str = "::";
/// Separates the name of a value from the value.
const NAME: &str = "__";

/// What a notice says: a translation key and the values of its placeholders.
///
/// Stored as S-Cart PHP does: `admin.notice.gp247_new_admin_add::name__Ana`.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeText {
    key: String,
    values: Vec<(String, String)>,
}

impl NoticeText {
    /// The text `key` without any value.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            values: Vec::new(),
        }
    }

    /// The same text with `value` for the placeholder `name` (letters, digits and single underscores).
    #[must_use]
    pub fn with(mut self, name: &str, value: &str) -> Self {
        self.values.push((name.to_string(), stored(value)));
        self
    }

    /// The text of a stored row. A part without a name belongs to the value before it.
    pub fn parse(content: &str) -> Self {
        let mut parts = content.split(PART);
        let mut text = Self::new(parts.next().unwrap_or_default());
        for part in parts {
            match part.split_once(NAME).filter(|(name, _)| is_name(name)) {
                Some((name, value)) => text.values.push((name.to_string(), value.to_string())),
                None => {
                    if let Some((_, value)) = text.values.last_mut() {
                        value.push_str(PART);
                        value.push_str(part);
                    }
                }
            }
        }
        text
    }

    /// Translation key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The values, as the translation service takes them.
    pub fn values(&self) -> Vec<(&str, &str)> {
        self.values
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect()
    }

    /// What to show, given the `translated` text: the translation, else the English explanation the notice carries.
    pub fn shown(&self, translated: String) -> String {
        let fallback = self.values.iter().find(|(name, _)| name == FALLBACK);
        match fallback {
            Some((_, detail)) if translated == self.key => detail.clone(),
            _ => translated,
        }
    }
}

impl fmt::Display for NoticeText {
    /// The text as a row stores it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.key)?;
        for (name, value) in &self.values {
            write!(f, "{PART}{name}{NAME}{value}")?;
        }
        Ok(())
    }
}

/// Whether `name` can name a value.
fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Whether `c` is invisible or turns the direction of the text around it.
const fn misleads(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

/// `value` as a row can hold it: one line of limited length that reads as it is and cannot be taken for another value.
fn stored(value: &str) -> String {
    let line: String = value
        .chars()
        .filter(|c| !misleads(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_VALUE)
        .collect();
    let mut line = line.trim().trim_end_matches(':').to_string();
    if line.contains(PART) {
        // WHY until none is left: replacing `____` once leaves a pair behind.
        while line.contains(NAME) {
            line = line.replace(NAME, "_");
        }
    }
    line
}

/// `text` in small letters without its placeholders (`New order :id` → `new order `), to search it.
pub fn searchable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(':') {
        out.push_str(before);
        let name = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        if name == 0 {
            out.push(':');
        }
        rest = &after[name..];
    }
    out.push_str(rest);
    out.to_lowercase()
}

/// The part of `id` a row can hold.
pub fn record_id(id: &str) -> String {
    id.chars().take(MAX_ID).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_stored_as_the_php_edition_does() {
        let text = NoticeText::new("admin.notice.gp247_new_admin_add").with("name", "Ana Lee");
        assert_eq!(text.to_string(), "admin.notice.gp247_new_admin_add::name__Ana Lee");
        assert_eq!(NoticeText::parse(&text.to_string()), text);
        assert_eq!(NoticeText::parse("plain").to_string(), "plain");
        assert_eq!(NoticeText::parse(""), NoticeText::new(""));
    }

    #[test]
    fn a_value_never_passes_for_another_one() {
        for value in [
            "::1",
            "a::name__x",
            "a::name___x",
            "a::name_____x",
            "snake__case",
            "ends:",
            "",
            "a:::b__c",
            "line\nbreak",
        ] {
            let text = NoticeText::new("k").with("ip", value).with("name", "Ana");
            let read = NoticeText::parse(&text.to_string());
            assert_eq!(read, text, "{value}");
            assert_eq!(read.values().len(), 2, "{value}");
            assert_eq!(read.values()[1], ("name", "Ana"), "{value}");
        }
        assert_eq!(
            NoticeText::new("k").with("name", "ad\u{202e}nim\u{200b}").values()[0].1,
            "adnim"
        );
        let long = NoticeText::new("k").with("name", &"é".repeat(900));
        assert_eq!(long.values()[0].1.chars().count(), 500);
    }

    #[test]
    fn a_text_without_translation_shows_its_explanation() {
        let text = NoticeText::new("admin.alerts.boiler").with(FALLBACK, "the boiler leaks");
        assert_eq!(text.shown("admin.alerts.boiler".into()), "the boiler leaks");
        assert_eq!(text.shown("Le chauffe-eau fuit".into()), "Le chauffe-eau fuit");
        assert_eq!(NoticeText::new("k").shown("k".into()), "k");
    }

    #[test]
    fn a_text_is_searched_without_its_placeholders() {
        assert_eq!(searchable("New order :id"), "new order ");
        assert_eq!(searchable("Tài khoản :name: mới, lúc 10:"), "tài khoản : mới, lúc 10:");
        assert_eq!(searchable("ĐƠN"), "đơn");
    }

    #[test]
    fn a_long_record_id_is_cut_to_the_column() {
        assert_eq!(record_id("OD-1"), "OD-1");
        assert_eq!(record_id(&"x".repeat(60)).len(), 36);
    }
}
