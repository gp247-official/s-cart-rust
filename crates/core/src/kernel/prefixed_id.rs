//! Prefixed, time-ordered identifiers (`STO-01J...`), inherited from the PHP decision ADR-compat-foundation-prefixed-id-ulid.
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-shared-kernel-types
// @aidlc-story US-compat-foundation-domain-port-verified

use laravel::str::Ulid;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::error::DomainError;

/// Crockford base32 alphabet used by ULID (no I, L, O, U).
const ULID_ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Length of the ULID part.
const ULID_LEN: usize = 26;
/// Longest allowed prefix.
const MAX_PREFIX_LEN: usize = 9;

/// Identifier of the form `<PREFIX>-<ULID>`, matching `^[A-Z]{1,9}-[0-9A-HJKMNP-TV-Z]{26}$`.
///
/// Stored in `varchar(36)` columns as a plain string (ADR-compat-foundation-postgres-schema-parity).
///
/// AI-DLC: unit compat-foundation · story US-CMP-prefixed-id-collision-safe
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PrefixedId(String);

impl PrefixedId {
    /// Parses and validates an identifier.
    ///
    /// Errors: [`DomainError::InvalidValue`] when the text does not match the format.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let (prefix, ulid) = value
            .split_once('-')
            .ok_or_else(|| DomainError::invalid("prefixed_id", "missing '-'"))?;
        Self::check_prefix(prefix)?;
        if ulid.len() != ULID_LEN || !ulid.chars().all(|c| ULID_ALPHABET.contains(c)) {
            return Err(DomainError::invalid(
                "prefixed_id",
                "ULID part must be 26 Crockford base32 characters",
            ));
        }
        Ok(Self(value.to_string()))
    }

    /// Builds an identifier from a prefix and an already generated ULID; prefix and ULID are upper-cased like
    /// PHP `gp247_generate_id` (vector `compat-foundation_prefixed-id`).
    ///
    /// Errors: [`DomainError::InvalidValue`] when the prefix is not 1–9 ASCII letters. PHP falls back to a plain
    /// UUID there; Rust refuses because the prefix is chosen by code, not by users (deviation Q-B1b-6).
    pub fn from_parts(prefix: &str, ulid: Ulid) -> Result<Self, DomainError> {
        let prefix = prefix.to_ascii_uppercase();
        Self::check_prefix(&prefix)?;
        // WHY upper-case: `laravel::str::Ulid` displays in lowercase since Laravel for Rust 0.4, while PHP ids and
        // `parse` use the uppercase Crockford alphabet; stored ids must keep one case to compare equal.
        let ulid = ulid.to_string().to_ascii_uppercase();
        Ok(Self(format!("{prefix}-{ulid}")))
    }

    /// Prefix part, for example `STO`.
    pub fn prefix(&self) -> &str {
        self.0.split_once('-').map_or("", |(p, _)| p)
    }

    /// Full identifier text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Validates the prefix rule.
    fn check_prefix(prefix: &str) -> Result<(), DomainError> {
        if prefix.is_empty() || prefix.len() > MAX_PREFIX_LEN || !prefix.chars().all(|c| c.is_ascii_uppercase()) {
            return Err(DomainError::invalid(
                "prefixed_id",
                "prefix must be 1-9 uppercase letters",
            ));
        }
        Ok(())
    }
}

impl fmt::Display for PrefixedId {
    /// Writes the full identifier.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for PrefixedId {
    type Error = DomainError;

    /// Validates an owned string.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value)
    }
}

impl From<PrefixedId> for String {
    /// Returns the identifier text.
    fn from(value: PrefixedId) -> Self {
        value.0
    }
}

/// Generator backed by ULID (millisecond time + 80 random bits, `laravel::str::ulid`), so ids sort by
/// creation time.
///
/// AI-DLC: unit compat-foundation · story US-CMP-prefixed-id-collision-safe
#[derive(Debug, Default, Clone, Copy)]
pub struct UlidIdGenerator;

impl UlidIdGenerator {
    /// Returns `<PREFIX>-<new ULID>`, the prefix upper-cased like PHP.
    ///
    /// Errors: [`DomainError::InvalidValue`] for an invalid prefix.
    pub fn next(&self, prefix: &str) -> Result<PrefixedId, DomainError> {
        PrefixedId::from_parts(prefix, laravel::str::ulid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_php_format() {
        let id = PrefixedId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").unwrap();
        assert_eq!(id.prefix(), "STO");
        assert_eq!(id.as_str(), "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V");
    }

    #[test]
    fn rejects_lowercase_long_prefix_and_bad_ulid() {
        for bad in [
            "sto-01J9ZQ7X8K3M4N5P6Q7R8S9T0V",
            "ABCDEFGHIJ-01J9ZQ7X8K3M4N5P6Q7R8S9T0V",
            "-01J9ZQ7X8K3M4N5P6Q7R8S9T0V",
            "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0",
            "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0I",
            "STO01J9ZQ7X8K3M4N5P6Q7R8S9T0V",
        ] {
            assert!(PrefixedId::parse(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn a_lowercase_framework_ulid_becomes_an_uppercase_id() {
        let ulid = laravel::str::ulid();
        let id = PrefixedId::from_parts("cus", ulid).unwrap();
        let (_, part) = id.as_str().split_once('-').unwrap();
        assert_eq!(part, ulid.to_string().to_ascii_uppercase());
        assert_eq!(PrefixedId::parse(id.as_str()).unwrap(), id);
    }

    #[test]
    fn generated_ids_are_valid_unique_and_time_ordered() {
        let generator = UlidIdGenerator;
        let ids: Vec<PrefixedId> = (0..200).map(|_| generator.next("ORD").unwrap()).collect();
        for id in &ids {
            assert!(PrefixedId::parse(id.as_str()).is_ok());
        }
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), ids.len());
        assert_eq!(generator.next("ord").unwrap().prefix(), "ORD", "upper-cased like PHP");
        for bad in ["", "ABCDEFGHIJ", "B4D", "OR-D"] {
            assert!(
                generator.next(bad).is_err(),
                "{bad:?} should be refused (deviation Q-B1b-6)"
            );
        }
    }

    #[test]
    fn serializes_as_a_plain_string_and_validates_on_read() {
        let id = PrefixedId::parse("CUS-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, "\"CUS-01J9ZQ7X8K3M4N5P6Q7R8S9T0V\"");
        assert_eq!(serde_json::from_str::<PrefixedId>(&json).unwrap(), id);
        assert!(serde_json::from_str::<PrefixedId>("\"nope\"").is_err());
        assert_eq!(id.to_string(), String::from(id.clone()));
    }
}
