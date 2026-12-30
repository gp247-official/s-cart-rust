//! Language code used for translations and multilingual rows.
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-db-backed-translation
// @aidlc-story US-CMP-language-fallback-en

use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::DomainError;

/// Normalized language code such as `en`, `vi`, `ja` or `zh-cn` (lowercase, `-` before the region).
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Locale(String);

impl Locale {
    /// Code of the fallback language (US-CMP-language-fallback-en).
    pub const FALLBACK: &'static str = "en";

    /// Normal form of a language code: trimmed, lowercase, `_` written as `-` (`pt_BR` → `pt-br`).
    ///
    /// Stored rows and requested locales both go through this, so they always compare equal.
    pub fn normalize(value: &str) -> String {
        value.trim().to_ascii_lowercase().replace('_', "-")
    }

    /// Parses a language code into its [normal form](Self::normalize).
    ///
    /// Accepts 2–3 letters, optionally followed by `-` or `_` and 2–8 letters/digits.
    /// Errors: [`DomainError::InvalidValue`] otherwise.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let code = Self::normalize(value);
        let (lang, region) = match code.split_once('-') {
            Some((l, r)) => (l, Some(r)),
            None => (code.as_str(), None),
        };
        let lang_ok = (2..=3).contains(&lang.len()) && lang.chars().all(|c| c.is_ascii_lowercase());
        let region_ok =
            region.is_none_or(|r| (2..=8).contains(&r.len()) && r.chars().all(|c| c.is_ascii_alphanumeric()));
        if !lang_ok || !region_ok {
            return Err(DomainError::invalid(
                "locale",
                "expected a language code like en, vi or zh-cn",
            ));
        }
        Ok(Self(code))
    }

    /// The fallback language (`en`).
    pub fn fallback() -> Self {
        Self(Self::FALLBACK.to_string())
    }

    /// True for the fallback language.
    pub fn is_fallback(&self) -> bool {
        self.0 == Self::FALLBACK
    }

    /// Code text, as stored in `lang` / `location` columns.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Locale {
    /// Writes the code.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Locale {
    type Error = DomainError;

    /// Validates an owned string.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<Locale> for String {
    /// Returns the code text.
    fn from(value: Locale) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_case_and_keeps_regions() {
        assert_eq!(Locale::parse("EN").unwrap().as_str(), "en");
        assert_eq!(Locale::parse("zh-CN").unwrap().as_str(), "zh-cn");
        assert_eq!(Locale::parse("pt_BR").unwrap().as_str(), "pt-br");
        assert_eq!(Locale::normalize(" PT_br "), "pt-br");
        assert_eq!(Locale::parse(" ja ").unwrap().as_str(), "ja");
    }

    #[test]
    fn rejects_codes_that_are_not_languages() {
        for bad in ["", "e", "english", "en-", "en-a", "e1", "../x", "en-toolongregion"] {
            assert!(Locale::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn fallback_is_english_and_serializes_as_text() {
        assert!(Locale::fallback().is_fallback());
        assert!(!Locale::parse("vi").unwrap().is_fallback());
        assert_eq!(serde_json::to_string(&Locale::fallback()).unwrap(), "\"en\"");
        assert_eq!(serde_json::from_str::<Locale>("\"VI\"").unwrap().as_str(), "vi");
        assert_eq!(Locale::fallback().to_string(), String::from(Locale::fallback()));
    }
}
