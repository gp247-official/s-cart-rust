//! Signature `v1` of the calls between the core and an external service plugin (P2), in both directions: the
//! string to sign, HMAC-SHA256 with the shared key, the clock window and the nonce format. No I/O, but in the
//! application layer because it uses the `hmac` / `sha2` crates, which the domain layers do not import
//! (ADR-compat-foundation-framework-first). The caller supplies the time and the nonce and remembers the nonces
//! it saw (shared spec: manifest contract §6a).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-external-service-client
// @aidlc-adr ADR-plugin-manager-inbound-service-webhook

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// Signature scheme name, first line of the string to sign and prefix of the signature header.
pub const SCHEME: &str = "v1";
/// Header naming the service (its `configKey`).
pub const HEADER_SERVICE: &str = "x-gp247-service";
/// Header with the Unix time of the message, in seconds.
pub const HEADER_TIMESTAMP: &str = "x-gp247-timestamp";
/// Header with the single-use nonce (32 lowercase hex characters).
pub const HEADER_NONCE: &str = "x-gp247-nonce";
/// Header with `v1=<lowercase hex HMAC>`.
pub const HEADER_SIGNATURE: &str = "x-gp247-signature";
/// Method line used when a service signs its response, followed by a space and the HTTP status.
pub const RESPONSE_METHOD: &str = "RESPONSE";
/// Largest clock difference accepted, in seconds.
pub const MAX_SKEW_SECS: i64 = 300;
/// How long a nonce is remembered, in seconds (longer than twice the clock window).
pub const NONCE_TTL_SECS: i64 = 600;
/// Shortest shared key accepted, in characters.
pub const MIN_SECRET_LEN: usize = 32;
/// Longest shared key accepted, in characters.
pub const MAX_SECRET_LEN: usize = 255;
/// Length of a nonce in hex characters (128 bits).
pub const NONCE_LEN: usize = 32;

/// Why a signed message is refused.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignatureError {
    /// A header is missing or malformed.
    #[error("signature headers are missing or malformed")]
    Malformed,
    /// The timestamp is outside the accepted window.
    #[error("the message is too old or from the future")]
    Expired,
    /// The signature does not match.
    #[error("the signature does not match")]
    Mismatch,
}

/// The parts of a message that are signed.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignedParts<'a> {
    /// HTTP method in upper case, or [`response_method`] for a response.
    pub method: &'a str,
    /// Path and query of the request (`/quote?x=1`).
    pub path_and_query: &'a str,
    /// Unix time in seconds.
    pub timestamp: i64,
    /// Nonce (of the request, also for its response).
    pub nonce: &'a str,
    /// Body bytes (empty when there is none).
    pub body: &'a [u8],
}

/// Method line of a signed response with `status`: `RESPONSE 200` (the status is signed, so a recorded error
/// cannot be replayed as a success).
pub fn response_method(status: u16) -> String {
    format!("{RESPONSE_METHOD} {status}")
}

/// Lowercase hex of `bytes`.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// Bytes of a lowercase or uppercase hex string; `None` when it is not hex of even length.
fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

/// The string to sign: scheme, method, path and query, timestamp, nonce and the hex SHA-256 of the body, one per
/// line.
pub fn string_to_sign(parts: &SignedParts<'_>) -> String {
    format!(
        "{SCHEME}\n{}\n{}\n{}\n{}\n{}",
        parts.method,
        parts.path_and_query,
        parts.timestamp,
        parts.nonce,
        hex(&Sha256::digest(parts.body))
    )
}

/// HMAC-SHA256 of `parts` with `secret`.
fn mac(secret: &str, parts: &SignedParts<'_>) -> Hmac<Sha256> {
    // WHY expect: HMAC accepts keys of any length, so construction cannot fail.
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(string_to_sign(parts).as_bytes());
    mac
}

/// Value of the signature header for `parts`: `v1=<hex>`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn sign(secret: &str, parts: &SignedParts<'_>) -> String {
    format!("{SCHEME}={}", hex(&mac(secret, parts).finalize().into_bytes()))
}

/// Checks the signature header `header` of `parts` in constant time.
///
/// # Errors
///
/// [`SignatureError::Malformed`] when the header is not `v1=<hex>`; [`SignatureError::Mismatch`] otherwise.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn verify(secret: &str, header: &str, parts: &SignedParts<'_>) -> Result<(), SignatureError> {
    let digest = header
        .trim()
        .strip_prefix(SCHEME)
        .and_then(|rest| rest.strip_prefix('='))
        .and_then(unhex)
        .ok_or(SignatureError::Malformed)?;
    mac(secret, parts)
        .verify_slice(&digest)
        .map_err(|_| SignatureError::Mismatch)
}

/// Parses the timestamp header and checks it is within [`MAX_SKEW_SECS`] of `now`.
///
/// # Errors
///
/// [`SignatureError::Malformed`] for a non-number; [`SignatureError::Expired`] outside the window.
pub fn check_timestamp(header: &str, now: i64) -> Result<i64, SignatureError> {
    let timestamp: i64 = header.trim().parse().map_err(|_| SignatureError::Malformed)?;
    if now.abs_diff(timestamp) > MAX_SKEW_SECS.unsigned_abs() {
        return Err(SignatureError::Expired);
    }
    Ok(timestamp)
}

/// Whether `nonce` is 32 lowercase hex characters.
pub fn valid_nonce(nonce: &str) -> bool {
    nonce.len() == NONCE_LEN && nonce.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Nonce built from 16 random bytes.
pub fn nonce_from(bytes: &[u8; 16]) -> String {
    hex(bytes)
}

/// Whether `secret` is an acceptable shared key (length, printable ASCII without spaces).
pub fn valid_secret(secret: &str) -> bool {
    (MIN_SECRET_LEN..=MAX_SECRET_LEN).contains(&secret.len()) && secret.bytes().all(|b| b.is_ascii_graphic())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";

    fn parts(body: &[u8]) -> SignedParts<'_> {
        SignedParts {
            method: "POST",
            path_and_query: "/quote?zone=1",
            timestamp: 1_765_000_000,
            nonce: "00112233445566778899aabbccddeeff",
            body,
        }
    }

    #[test]
    fn the_string_to_sign_lists_every_part_and_the_body_hash() {
        let text = string_to_sign(&parts(b""));
        assert_eq!(
            text,
            "v1\nPOST\n/quote?zone=1\n1765000000\n00112233445566778899aabbccddeeff\n\
             e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn a_signature_verifies_and_any_change_breaks_it() {
        let body = br#"{"a":1}"#;
        let header = sign(SECRET, &parts(body));
        assert!(header.starts_with("v1=") && header.len() == 3 + 64);
        assert_eq!(verify(SECRET, &header, &parts(body)), Ok(()));
        assert_eq!(
            verify(SECRET, &header.to_uppercase().replacen("V1", "v1", 1), &parts(body)),
            Ok(())
        );
        assert_eq!(
            verify(SECRET, &header, &parts(br#"{"a":2}"#)),
            Err(SignatureError::Mismatch)
        );
        let other = SignedParts {
            method: "GET",
            ..parts(body)
        };
        assert_eq!(verify(SECRET, &header, &other), Err(SignatureError::Mismatch));
        let other_key = "1123456789abcdef0123456789abcdef";
        assert_eq!(verify(other_key, &header, &parts(body)), Err(SignatureError::Mismatch));
    }

    #[test]
    fn malformed_signature_headers_are_refused() {
        for header in ["", "v2=00", "v1=", "v1=zz", "v1=abc", "00ff"] {
            let result = verify(SECRET, header, &parts(b""));
            assert!(
                result == Err(SignatureError::Malformed) || result == Err(SignatureError::Mismatch),
                "{header}"
            );
        }
        assert_eq!(verify(SECRET, "v1=zz", &parts(b"")), Err(SignatureError::Malformed));
    }

    #[test]
    fn the_clock_window_is_five_minutes_both_ways() {
        assert_eq!(check_timestamp("1000", 1300), Ok(1000));
        assert_eq!(check_timestamp("1300", 1000), Ok(1300));
        assert_eq!(check_timestamp("999", 1300), Err(SignatureError::Expired));
        assert_eq!(check_timestamp("1301", 1000), Err(SignatureError::Expired));
        assert_eq!(check_timestamp("abc", 1000), Err(SignatureError::Malformed));
    }

    #[test]
    fn nonces_and_secrets_have_a_fixed_shape() {
        let nonce = nonce_from(&[0xab; 16]);
        assert_eq!(nonce, "abababababababababababababababab");
        assert!(valid_nonce(&nonce));
        assert!(!valid_nonce("ABABABABABABABABABABABABABABABAB"));
        assert!(!valid_nonce("abab"));
        assert!(valid_secret(SECRET));
        assert!(!valid_secret("short"));
        assert!(!valid_secret("0123456789abcdef 123456789abcdef0"));
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(response_method(200), "RESPONSE 200");
    }
}
