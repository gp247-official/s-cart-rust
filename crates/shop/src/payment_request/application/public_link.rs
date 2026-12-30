//! Payment link tokens (S-Cart PHP `issuePublicLink`, `findByPublicToken`, `publicToken`): the database keeps the
//! SHA-256 of a token to find the request and the token encrypted at rest so administrators can copy the link again;
//! never the token itself.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-link
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use gp247_core::compat_foundation::application::config_repository::FrameworkSecretCipher;
use laravel::db::{self, col, values};

use super::digest::sha256_hex;
use super::records::{REQUESTS, RequestRow, find_by_token_hash};
use crate::payment_request::domain::link::{TOKEN_LENGTH, is_token_shape};

/// Encrypts link tokens with the core secret key (`GP247_SECRET_KEY`, previous key accepted while rotating).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
#[derive(Clone)]
pub struct LinkCipher(pub FrameworkSecretCipher);

/// A new token for request `id`; the earlier link stops working at once.
///
/// # Errors
///
/// No secret key configured; database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub async fn replace_token(cipher: &LinkCipher, id: i64) -> laravel::Result<String> {
    let token = laravel::str::random(TOKEN_LENGTH);
    let hash = sha256_hex(&token);
    let sealed = cipher
        .0
        .encrypt(&token)
        .map_err(|_| laravel::Error::msg("GP247_SECRET_KEY is not set: payment links cannot be stored"))?;
    let now = laravel::now().timestamp();
    db::table(REQUESTS)
        .filter(col("id").eq(id))
        .update(values! { public_token_hash: hash.as_str(), public_token_enc: sealed.as_str(), updated_at: now })
        .await?;
    Ok(token)
}

/// The request of `token` (`None` for a malformed or unknown token).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub async fn find_by_token(token: &str) -> laravel::Result<Option<RequestRow>> {
    if !is_token_shape(token) {
        return Ok(None);
    }
    find_by_token_hash(&sha256_hex(token)).await
}

/// The token of `row`, when it has a link the current keys can read and that still matches its hash.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn token_of(cipher: &LinkCipher, row: &RequestRow) -> Option<String> {
    let hash = row.public_token_hash.as_deref().filter(|h| !h.is_empty())?;
    let sealed = row.public_token_enc.as_deref().filter(|s| !s.is_empty())?;
    let (token, _) = cipher.0.decrypt(sealed).ok()?;
    // WHY: after a key change the token may not decrypt to the one hashed; the administrator issues a new link.
    (sha256_hex(&token) == hash).then_some(token)
}
