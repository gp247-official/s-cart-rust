//! Template package versions: `MAJOR.MINOR[.PATCH]`, compared number by number.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-template-package-format

use std::cmp::Ordering;
use std::fmt;

use serde::{Deserialize, Serialize};

/// A package version as written in `gp247.json` (`1.2` or `1.2.3`).
///
/// Two versions that differ only by a missing `.0` patch compare equal, so `1.2` and `1.2.0` count as the
/// same installed version.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TemplateVersion {
    parts: [u32; 3],
    text: String,
}

impl TemplateVersion {
    /// Parses `MAJOR.MINOR[.PATCH]` with decimal numbers only.
    ///
    /// Errors: `None` for anything else (empty parts, signs, letters, more than three parts).
    pub fn parse(text: &str) -> Option<Self> {
        let pieces: Vec<&str> = text.split('.').collect();
        if !(2..=3).contains(&pieces.len()) {
            return None;
        }
        let mut parts = [0u32; 3];
        for (slot, piece) in parts.iter_mut().zip(&pieces) {
            if piece.is_empty() || piece.len() > 9 || !piece.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            *slot = piece.parse().ok()?;
        }
        Some(Self {
            parts,
            text: text.to_string(),
        })
    }

    /// The version as written, used as the directory name of the installed copy.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The major number.
    pub fn major(&self) -> u32 {
        self.parts[0]
    }
}

impl TryFrom<String> for TemplateVersion {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or_else(|| format!("`{text}` is not a template version"))
    }
}

impl From<TemplateVersion> for String {
    fn from(version: TemplateVersion) -> Self {
        version.text
    }
}

impl PartialEq for TemplateVersion {
    fn eq(&self, other: &Self) -> bool {
        self.parts == other.parts
    }
}

impl Ord for TemplateVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts.cmp(&other.parts)
    }
}

impl PartialOrd for TemplateVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for TemplateVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> TemplateVersion {
        TemplateVersion::parse(text).expect(text)
    }

    #[test]
    fn parses_two_and_three_part_versions() {
        assert_eq!(v("1.0").as_str(), "1.0");
        assert_eq!(v("2.10.3").major(), 2);
    }

    #[test]
    fn rejects_malformed_versions() {
        for bad in [
            "",
            "1",
            "1.",
            ".1",
            "1.2.3.4",
            "v1.0",
            "1.-2",
            "1.a",
            "1..2",
            "1.2 ",
            "9999999999.0",
        ] {
            assert!(TemplateVersion::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn compares_number_by_number() {
        assert!(v("1.10") > v("1.9"));
        assert!(v("2.0") > v("1.99.99"));
        assert_eq!(v("1.2"), v("1.2.0"));
        assert!(v("1.2.1") > v("1.2"));
    }
}
