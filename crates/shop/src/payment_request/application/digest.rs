//! SHA-256 digests used by payment requests: the stored hash of a payment link token and the digest of a gateway
//! reference inside a refund idempotency key. Lives in the application layer because it uses the `sha2` crate, which
//! the domain layers do not import (ADR-compat-foundation-framework-first).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-link
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-adr ADR-payment-request-gateway-capability

use sha2::{Digest, Sha256};

/// Hex SHA-256 of `text`.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payment_request::domain::refund::source_refund_key;

    #[test]
    fn the_digest_is_lowercase_hex_sha256() {
        assert_eq!(
            sha256_hex(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_source_refund_key_built_from_the_digest_keeps_its_earlier_value() {
        let amount = "10".parse().unwrap();
        assert_eq!(
            source_refund_key(3, &sha256_hex("pi_123"), 0, &amount, 2),
            "gp247-src-refund-3-8bbf7c44c84a-0-1000"
        );
    }
}
