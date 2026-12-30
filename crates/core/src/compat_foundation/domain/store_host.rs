//! Host → store resolution rules (ADR-compat-foundation-store-resolution-by-host).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-003
// @aidlc-adr ADR-compat-foundation-store-resolution-by-host

use std::collections::{BTreeMap, HashMap};

use crate::kernel::StoreId;

/// A store and the domain it answers on.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreDomain {
    /// Store that owns the domain.
    pub store_id: StoreId,
    /// Domain as saved by the operator (normalized with [`normalize_host`] before comparing).
    pub domain: String,
}

/// Normalizes a host or a saved domain: lowercase, no scheme, path, port or trailing dot.
///
/// Returns `None` for empty values or characters that cannot appear in a host name, so a malformed
/// header never matches a store.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
pub fn normalize_host(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = value.split_once("://").map_or(value, |(_, rest)| rest);
    let value = value.split(['/', '?', '#']).next().unwrap_or_default();
    let host = if let Some(inner) = value.strip_prefix('[') {
        // WHY: IPv6 literals carry colons, so the port can only be split after the closing bracket.
        inner.split_once(']').map(|(h, _)| h)?
    } else {
        value.rsplit_once(':').map_or(value, |(h, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) {
                h
            } else {
                value
            }
        })
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let valid = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    valid.then_some(host)
}

/// A domain saved by more than one open store; it answers for none of them until an operator fixes it.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateDomain {
    /// Normalized host.
    pub host: String,
    /// Stores claiming it.
    pub stores: Vec<StoreId>,
}

/// Normalized host → store table, built once per load so a request costs one hash lookup.
///
/// AI-DLC: unit compat-foundation · story US-CMP-003
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct HostMap {
    hosts: HashMap<String, StoreId>,
}

impl HostMap {
    /// Builds the table; a host saved by several stores is left out and returned as a [`DuplicateDomain`],
    /// and a saved domain that is not a valid host is ignored.
    pub fn build(stores: impl IntoIterator<Item = StoreDomain>) -> (Self, Vec<DuplicateDomain>) {
        let mut claims: BTreeMap<String, Vec<StoreId>> = BTreeMap::new();
        for store in stores {
            if let Some(host) = normalize_host(&store.domain) {
                claims.entry(host).or_default().push(store.store_id);
            }
        }
        let mut hosts = HashMap::with_capacity(claims.len());
        let mut duplicates = Vec::new();
        for (host, mut owners) in claims {
            if owners.len() == 1 {
                hosts.insert(host, owners.remove(0));
            } else {
                duplicates.push(DuplicateDomain { host, stores: owners });
            }
        }
        (Self { hosts }, duplicates)
    }

    /// Number of hosts that resolve to a store.
    pub fn len(&self) -> usize {
        self.hosts.len()
    }

    /// True when no store declares a usable domain.
    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    /// Picks the store for a request host.
    ///
    /// The host of `APP_URL` (`root_host`) always belongs to the root store, even if another store saved it;
    /// otherwise the store that saved the host wins; any other host gets `None` and must be refused.
    ///
    /// AI-DLC: unit compat-foundation · story US-CMP-003
    pub fn resolve(&self, host: &str, root_host: Option<&str>) -> Option<StoreId> {
        let host = normalize_host(host)?;
        if root_host.and_then(normalize_host).as_deref() == Some(host.as_str()) {
            return Some(StoreId::root());
        }
        self.hosts.get(&host).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(id: &str, domain: &str) -> StoreDomain {
        StoreDomain {
            store_id: StoreId::parse(id).unwrap(),
            domain: domain.into(),
        }
    }

    #[test]
    fn normalizes_hosts_and_saved_domains_alike() {
        for (raw, expected) in [
            ("Shop.Example.COM", "shop.example.com"),
            ("shop.example.com:8443", "shop.example.com"),
            ("https://shop.example.com/", "shop.example.com"),
            ("http://shop.example.com/path?q=1", "shop.example.com"),
            ("shop.example.com.", "shop.example.com"),
            ("[::1]:8000", "::1"),
            ("127.0.0.1:8000", "127.0.0.1"),
        ] {
            assert_eq!(normalize_host(raw).as_deref(), Some(expected), "{raw}");
        }
        for bad in ["", "   ", "evil.test<script>", "a b.test", "[::1"] {
            assert_eq!(normalize_host(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_saved_domain_resolves_to_its_store() {
        let (map, duplicates) = HostMap::build([
            store("1", "s-cart.local"),
            store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "https://vendor.example.com/"),
            store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W", "not a host"),
        ]);
        assert!(duplicates.is_empty());
        assert_eq!(map.len(), 2, "an invalid saved domain is ignored");
        assert_eq!(
            map.resolve("VENDOR.example.com:443", Some("http://localhost"))
                .unwrap()
                .as_str(),
            "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V"
        );
        assert_eq!(map.resolve("s-cart.local", None), Some(StoreId::root()));
    }

    #[test]
    fn the_app_url_host_stays_with_the_root_store_even_if_another_store_saved_it() {
        let (map, _) = HostMap::build([store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "localhost")]);
        assert_eq!(
            map.resolve("localhost:8000", Some("http://localhost:8000")),
            Some(StoreId::root())
        );
    }

    #[test]
    fn a_domain_saved_by_two_stores_answers_for_neither() {
        let (map, duplicates) = HostMap::build([
            store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "shop.example.com"),
            store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W", "SHOP.example.com."),
        ]);
        assert_eq!(map.resolve("shop.example.com", None), None);
        assert!(map.is_empty());
        assert_eq!(duplicates.len(), 1);
        assert_eq!(duplicates[0].host, "shop.example.com");
        assert_eq!(duplicates[0].stores.len(), 2);
    }

    #[test]
    fn the_root_store_answers_on_the_app_url_host_only() {
        let (map, _) = HostMap::build([store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "vendor.example.com")]);
        assert_eq!(
            map.resolve("localhost", Some("http://localhost:8000")),
            Some(StoreId::root())
        );
        assert_eq!(map.resolve("evil.test", Some("http://localhost:8000")), None);
        assert_eq!(map.resolve("evil.test", None), None);
        assert_eq!(map.resolve("", Some("")), None);
    }
}
