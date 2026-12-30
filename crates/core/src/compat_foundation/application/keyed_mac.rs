//! Message authentication codes keyed with the application key: session fingerprints, single-use tokens kept as a
//! digest, links signed without a host. The framework keeps its own HMAC private (0.3), so this is the one place the
//! crates share. Each use names its purpose, so a code made for one use never passes for another; codes made with a
//! previous key (`APP_PREVIOUS_KEYS`) still verify after a key rotation.
// @aidlc-unit compat-foundation
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-LW-email-verify-signed-link
// @aidlc-adr ADR-storefront-customer-session-guard
// @aidlc-adr ADR-storefront-customer-credentials

use hmac::{Hmac, KeyInit, Mac};
use laravel::crypt::Encrypter;
use sha2::Sha256;

/// The code of `parts` under `key` for `purpose`. Every part is preceded by its length, so moving a character from one
/// part to the next gives another code.
fn mac(key: &[u8], purpose: &str, parts: &[&str]) -> Hmac<Sha256> {
    // WHY expect: HMAC accepts keys of any length, so construction cannot fail.
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts keys of any length");
    for part in std::iter::once(&purpose).chain(parts) {
        mac.update(format!("{}:", part.len()).as_bytes());
        mac.update(part.as_bytes());
    }
    mac
}

/// Lowercase hex of `bytes`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Bytes of a hex string; `None` when it is not one.
fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// The keys of the application, the current one first.
fn encrypter() -> laravel::Result<Encrypter> {
    Ok(Encrypter::from_config(&laravel::config().app)?)
}

/// Code of `parts` for `purpose` with the current application key, in lowercase hex (64 characters).
///
/// # Errors
///
/// The application has no valid `APP_KEY`.
///
/// AI-DLC: unit compat-foundation · story US-LW-customer-locked-login-block
pub fn keyed_mac(purpose: &str, parts: &[&str]) -> laravel::Result<String> {
    let encrypter = encrypter()?;
    Ok(hex(&mac(encrypter.key(), purpose, parts).finalize().into_bytes()))
}

/// Whether `code` is the code of `parts` for `purpose` with the current key or a previous one, compared in constant
/// time.
///
/// # Errors
///
/// The application has no valid `APP_KEY`.
///
/// AI-DLC: unit compat-foundation · story US-LW-customer-locked-login-block
pub fn keyed_mac_matches(purpose: &str, parts: &[&str], code: &str) -> laravel::Result<bool> {
    let Some(given) = unhex(code) else {
        return Ok(false);
    };
    let encrypter = encrypter()?;
    Ok(encrypter
        .keys()
        .any(|key| mac(key, purpose, parts).verify_slice(&given).is_ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(key: &[u8], purpose: &str, parts: &[&str]) -> String {
        hex(&mac(key, purpose, parts).finalize().into_bytes())
    }

    #[test]
    fn a_code_depends_on_the_key_the_purpose_and_where_each_part_ends() {
        let made = code(b"key", "session", &["CUS-1", "hash"]);
        assert_eq!(made.len(), 64);
        assert_eq!(made, code(b"key", "session", &["CUS-1", "hash"]));
        assert_ne!(made, code(b"other", "session", &["CUS-1", "hash"]));
        assert_ne!(made, code(b"key", "reset", &["CUS-1", "hash"]));
        assert_ne!(made, code(b"key", "session", &["CUS-1h", "ash"]));
    }

    #[test]
    fn only_hex_text_is_read_back() {
        assert_eq!(unhex("00ff"), Some(vec![0, 255]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("éé"), None);
    }
}
