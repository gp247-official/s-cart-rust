//! Who published a package. The marketplace signs with several keys (one in use, one in reserve, some retired), so
//! a package is tied to its publisher, not to one key: an update signed with the reserve key replaces a version
//! signed with the main one. Every key an administrator adds is a publisher of its own. Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity

/// Publisher of a package, from the id of its signing key.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Publisher<'a> {
    /// The GP247 marketplace, whichever of its keys signed.
    Marketplace,
    /// The holder of a key an administrator added.
    Key(&'a str),
}

/// Ids of the marketplace's keys: those trusted now and those retired (which verify nothing, but still say who
/// published what is installed).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketplaceKeyIds {
    current: Vec<String>,
    retired: Vec<String>,
}

impl MarketplaceKeyIds {
    /// Ids of the `current` and `retired` keys.
    pub fn new(current: Vec<String>, retired: Vec<String>) -> Self {
        Self { current, retired }
    }

    /// Whether `id` is a key the marketplace signs with now.
    pub fn is_current(&self, id: &str) -> bool {
        self.current.iter().any(|known| known == id)
    }

    /// Whether `id` is a key the marketplace no longer signs with.
    pub fn is_retired(&self, id: &str) -> bool {
        self.retired.iter().any(|known| known == id)
    }

    /// The publisher behind key `id`.
    pub fn publisher_of<'a>(&self, id: &'a str) -> Publisher<'a> {
        if self.is_current(id) || self.is_retired(id) {
            Publisher::Marketplace
        } else {
            Publisher::Key(id)
        }
    }

    /// Whether a version signed with `new` may replace one signed with `running`.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
    pub fn same_publisher(&self, running: &str, new: &str) -> bool {
        self.publisher_of(running) == self.publisher_of(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> MarketplaceKeyIds {
        MarketplaceKeyIds::new(vec!["main".into(), "reserve".into()], vec!["leaked".into()])
    }

    #[test]
    fn every_marketplace_key_is_one_publisher_even_a_retired_one() {
        let ids = ids();
        assert!(ids.same_publisher("main", "reserve") && ids.same_publisher("reserve", "main"));
        assert!(ids.same_publisher("leaked", "reserve"));
        assert_eq!(ids.publisher_of("leaked"), Publisher::Marketplace);
        assert!(ids.is_retired("leaked") && !ids.is_current("leaked"));
    }

    #[test]
    fn keys_added_by_an_administrator_are_publishers_of_their_own() {
        let ids = ids();
        assert!(ids.same_publisher("dev-a", "dev-a"));
        assert!(!ids.same_publisher("dev-a", "dev-b"));
        assert!(!ids.same_publisher("main", "dev-a") && !ids.same_publisher("dev-a", "main"));
    }
}
