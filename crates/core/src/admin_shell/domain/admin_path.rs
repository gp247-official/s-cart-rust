//! Paths of admin screens relative to the admin prefix, and the patterns that declare which of them exist.
//!
//! Every admin route a crate serves is declared as a pattern (`config`, `config/*`); a request whose path no
//! pattern covers is refused (ADR-admin-shell-admin-authentication, decision 6: fail-closed seam).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-admin-authentication

use std::fmt;

/// Longest accepted admin path or pattern, in bytes.
const MAX_LEN: usize = 191;

/// Path of an admin screen without the admin prefix and without leading or trailing slashes (`""` is the
/// dashboard, `config/general` a screen).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminPath(String);

impl AdminPath {
    /// Normalizes `raw` (`"/config/"` → `config`).
    ///
    /// # Errors
    ///
    /// Returns [`AdminPathError`] for an empty segment (`a//b`), a `.` / `..` segment, a `*`, a character
    /// outside `[A-Za-z0-9_.{}-]` or a path longer than 191 bytes.
    pub fn parse(raw: &str) -> Result<Self, AdminPathError> {
        let trimmed = raw.trim().trim_matches('/');
        check_segments(trimmed, false)?;
        Ok(Self(trimmed.to_string()))
    }

    /// The path as declared, for example `config/general`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AdminPath {
    /// Shows the normalized path.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Pattern of admin paths: an exact path (`config`), or a prefix ending in `/*` that covers every path
/// below it (`config/*` covers `config/general`, not `config` itself).
///
/// A bare `*` is refused: it would declare every admin path and turn the fail-closed check off.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminPathPattern {
    base: String,
    wildcard: bool,
}

impl AdminPathPattern {
    /// Parses `raw` (`"/config/*"` → prefix `config`).
    ///
    /// # Errors
    ///
    /// Returns [`AdminPathError`] for a bare `*`, a `*` anywhere but the last segment, or the problems listed
    /// on [`AdminPath::parse`].
    pub fn parse(raw: &str) -> Result<Self, AdminPathError> {
        let trimmed = raw.trim().trim_matches('/');
        let (base, wildcard) = match trimmed.strip_suffix("/*") {
            Some(base) => (base, true),
            None if trimmed == "*" => return Err(AdminPathError::CatchAll),
            None => (trimmed, false),
        };
        check_segments(base, wildcard)?;
        Ok(Self {
            base: base.to_string(),
            wildcard,
        })
    }

    /// The exact path, or the prefix of a wildcard pattern (`config` for `config/*`).
    pub fn base(&self) -> &str {
        &self.base
    }

    /// Whether the pattern covers the paths below its base rather than the base itself.
    pub const fn is_wildcard(&self) -> bool {
        self.wildcard
    }

    /// Whether `path` is declared by this pattern.
    pub fn covers(&self, path: &AdminPath) -> bool {
        let path = path.as_str();
        if !self.wildcard {
            return path == self.base;
        }
        path.strip_prefix(self.base.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| !rest.is_empty())
    }
}

impl fmt::Display for AdminPathPattern {
    /// Shows the pattern as declared (`config/*`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.wildcard {
            write!(f, "{}/*", self.base)
        } else {
            f.write_str(&self.base)
        }
    }
}

/// Why an admin path or pattern was refused.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdminPathError {
    /// The pattern is `*`, which would declare every admin path.
    #[error("`*` would declare every admin path; declare the screens' own paths")]
    CatchAll,
    /// A segment is empty, `.` or `..`, or holds a character outside `[A-Za-z0-9_.{}-]`.
    #[error("invalid admin path segment `{0}`")]
    InvalidSegment(String),
    /// The path is longer than 191 bytes.
    #[error("admin path is longer than {MAX_LEN} bytes")]
    TooLong,
}

/// Checks every segment of a trimmed path; a wildcard over an empty base would declare everything.
fn check_segments(path: &str, wildcard: bool) -> Result<(), AdminPathError> {
    if path.len() > MAX_LEN {
        return Err(AdminPathError::TooLong);
    }
    if path.is_empty() {
        return if wildcard {
            Err(AdminPathError::CatchAll)
        } else {
            Ok(())
        };
    }
    for segment in path.split('/') {
        let valid_chars = segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '{' | '}'));
        if segment.is_empty() || segment == "." || segment == ".." || !valid_chars {
            return Err(AdminPathError::InvalidSegment(segment.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(raw: &str) -> AdminPath {
        AdminPath::parse(raw).unwrap()
    }

    #[test]
    fn paths_are_normalized_without_slashes() {
        assert_eq!(path("/config/general/").as_str(), "config/general");
        assert_eq!(path("").as_str(), "");
        assert_eq!(path("auth/reset/{token}").as_str(), "auth/reset/{token}");
        assert_eq!(path("config").to_string(), "config");
    }

    #[test]
    fn unsafe_or_malformed_paths_are_refused() {
        for bad in ["a//b", "../config", "config/.", "config/*", "con fig", "config?x=1"] {
            assert!(AdminPath::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(AdminPath::parse(&"a".repeat(192)), Err(AdminPathError::TooLong));
    }

    #[test]
    fn exact_patterns_cover_only_their_path() {
        let pattern = AdminPathPattern::parse("config").unwrap();
        assert!(pattern.covers(&path("config")));
        assert!(!pattern.covers(&path("config/general")));
        assert!(!pattern.covers(&path("configuration")));
        assert_eq!(pattern.to_string(), "config");
    }

    #[test]
    fn wildcard_patterns_cover_paths_below_their_base_only() {
        let pattern = AdminPathPattern::parse("/config/*").unwrap();
        assert!(pattern.covers(&path("config/general")));
        assert!(pattern.covers(&path("config/email/test")));
        assert!(!pattern.covers(&path("config")));
        assert!(!pattern.covers(&path("configuration/x")));
        assert_eq!(pattern.to_string(), "config/*");
    }

    #[test]
    fn catch_all_and_misplaced_wildcards_are_refused() {
        assert_eq!(AdminPathPattern::parse("*"), Err(AdminPathError::CatchAll));
        assert_eq!(AdminPathPattern::parse("/*"), Err(AdminPathError::CatchAll));
        assert_eq!(
            AdminPathPattern::parse(" // "),
            Ok(AdminPathPattern::parse("").unwrap())
        );
        assert!(AdminPathPattern::parse("*/general").is_err());
        assert!(AdminPathPattern::parse("config/*/x").is_err());
    }

    #[test]
    fn the_dashboard_path_is_declared_by_an_empty_exact_pattern() {
        let pattern = AdminPathPattern::parse("").unwrap();
        assert!(pattern.covers(&path("/")));
        assert!(!pattern.covers(&path("config")));
    }
}
