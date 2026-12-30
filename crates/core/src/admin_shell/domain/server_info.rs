//! The "GP247" block of the Server info screen (US-admin-shell-server-info-gp247-versions,
//! ADR-admin-shell-gp247-version-display): which GP247 crates run on this site, at which release number, in a
//! fixed order the owner can compare line by line with the release page.
//!
//! Each GP247 crate declares itself with the version Cargo compiled it at (`CARGO_PKG_VERSION`, the release tag
//! without its `v`); the application's own crate never does, because its number says nothing about fixes.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-server-info-gp247-versions
// @aidlc-adr ADR-admin-shell-gp247-version-display

/// Prefix every GP247 crate name starts with.
const GP247_PREFIX: &str = "gp247-";
/// The platform crates, always listed first and in this order.
pub const PLATFORM_CRATES: [&str; 4] = ["gp247-core", "gp247-front", "gp247-shop", "gp247-mcp"];
/// Longest accepted version, in bytes.
const MAX_VERSION_LEN: usize = 64;

/// A GP247 crate compiled into the site and the release number it was built at.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gp247Package {
    /// Crate name, `gp247-<name>`.
    pub name: String,
    /// Release number as tagged (`1.2.0`, `1.0.0-beta.2`).
    pub version: String,
}

impl Gp247Package {
    /// A crate at a version.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }

    /// Whether the name is a GP247 crate and the version a release number (`<digits>.…`, at most 64 characters
    /// of `0-9 A-Z a-z . + -`).
    pub fn is_valid(&self) -> bool {
        let name_ok = self.name.strip_prefix(GP247_PREFIX).is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        });
        let version_ok = self.version.len() <= MAX_VERSION_LEN
            && self.version.starts_with(|c: char| c.is_ascii_digit())
            && self
                .version
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'));
        name_ok && version_ok
    }
}

/// Position of a crate in the block: the platform crates in their fixed order, then every other one.
fn rank(name: &str) -> usize {
    PLATFORM_CRATES
        .iter()
        .position(|platform| *platform == name)
        .unwrap_or(PLATFORM_CRATES.len())
}

/// Sorts the block: `gp247-core`, `gp247-front`, `gp247-shop`, `gp247-mcp` (those present), then the other GP247
/// crates from A to Z.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
pub fn sort_packages(packages: &mut [Gp247Package]) {
    packages.sort_by(|a, b| rank(&a.name).cmp(&rank(&b.name)).then_with(|| a.name.cmp(&b.name)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(packages: &[Gp247Package]) -> Vec<&str> {
        packages.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn platform_crates_come_first_in_their_fixed_order_then_the_others_alphabetically() {
        let mut packages = vec![
            Gp247Package::new("gp247-zalo-pay", "1.0.0"),
            Gp247Package::new("gp247-mcp", "1.0.0"),
            Gp247Package::new("gp247-core", "1.2.0"),
            Gp247Package::new("gp247-address-vn", "0.3.0"),
            Gp247Package::new("gp247-shop", "1.1.0"),
        ];
        sort_packages(&mut packages);
        assert_eq!(
            names(&packages),
            [
                "gp247-core",
                "gp247-shop",
                "gp247-mcp",
                "gp247-address-vn",
                "gp247-zalo-pay"
            ]
        );
    }

    #[test]
    fn only_gp247_crates_with_a_release_number_are_valid() {
        assert!(Gp247Package::new("gp247-core", "1.2.0").is_valid());
        assert!(Gp247Package::new("gp247-shop", "1.0.0-beta.2+build.7").is_valid());
        for (name, version) in [
            ("s-cart", "1.0.0"),
            ("gp247-", "1.0.0"),
            ("gp247-Core", "1.0.0"),
            ("gp247-core", ""),
            ("gp247-core", "v1.0.0"),
            ("gp247-core", "1.0.0 <b>"),
        ] {
            assert!(!Gp247Package::new(name, version).is_valid(), "{name} {version}");
        }
        assert!(!Gp247Package::new("gp247-core", "1".repeat(65)).is_valid());
    }
}
