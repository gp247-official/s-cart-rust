//! Extension versions: `MAJOR.MINOR[.PATCH]`, compared by number so `1.2` equals `1.2.0` (PHP
//! `extension-update-flow`); and the number of this build, which may be a beta.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer
// @aidlc-adr ADR-installer-deploy-release-versioning

use std::cmp::Ordering;
use std::fmt;

/// Longest accepted version text.
const MAX_LEN: usize = 32;

/// A parsed version; keeps the text it was written with (directory names use it).
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Eq)]
pub struct Version {
    parts: [u32; 3],
    text: String,
}

impl Version {
    /// Parses `MAJOR.MINOR` or `MAJOR.MINOR.PATCH` (digits only, no sign, no leading `+`, at most 32 characters).
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() || text.len() > MAX_LEN {
            return None;
        }
        let mut parts = [0u32; 3];
        let mut count = 0;
        for segment in text.split('.') {
            if count == 3 || segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[count] = segment.parse().ok()?;
            count += 1;
        }
        (count >= 2).then(|| Self {
            parts,
            text: text.to_string(),
        })
    }

    /// The text as written (`1.2`).
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// `[major, minor, patch]` (`patch` is 0 when omitted).
    pub fn parts(&self) -> [u32; 3] {
        self.parts
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.parts == other.parts
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.parts.cmp(&other.parts)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Number of this build as people read it (`1.0.0-beta.1`).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub const BUILD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// The number `text` of a build without its beta part: a beta runs the extensions made for the version it leads to, and the
/// marketplace only knows numbers without one. `None` unless `text` is `MAJOR.MINOR.PATCH`, alone or with `-beta.N` (N from 1).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn release_line(text: &str) -> Option<Version> {
    let number = match text.split_once('-') {
        None => text,
        Some((number, beta)) => {
            let count = beta.strip_prefix("beta.")?;
            let plain = count.bytes().all(|b| b.is_ascii_digit()) && !count.starts_with('0');
            if !plain || count.parse::<u32>().is_err() {
                return None;
            }
            number
        }
    };
    Version::parse(number).filter(|version| version.text.split('.').count() == 3)
}

/// The core extensions are checked against and the marketplace is asked for: the release line of this build.
///
/// # Panics
///
/// When the build has a number [`release_line`] does not know; a test keeps such a build from being made.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn running_core() -> Version {
    release_line(BUILD_VERSION).expect("the number of the build is X.Y.Z or X.Y.Z-beta.N")
}

/// Whether `core` (`MAJOR.MINOR[.PATCH]`) satisfies one entry of `requireCore`: `"1.2"` matches the 1.2 line,
/// `"1"` / `"1.x"` / `"1.*"` match every 1.x. An empty list is always satisfied (PHP `versionInRanges`).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-manifest-contract
pub fn core_in_ranges(ranges: &[String], core: &Version) -> bool {
    if ranges.is_empty() {
        return true;
    }
    let [major, minor, _] = core.parts();
    ranges.iter().any(|range| {
        let range = range.trim();
        let mut segments = range.split('.');
        let wanted_major = segments.next().and_then(|s| s.parse::<u32>().ok());
        match (wanted_major, segments.next()) {
            (Some(m), None | Some("x" | "*")) => m == major && segments.next().is_none(),
            (Some(m), Some(n)) => m == major && n.parse::<u32>().is_ok_and(|n| n == minor) && segments.next().is_none(),
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_compare_by_number_and_keep_their_text() {
        assert_eq!(v("1.2"), v("1.2.0"));
        assert!(v("1.10") > v("1.9"));
        assert!(v("2.0") > v("1.99.99"));
        assert_eq!(v("1.2").as_str(), "1.2");
        assert_eq!(v("1.2.3").parts(), [1, 2, 3]);
        assert_eq!(v("1.2.0").to_string(), "1.2.0");
    }

    #[test]
    fn malformed_versions_are_refused() {
        for bad in [
            "",
            "1",
            "1.",
            ".1",
            "1.2.3.4",
            "v1.2",
            "1.-2",
            "1.2a",
            "+1.2",
            "1.99999999999",
            &"1".repeat(40),
        ] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_beta_counts_as_the_version_it_leads_to() {
        for (text, line) in [
            ("1.0.0-beta.1", "1.0.0"),
            ("1.0.0-beta.12", "1.0.0"),
            ("2.3.4-beta.2", "2.3.4"),
            ("1.0.0", "1.0.0"),
        ] {
            assert_eq!(release_line(text).unwrap().as_str(), line, "{text}");
        }
        let beta = release_line("1.0.0-beta.1").unwrap();
        for range in ["1.0", "1.x", "1"] {
            assert!(core_in_ranges(&[range.to_string()], &beta), "{range}");
        }
        assert!(!core_in_ranges(&["1.1".to_string()], &beta));
    }

    #[test]
    fn a_build_has_a_whole_number_or_a_numbered_beta() {
        for bad in [
            "1.0",
            "1.0.0-beta",
            "1.0.0-beta.",
            "1.0.0-beta.0",
            "1.0.0-beta.01",
            "1.0.0-beta.x",
            "1.0.0-beta.1.2",
            "1.0.0-beta.99999999999",
            "1.0.0-rc.1",
            "1.0.0-",
            "",
        ] {
            assert!(release_line(bad).is_none(), "{bad}");
        }
        assert!(
            release_line(BUILD_VERSION).is_some(),
            "{BUILD_VERSION} cannot be released"
        );
        assert!(Version::parse("1.0.0-beta.1").is_none(), "extensions have no betas");
    }

    #[test]
    fn core_ranges_match_a_line_or_a_major() {
        let core = v("1.3.2");
        let r = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(core_in_ranges(&[], &core));
        assert!(core_in_ranges(&r(&["1.3"]), &core));
        assert!(core_in_ranges(&r(&["2.1", "1.x"]), &core));
        assert!(core_in_ranges(&r(&["1"]), &core));
        assert!(core_in_ranges(&r(&["1.*"]), &core));
        assert!(!core_in_ranges(&r(&["1.2"]), &core));
        assert!(!core_in_ranges(&r(&["2.1"]), &core));
        assert!(!core_in_ranges(&r(&["abc", "1.3.x.y"]), &core));
    }
}
