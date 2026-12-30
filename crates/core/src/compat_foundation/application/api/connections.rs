//! Applications the owner lets call the API (`gp247_api_connection`): a name and a key sent with every request, on top of
//! whatever sign-in the route asks for. The key is kept as SHA-256 and shown once, when it is made.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-connection-key-hashing
// @aidlc-adr ADR-compat-foundation-api-route-seam

use laravel::db::{self, col, values};
use laravel::time::civil::Date;
use serde::Serialize;
use subtle::ConstantTimeEq;

use super::sessions::iso_time;
use crate::plugin_manager::application::verifier::sha256_hex;

/// Table of the connections.
const TABLE: &str = "gp247_api_connection";
/// Letters and digits of a key made here.
const KEY_LENGTH: usize = 40;
/// Shortest key somebody may choose: a fast hash only protects a key nobody can guess.
pub const KEY_MIN: usize = 32;
/// Longest key.
pub const KEY_MAX: usize = 128;
/// Longest name.
pub const NAME_MAX: usize = 50;
/// Longest description.
pub const DESCRIPTION_MAX: usize = 500;
/// Seconds between two notes of when a connection was last used.
const TOUCH_SECONDS: i64 = 60;

/// A connection as the screen shows it, never with its key.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnectionView {
    /// Row id.
    pub id: i32,
    /// What the application is.
    pub description: String,
    /// Name sent in the `apiconnection` header.
    pub name: String,
    /// Last day it works (`YYYY-MM-DD`).
    pub expire: Option<String>,
    /// When it was last used.
    pub last_active: Option<String>,
    /// Whether it may call.
    pub active: bool,
    /// Whether it has a key.
    pub has_key: bool,
}

#[derive(Debug, db::FromRow)]
struct ConnectionRow {
    id: i32,
    description: String,
    apiconnection: String,
    expire: Option<String>,
    last_active: Option<i64>,
    status: i16,
    has_key: bool,
}

#[derive(Debug, db::FromRow)]
struct KeyRow {
    id: i32,
    apikey_hash: String,
    last_active: Option<i64>,
}

/// What the owner fills in.
#[derive(Debug, Clone)]
pub struct ConnectionInput {
    /// What the application is.
    pub description: String,
    /// Name sent in the `apiconnection` header.
    pub name: String,
    /// New key; `None` keeps the one stored.
    pub key: Option<String>,
    /// Last day it works.
    pub expire: Option<Date>,
    /// Whether it may call.
    pub active: bool,
}

/// Why a connection was not saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionProblem {
    /// Another connection has the name.
    NameTaken,
    /// The connection to change is gone.
    Gone,
}

/// A new key.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub fn new_key() -> String {
    laravel::str::random(KEY_LENGTH)
}

/// Whether `name` may be sent in a header and typed without doubt: lower-case letters, digits, `-` and `_`.
pub fn is_name(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

/// Whether `key` is long enough and made of letters, digits, `-` and `_`.
pub fn is_key(key: &str) -> bool {
    (KEY_MIN..=KEY_MAX).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Every connection, newest first.
///
/// # Errors
///
/// Database failures.
pub async fn list() -> laravel::Result<Vec<ConnectionView>> {
    let rows = db::query!(
        "SELECT id, description, apiconnection, expire::text AS expire, status,
                extract(epoch FROM last_active)::bigint AS last_active, (apikey_hash IS NOT NULL) AS has_key
         FROM gp247_api_connection ORDER BY id DESC"
    )
    .select_as::<ConnectionRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ConnectionView {
            id: row.id,
            description: row.description,
            name: row.apiconnection,
            expire: row.expire,
            last_active: row.last_active.and_then(iso_time),
            active: row.status == 1,
            has_key: row.has_key,
        })
        .collect())
}

/// Creates a connection, or changes the one with `id`.
///
/// # Errors
///
/// Outer: database failures. Inner: why nothing was written.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub async fn save(id: Option<i32>, input: &ConnectionInput) -> laravel::Result<Result<(), ConnectionProblem>> {
    let now = laravel::now();
    let hash = input.key.as_deref().map(|key| sha256_hex(key.as_bytes()));
    let (status, expire) = (i16::from(input.active), input.expire);
    let written = db::transaction(async |_| {
        let Some(id) = id else {
            db::table(TABLE)
                .insert(values! {
                    description: input.description.as_str(),
                    apiconnection: input.name.as_str(),
                    apikey_hash: hash.as_deref(),
                    expire: expire,
                    status: status,
                    created_at: now.clone(),
                    updated_at: now.clone(),
                })
                .await?;
            return Ok(1);
        };
        if let Some(hash) = hash.as_deref() {
            db::table(TABLE)
                .filter(col("id").eq(id))
                .update(values! { apikey_hash: hash })
                .await?;
        }
        db::table(TABLE)
            .filter(col("id").eq(id))
            .update(values! {
                description: input.description.as_str(),
                apiconnection: input.name.as_str(),
                expire: expire,
                status: status,
                updated_at: now.clone(),
            })
            .await
    })
    .await;
    match written {
        Ok(0) => Ok(Err(ConnectionProblem::Gone)),
        Ok(_) => Ok(Ok(())),
        Err(error) if db::is_unique_violation(&error) => Ok(Err(ConnectionProblem::NameTaken)),
        Err(error) => Err(error),
    }
}

/// Removes the connection with `id`; `false` when it is gone already.
///
/// # Errors
///
/// Database failures.
pub async fn remove(id: i32) -> laravel::Result<bool> {
    Ok(db::table(TABLE).filter(col("id").eq(id)).delete().await? > 0)
}

/// Whether `name` and `key` name a connection that may call now, noting that it did at most once a minute.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-connection-key-hashing
pub async fn admits(name: &str, key: &str) -> laravel::Result<bool> {
    if !is_name(name) || key.is_empty() {
        return Ok(false);
    }
    let now = laravel::now().timestamp().as_second();
    let row = db::query!(
        "SELECT id, apikey_hash, extract(epoch FROM last_active)::bigint AS last_active
         FROM gp247_api_connection
         WHERE apiconnection = {name} AND status = 1 AND apikey_hash IS NOT NULL
           AND (expire IS NULL OR expire >= (to_timestamp({now}) AT TIME ZONE 'UTC')::date)"
    )
    .select_one_as::<KeyRow>()
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };
    if !bool::from(sha256_hex(key.as_bytes()).as_bytes().ct_eq(row.apikey_hash.as_bytes())) {
        return Ok(false);
    }
    if row.last_active.is_none_or(|last| now - last >= TOUCH_SECONDS) {
        let id = row.id;
        let noted = db::query!(
            "UPDATE gp247_api_connection SET last_active = to_timestamp({now}) AT TIME ZONE 'UTC' WHERE id = {id}"
        )
        .update()
        .await;
        if let Err(error) = noted {
            laravel::report(error);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_fits_a_header_and_a_key_cannot_be_guessed() {
        assert!(is_name("erp-1_test") && !is_name("ERP") && !is_name("") && !is_name("a b"));
        assert!(!is_name(&"a".repeat(51)));
        assert!(is_key(&new_key()) && is_key(&"aB3_-".repeat(7)));
        assert!(!is_key(&"a".repeat(31)) && !is_key(&"a".repeat(129)) && !is_key(&"é".repeat(20)));
        assert_ne!(new_key(), new_key());
    }
}
