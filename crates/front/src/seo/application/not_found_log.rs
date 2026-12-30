//! 404 log of a store (`gp247_front_not_found_log`): one row per path with a hit count, first / last time seen
//! and the last referrer (no IP, no personal data), at most 1 000 rows per store, rows not seen for 90 days removed
//! by the daily task (PHP pruned by chance on write — ADR-seo-redirect-and-not-found).
// @aidlc-unit seo
// @aidlc-story US-SEO-not-found-log
// @aidlc-adr ADR-seo-redirect-and-not-found

use crate::seo::domain::glob::like_contains;
use gp247_core::kernel::StoreId;
use laravel::db;
use sha1::{Digest, Sha1};

use super::config::{keys, settings};
use crate::seo::domain::not_found_filter::{clean_referer, logged_path};

/// Most rows kept per store.
pub const MAX_ROWS: i64 = 1000;
/// Days a row is kept after it was last seen.
pub const RETENTION_DAYS: i32 = 90;

/// Whether `store` logs its 404 answers (off unless the owner switched it on).
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn enabled(store: &StoreId) -> bool {
    settings(store).await.on_when_one(keys::LOG_404)
}

/// Hex SHA-1 of a logged path (the unique key with the store).
fn path_hash(path: &str) -> String {
    Sha1::digest(path.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Counts one 404 answer for `path` in `store`; a new path may push the oldest rows out.
///
/// # Errors
///
/// Database failures (the caller reports them; the visitor's answer is unaffected).
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn record(store: &StoreId, path: &str, referer: Option<&str>) -> laravel::Result<()> {
    let store = store.as_str();
    let path = logged_path(path);
    let hash = path_hash(&path);
    let referer = clean_referer(referer);
    let inserted: Vec<bool> = db::query!(
        "INSERT INTO gp247_front_not_found_log (store_id, path, path_hash, hits, referer, first_seen_at, last_seen_at)
         VALUES ({store}, {path}, {hash}, 1, {referer}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
         ON CONFLICT (store_id, path_hash) DO UPDATE
            SET hits = gp247_front_not_found_log.hits + 1,
                last_seen_at = CURRENT_TIMESTAMP,
                referer = COALESCE(EXCLUDED.referer, gp247_front_not_found_log.referer)
         RETURNING (xmax = 0) AS inserted"
    )
    .select_as::<bool>()
    .await?;
    if inserted.first().copied().unwrap_or(false) {
        enforce_cap(store).await?;
    }
    Ok(())
}

/// Removes the rows beyond the cap, oldest first.
async fn enforce_cap(store: &str) -> laravel::Result<()> {
    let cap = MAX_ROWS;
    db::query!(
        "DELETE FROM gp247_front_not_found_log
         WHERE store_id = {store} AND id IN (
             SELECT id FROM gp247_front_not_found_log WHERE store_id = {store}
             ORDER BY last_seen_at DESC, id DESC OFFSET {cap})"
    )
    .delete()
    .await?;
    Ok(())
}

/// Removes rows not seen for [`RETENTION_DAYS`] days, in every store; returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn prune() -> laravel::Result<u64> {
    let days = RETENTION_DAYS;
    db::query!(
        "DELETE FROM gp247_front_not_found_log
         WHERE last_seen_at < CURRENT_TIMESTAMP - make_interval(days => {days})"
    )
    .delete()
    .await
}

/// A logged address as the admin screen lists it.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct LoggedPath {
    /// Row id.
    pub id: i64,
    /// Path that answered 404.
    pub path: String,
    /// Times it was asked for.
    pub hits: i32,
    /// Last referrer (no query).
    pub referer: Option<String>,
    /// First time seen (`YYYY-MM-DD HH:MM`).
    pub first_seen: Option<String>,
    /// Last time seen (`YYYY-MM-DD HH:MM`).
    pub last_seen: Option<String>,
}

/// The store's logged addresses whose path contains `search`, by hits (or by last time seen when `by_last`), one
/// page of `per_page`, with the total.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn list(
    store: &StoreId,
    search: &str,
    by_last: bool,
    page: u64,
    per_page: u64,
) -> laravel::Result<(Vec<LoggedPath>, u64)> {
    let store = store.as_str();
    let pattern = like_contains(search);
    let limit = i64::try_from(per_page.clamp(1, 100)).unwrap_or(20);
    let offset = i64::try_from(page.saturating_sub(1)).unwrap_or(0).saturating_mul(limit);
    let rows = db::query!(
        "SELECT id::int8 AS id, path, hits::int4 AS hits, referer,
                to_char(first_seen_at, 'YYYY-MM-DD HH24:MI') AS first_seen,
                to_char(last_seen_at, 'YYYY-MM-DD HH24:MI') AS last_seen
         FROM gp247_front_not_found_log
         WHERE store_id = {store} AND path ILIKE {pattern}::text
         ORDER BY CASE WHEN {by_last}::boolean THEN 0 ELSE hits END DESC, last_seen_at DESC, id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<LoggedPath>()
    .await?;
    let total = db::query!(
        "SELECT COUNT(*) FROM gp247_front_not_found_log WHERE store_id = {store} AND path ILIKE {pattern}::text"
    )
    .select_as::<i64>()
    .await?;
    Ok((rows, u64::try_from(total.first().copied().unwrap_or(0)).unwrap_or(0)))
}

/// Removes one logged address of `store` (`id`), or all of them (`None`); returns how many rows went.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-not-found-log
pub async fn remove(store: &StoreId, id: Option<i64>) -> laravel::Result<u64> {
    let store = store.as_str();
    match id {
        Some(id) => {
            db::query!("DELETE FROM gp247_front_not_found_log WHERE store_id = {store} AND id = {id}")
                .delete()
                .await
        }
        None => {
            db::query!("DELETE FROM gp247_front_not_found_log WHERE store_id = {store}")
                .delete()
                .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_key_is_a_sha1_in_hex() {
        assert_eq!(path_hash("/a"), "2256c6ac80d3eb2693897a53c615c4840981e5aa");
        assert_eq!(path_hash("/a").len(), 40);
    }
}
