//! How the answer to a write of an administrator is given: done once per `Idempotency-Key`, and told the same way every time.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-write-idempotency

use laravel::http::{IntoResponse, Request, Response};
use laravel::prelude::Json;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value};

use crate::api_sync::application::idempotency::{Granted, Wish, Work, is_key, once};
use crate::compat_foundation::application::api::failure::ApiFailure;
use crate::compat_foundation::infrastructure::api::guard::ApiCaller;

/// Most fields an answer names as not written here.
const NAMED: usize = 20;
/// Header with the key.
const KEY: &str = "idempotency-key";
/// Header telling that nothing was done this time.
const REPLAYED: &str = "idempotent-replayed";

/// No key where one is needed, or one that cannot be.
const KEY_REQUIRED: ApiFailure = ApiFailure::new(
    400,
    "idempotency_key_required",
    "Send an Idempotency-Key header of 8 to 255 printable characters",
);
/// The key was used for something else.
const KEY_REUSED: ApiFailure = ApiFailure::new(
    409,
    "idempotency_key_reused",
    "This Idempotency-Key was already used for another request",
);
/// The first request with the key still runs.
const IN_PROGRESS: ApiFailure = ApiFailure::new(
    409,
    "idempotency_in_progress",
    "A request with this Idempotency-Key is still being processed",
);

/// Whether a write may be asked for without a key.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// Sending it twice does no harm.
    Optional,
    /// Done twice it would be wrong.
    Required,
}

/// What `request` sent as an object; nothing sent is an empty one.
///
/// # Errors
///
/// `422` for anything else.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
pub fn sent(request: &Request) -> laravel::Result<Map<String, Value>> {
    request.parse()
}

/// Refuses the fields of `sent` that are not among `known`: an application must learn that it sends what is not written.
///
/// # Errors
///
/// `422` naming them, the first twenty.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-product-fields
pub fn only(sent: &Map<String, Value>, known: &[&str]) -> laravel::Result<()> {
    let mut invalid = InvalidInput::new();
    let mut wrong = false;
    for name in sent.keys().filter(|name| !known.contains(&name.as_str())).take(NAMED) {
        // WHY cut: the name comes back in the answer.
        let name: String = name.chars().take(60).collect();
        invalid.add(name, "This field cannot be written here.");
        wrong = true;
    }
    if wrong { Err(invalid.into()) } else { Ok(()) }
}

/// Does `work` for `request`, which sent `sent`, and answers what it returns as `data`. Everything `work` writes is saved together
/// with the answer; see [`once`].
///
/// # Errors
///
/// `400 idempotency_key_required`, `409 idempotency_key_reused` or `idempotency_in_progress`; failures of `work`.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
pub async fn write_once<'w>(
    request: &Request,
    key: Key,
    sent: &Map<String, Value>,
    work: impl Fn() -> Work<'w> + Send + Sync,
) -> laravel::Result<Response> {
    // WHY not `header`: it tells a key it cannot read like none at all, and the write would go unprotected.
    let sent_key = request.headers().get(KEY).map(|sent| sent.to_str().unwrap_or_default());
    let wish = match sent_key {
        Some(sent_key) if is_key(sent_key) => {
            let caller = request
                .extension::<ApiCaller>()
                .ok_or_else(|| ApiFailure::UNAUTHENTICATED.into_error())?;
            let scope = format!("{}:{}", caller.audience.as_str(), caller.owner_id);
            Some(Wish::new(
                &scope,
                sent_key,
                request.method().as_str(),
                request.path(),
                sent,
            ))
        }
        None if key == Key::Optional => None,
        _ => return Err(KEY_REQUIRED.into_error()),
    };
    let (answer, before) = match once(wish.as_ref(), work).await? {
        Granted::Now(answer) => (answer, false),
        Granted::Before(answer) => (answer, true),
        Granted::Reused => return Err(KEY_REUSED.into_error()),
        Granted::InProgress => return Err(IN_PROGRESS.into_error().with_header("retry-after", "1")),
    };
    let response = Json(answer.body)
        .into_response()
        .with_status(answer.status)
        .with_header("cache-control", "private, no-store");
    Ok(if before {
        response.with_header(REPLAYED, "true")
    } else {
        response
    })
}
