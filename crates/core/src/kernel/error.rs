//! Domain error shared by GP247 crates.
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-shared-kernel-types
// @aidlc-story US-compat-foundation-framework-adapter-layer

use thiserror::Error;

/// Error raised by domain and application code.
///
/// Infrastructure maps each variant to an HTTP status or a console exit code; messages never carry
/// SQL, paths or secrets.
///
/// AI-DLC: unit compat-foundation · story US-compat-foundation-framework-adapter-layer
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// A value does not satisfy the rule of its type.
    #[error("invalid {field}: {reason}")]
    InvalidValue {
        /// Name of the offending field or type.
        field: &'static str,
        /// Human readable rule that was broken.
        reason: String,
    },
    /// The requested entity does not exist (or is not visible in the current store).
    #[error("{entity} not found")]
    NotFound {
        /// Entity kind, for example `store`.
        entity: &'static str,
    },
    /// The operation conflicts with the current state.
    #[error("conflict: {0}")]
    Conflict(String),
}

impl DomainError {
    /// Builds an [`DomainError::InvalidValue`].
    ///
    /// Parameters: `field` — name of the value; `reason` — broken rule.
    pub fn invalid(field: &'static str, reason: impl Into<String>) -> Self {
        Self::InvalidValue {
            field,
            reason: reason.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_field_and_rule_without_internal_detail() {
        assert_eq!(
            DomainError::invalid("store_id", "unknown format").to_string(),
            "invalid store_id: unknown format"
        );
        assert_eq!(DomainError::NotFound { entity: "store" }.to_string(), "store not found");
        assert_eq!(
            DomainError::Conflict("base currency".into()).to_string(),
            "conflict: base currency"
        );
    }
}
