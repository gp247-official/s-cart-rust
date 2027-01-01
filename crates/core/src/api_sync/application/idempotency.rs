//! A write an application may send again: with the same `Idempotency-Key` it is done once, and told again. What is done and what was
//! told are saved together, so a server that stops in between leaves either both or neither.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-write-idempotency

use std::future::Future;
use std::pin::Pin;

use laravel::db;
use laravel::http::StatusCode;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::compat_foundation::application::api::failure::error_body;

/// Shortest and longest key.
const KEY_LENGTH: std::ops::RangeInclusive<usize> = 8..=255;
/// Hours an answer is kept.
const HOURS: i64 = 24;
/// Times a write the database cancelled for a deadlock is tried.
const ATTEMPTS: u32 = 3;

/// The answer to a write.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// HTTP status.
    pub status: u16,
    /// The whole body.
    pub body: Value,
}

/// What an application asks for and under which key.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    scope: String,
    key_hash: String,
    request_hash: String,
}

/// What came of a wish.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
#[derive(Debug, Clone, PartialEq)]
pub enum Granted {
    /// It was done, or refused, now.
    Now(Answer),
    /// It was answered before; nothing was done this time.
    Before(Answer),
    /// The key was used for something else.
    Reused,
    /// Another request with this key is being worked on.
    InProgress,
}

/// A write being made; what it returns is told as `data`.
pub type Work<'w> = Pin<Box<dyn Future<Output = laravel::Result<Value>> + Send + 'w>>;

/// A refusal on its way out of what it undoes.
#[derive(Debug, thiserror::Error)]
#[error("the write was refused")]
struct Undone(Answer);

/// A stored answer.
#[derive(Debug, db::FromRow)]
struct Stored {
    request_hash: String,
    response_status: Option<i16>,
    response_body: Option<String>,
}

/// SHA-256 of `text` in hexadecimal.
fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `value` with the entries of every object in the order of their names.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(entries) => {
            let mut names: Vec<&String> = entries.keys().collect();
            names.sort();
            Value::Object(
                names
                    .into_iter()
                    .map(|name| (name.clone(), sorted(&entries[name])))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// Whether `key` can be a key: printable characters, long enough to be unique.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
pub fn is_key(key: &str) -> bool {
    KEY_LENGTH.contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_graphic())
}

impl Wish {
    /// What account `scope` asks for with `key`: `method` of `path` with `sent`. Two accounts may send the same key.
    pub fn new(scope: &str, key: &str, method: &str, path: &str, sent: &Map<String, Value>) -> Self {
        let sent = sorted(&Value::Object(sent.clone()));
        Self {
            scope: scope.to_owned(),
            key_hash: digest(key),
            request_hash: digest(&format!(
                "{}\n{}\n{sent}",
                method.to_uppercase(),
                path.trim_matches('/')
            )),
        }
    }

    /// The answer kept for this wish.
    async fn kept(&self) -> laravel::Result<Option<Stored>> {
        let (scope, key, oldest) = (self.scope.as_str(), self.key_hash.as_str(), expired_before());
        Ok(db::query!(
            "SELECT request_hash, response_status, response_body FROM gp247_api_idempotency
             WHERE scope = {scope} AND key_hash = {key} AND created_at >= to_timestamp({oldest}) AT TIME ZONE 'UTC'"
        )
        .select_as::<Stored>()
        .await?
        .into_iter()
        .next())
    }

    /// Keeps `answer` for the next time.
    async fn keep(&self, answer: &Answer) -> laravel::Result<()> {
        let (scope, key, request) = (self.scope.as_str(), self.key_hash.as_str(), self.request_hash.as_str());
        let (status, body) = (i16::try_from(answer.status)?, answer.body.to_string());
        let now = laravel::now().timestamp().as_second();
        db::query!(
            "INSERT INTO gp247_api_idempotency (scope, key_hash, request_hash, status, response_status, response_body, created_at, updated_at)
             VALUES ({scope}, {key}, {request}, 'done', {status}, {body}, to_timestamp({now}) AT TIME ZONE 'UTC', to_timestamp({now}) AT TIME ZONE 'UTC')
             ON CONFLICT (scope, key_hash) DO UPDATE SET request_hash = EXCLUDED.request_hash, status = EXCLUDED.status,
                 response_status = EXCLUDED.response_status, response_body = EXCLUDED.response_body,
                 created_at = EXCLUDED.created_at, updated_at = EXCLUDED.updated_at"
        )
        .insert()
        .await?;
        Ok(())
    }

    /// Takes the turn of this wish until the transaction ends; `false` while another request has it.
    async fn turn(&self) -> laravel::Result<bool> {
        let name = format!("gp247-api-write:{}:{}", self.scope, self.key_hash);
        Ok(
            db::query!("SELECT pg_try_advisory_xact_lock(hashtextextended({name}::text, 0))")
                .scalar::<bool>()
                .await?
                .unwrap_or_default(),
        )
    }
}

/// Unix time before which an answer is out of date.
fn expired_before() -> i64 {
    laravel::now().timestamp().as_second() - HOURS * 60 * 60
}

/// Does `work` in a transaction, once per `wish` when there is one. What `work` refuses — an error with a status below 500 — undoes
/// what it wrote so far and is kept as the answer; any other error undoes everything, so the key may be used again. `work` may run
/// again when the database cancels it for a deadlock.
///
/// # Errors
///
/// Those of `work` that are no refusal; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
pub async fn once<'w>(wish: Option<&Wish>, work: impl Fn() -> Work<'w> + Send + Sync) -> laravel::Result<Granted> {
    let work = &work;
    db::transaction_with_attempts(ATTEMPTS, async |_| {
        if let Some(wish) = wish {
            if !wish.turn().await? {
                return Ok(Granted::InProgress);
            }
            if let Some(stored) = wish.kept().await? {
                return told_before(wish, stored);
            }
        }
        let done = db::transaction(async |_| match work().await {
            Ok(data) => Ok(Answer {
                status: 200,
                body: json!({ "data": data }),
            }),
            Err(error) => Err(refusal_of(error)),
        })
        .await;
        let answer = match done {
            Ok(answer) => answer,
            Err(error) => match error.downcast_ref::<Undone>() {
                Some(Undone(answer)) => answer.clone(),
                None => return Err(error),
            },
        };
        if let Some(wish) = wish {
            wish.keep(&answer).await?;
        }
        Ok(Granted::Now(answer))
    })
    .await
}

/// `error` as what undoes the write: a refusal carries its answer.
fn refusal_of(error: laravel::Error) -> laravel::Error {
    let status: StatusCode = error.status();
    if status.is_client_error() {
        let status = status.as_u16();
        let body = error_body(status, &error);
        return Undone(Answer { status, body }).into();
    }
    error
}

/// What `stored` answers to `wish`.
fn told_before(wish: &Wish, stored: Stored) -> laravel::Result<Granted> {
    if stored.request_hash != wish.request_hash {
        return Ok(Granted::Reused);
    }
    let status = stored.response_status.and_then(|status| u16::try_from(status).ok());
    let (Some(status), Some(body)) = (status, stored.response_body) else {
        return Ok(Granted::InProgress);
    };
    Ok(Granted::Before(Answer {
        status,
        body: serde_json::from_str(&body)?,
    }))
}

/// Removes the answers nobody can ask for any more; returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-write-idempotency
pub async fn sweep() -> laravel::Result<u64> {
    let oldest = expired_before();
    db::query!("DELETE FROM gp247_api_idempotency WHERE created_at < to_timestamp({oldest}) AT TIME ZONE 'UTC'")
        .delete()
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(scope: &str, path: &str, sent: Value) -> Wish {
        Wish::new(scope, "key-00001", "post", path, sent.as_object().expect("fields"))
    }

    #[test]
    fn the_order_of_the_fields_is_no_difference_and_their_values_are() {
        let one = wish("a", "/x/", json!({ "b": [{ "d": 1, "c": 2 }], "a": null }));
        assert_eq!(one, wish("a", "x", json!({ "a": null, "b": [{ "c": 2, "d": 1 }] })));
        for other in [
            wish("a", "x", json!({ "a": null, "b": [{ "c": 2, "d": "1" }] })),
            wish("a", "y", json!({ "a": null, "b": [{ "c": 2, "d": 1 }] })),
        ] {
            assert_ne!(one.request_hash, other.request_hash);
        }
        assert_ne!(one.scope, wish("b", "x", json!({})).scope);
    }

    #[test]
    fn a_key_is_printable_and_long_enough() {
        assert!(is_key("8f14e45f") && is_key(&"k".repeat(255)));
        for wrong in ["", "1234567", "with space", &"k".repeat(256)] {
            assert!(!is_key(wrong), "{wrong}");
        }
    }
}
