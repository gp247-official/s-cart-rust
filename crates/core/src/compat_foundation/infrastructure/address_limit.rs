//! Longest address the site answers (ADR-installer-deploy-redis-optional-at-runtime).
//!
//! The framework keeps the last address of every visitor in the session, and a visitor without a cookie gets a new one with
//! each request. Sessions are rows of the database, so the length of an address decides how fast a flood fills the disk.
// @aidlc-unit compat-foundation
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime

use laravel::http::{Next, Request, Response, middleware};

/// Longest path and query, in bytes. Browsers and search engines stay well below it; so do filters and the addresses
/// payment services send shoppers back to.
const MAX_ADDRESS_BYTES: usize = 4096;

/// Answers `414 URI Too Long` before a session is made for a longer address.
///
/// AI-DLC: unit compat-foundation · story US-installer-deploy-zero-downtime-upgrade
#[middleware]
pub async fn limit_address(request: Request, next: Next) -> laravel::Result<Response> {
    let length = request
        .uri()
        .path_and_query()
        .map_or(0, |address| address.as_str().len());
    if length > MAX_ADDRESS_BYTES {
        laravel::abort!(414);
    }
    Ok(next.run(request).await)
}
