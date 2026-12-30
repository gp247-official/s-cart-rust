//! Store identifier, inherited from the PHP decision ADR-compat-foundation-store-id-string-identity.
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-shared-kernel-types
// @aidlc-story US-CMP-store-id-string-binding

use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::DomainError;
use super::prefixed_id::PrefixedId;

/// Identifier of a store: `"1"` (root store), `"0"` (global, shared by every store) or `STO-<ULID>`.
///
/// Always compared and bound as a string, never cast to a number (US-CMP-store-id-string-binding).
///
/// AI-DLC: unit compat-foundation · story US-CMP-store-id-string-binding
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StoreId(String);

impl StoreId {
    /// Text of the root store id.
    pub const ROOT: &'static str = "1";
    /// Text of the global (all stores) id.
    pub const GLOBAL: &'static str = "0";
    /// Prefix of generated store ids.
    pub const PREFIX: &'static str = "STO";

    /// The root store.
    pub fn root() -> Self {
        Self(Self::ROOT.to_string())
    }

    /// The global pseudo-store used for rows shared by every store.
    pub fn global() -> Self {
        Self(Self::GLOBAL.to_string())
    }

    /// Parses and validates a store id.
    ///
    /// Errors: [`DomainError::InvalidValue`] for anything other than `"0"`, `"1"` or `STO-<ULID>`.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        if value == Self::ROOT || value == Self::GLOBAL {
            return Ok(Self(value.to_string()));
        }
        let id = PrefixedId::parse(value).map_err(|_| DomainError::invalid("store_id", "unknown format"))?;
        if id.prefix() != Self::PREFIX {
            return Err(DomainError::invalid("store_id", "prefix must be STO"));
        }
        Ok(Self(value.to_string()))
    }

    /// Wraps a newly generated `STO-` identifier.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the id does not carry the `STO` prefix.
    pub fn from_generated(id: PrefixedId) -> Result<Self, DomainError> {
        Self::parse(id.as_str())
    }

    /// True for the root store.
    pub fn is_root(&self) -> bool {
        self.0 == Self::ROOT
    }

    /// True for the global pseudo-store.
    pub fn is_global(&self) -> bool {
        self.0 == Self::GLOBAL
    }

    /// Identifier text, as stored in `store_id` columns.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StoreId {
    /// Writes the identifier text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for StoreId {
    type Error = DomainError;

    /// Validates an owned string.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<StoreId> for String {
    /// Returns the identifier text.
    fn from(value: StoreId) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::prefixed_id::UlidIdGenerator;

    #[test]
    fn root_and_global_are_the_php_sentinels() {
        assert!(StoreId::root().is_root());
        assert!(StoreId::global().is_global());
        assert_eq!(StoreId::parse("1").unwrap(), StoreId::root());
        assert_eq!(StoreId::parse("0").unwrap(), StoreId::global());
    }

    #[test]
    fn accepts_generated_store_ids_only_with_sto_prefix() {
        let generated = UlidIdGenerator.next(StoreId::PREFIX).unwrap();
        let id = StoreId::from_generated(generated.clone()).unwrap();
        assert_eq!(id.as_str(), generated.as_str());
        assert!(!id.is_root() && !id.is_global());
        let other = UlidIdGenerator.next("CUS").unwrap();
        assert!(StoreId::from_generated(other).is_err());
    }

    #[test]
    fn numeric_looking_values_are_not_store_ids() {
        // WHY: PHP once compared store ids as integers; "01" or "2" must not alias the root store.
        for bad in ["01", "2", " 1", "1.0", "", "sto-01J9ZQ7X8K3M4N5P6Q7R8S9T0V"] {
            assert!(StoreId::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn round_trips_through_json_as_a_string() {
        let id = StoreId::root();
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"1\"");
        assert!(serde_json::from_str::<StoreId>("1").is_err());
        assert_eq!(serde_json::from_str::<StoreId>("\"0\"").unwrap(), StoreId::global());
        assert_eq!(id.to_string(), "1");
        assert_eq!(String::from(StoreId::global()), "0");
    }
}
