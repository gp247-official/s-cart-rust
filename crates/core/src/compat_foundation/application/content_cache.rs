//! Shared copies of page content: values that can be built again and may be kept in Redis
//! (ADR-installer-deploy-redis-optional-at-runtime).
//!
//! Every other cached value belongs in the default store: locks, one-time marks, counters and password links do harm when
//! they are lost or come back old, and a Redis that stopped answering for a while does bring old values back. Content is
//! safe there because its key carries the version of the groups it depends on, and that version lives in the default store.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache

use std::future::Future;
use std::time::Duration;

use laravel::cache::{self, Repository};
use laravel::config::cache::{Cache, StoreConfig};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::cache_version::CacheStoreVersion;
use crate::compat_foundation::infrastructure::provider::CoreConfig;

/// Name of the cache store holding page content: Redis, or the database while Redis does not answer.
const CONTENT_STORE: &str = "gp247_content";
/// Name of the framework's store that is Redis alone.
const REDIS_STORE: &str = "redis";
/// Value of `GP247_CONTENT_CACHE` that turns Redis on.
const REDIS: &str = "redis";

/// Declares the store of page content.
pub(crate) fn configure(cache: &mut Cache) {
    cache.add_store(CONTENT_STORE, StoreConfig::failover([REDIS_STORE, "database"]));
}

/// Whether `GP247_CONTENT_CACHE` (`setting`) keeps page content in Redis.
fn names_redis(setting: &str) -> bool {
    setting.trim().eq_ignore_ascii_case(REDIS)
}

/// Whether page content of this site is kept in Redis.
///
/// AI-DLC: unit compat-foundation · story US-installer-deploy-zero-downtime-upgrade
pub fn uses_redis() -> bool {
    names_redis(&laravel::config().section::<CoreConfig>().content_cache)
}

/// The Redis that keeps page content, without the store that stands in for it: what a health check asks.
///
/// # Errors
///
/// The application removed the framework's `redis` store.
pub(crate) fn redis() -> laravel::Result<Repository> {
    cache::store(REDIS_STORE)
}

/// The store everything else is kept in.
///
/// # Errors
///
/// `CACHE_STORE` names a store nobody declared.
pub(crate) fn default_store() -> laravel::Result<Repository> {
    cache::store(&laravel::config().cache.default)
}

/// Where a copy marked with `versions` is kept.
fn repository(versions: &[u64]) -> laravel::Result<Repository> {
    // WHY not Redis for version 0: it means the version is not known, so nothing tells an old copy apart.
    if uses_redis() && !versions.contains(&0) {
        cache::store(CONTENT_STORE)
    } else {
        default_store()
    }
}

/// Key of the copy of `key` made at `versions`.
fn versioned(key: &str, versions: &[u64]) -> String {
    let versions: Vec<String> = versions.iter().map(u64::to_string).collect();
    format!("{key}:{}", versions.join("."))
}

/// The value of `key`, read with `load` when no process did since one of `groups` changed; kept for `ttl` at most.
///
/// Parameters: `groups` — the version groups the value depends on; bump one ([`CacheStoreVersion::bump`]) to have the
/// value read again. `key` — names the value and everything it varies by, without a version.
///
/// # Errors
///
/// Failures of `load`, or of the cache.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub async fn remember<T, F, Fut>(groups: &[&str], key: &str, ttl: Duration, load: F) -> laravel::Result<T>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    match versions_of(groups).await {
        Some(versions) => remember_at(&versions, key, ttl, load).await,
        None => load().await,
    }
}

/// Like [`remember`] for a number or a text nobody should wait for: after `fresh` the kept value is still used at once and
/// read again behind the request, by one process. After `ttl`, or when a group changed, it is read before it is used.
///
/// # Errors
///
/// Failures of `load` when its value is waited for, or of the cache. A failure behind the request is reported.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub async fn remember_flexible<T, F, Fut>(
    groups: &[&str],
    key: &str,
    fresh: Duration,
    ttl: Duration,
    load: F,
) -> laravel::Result<T>
where
    T: Serialize + DeserializeOwned + Send + 'static,
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = laravel::Result<T>> + Send + 'static,
{
    match versions_of(groups).await {
        Some(versions) => {
            repository(&versions)?
                .flexible(&versioned(key, &versions), fresh, ttl, load)
                .await
        }
        None => load().await,
    }
}

/// The versions of `groups`; `None` when one cannot be read, and then nothing may be copied: it could be an old value. The
/// failure is logged where it happened.
async fn versions_of(groups: &[&str]) -> Option<Vec<u64>> {
    let mut versions = Vec::with_capacity(groups.len());
    for group in groups {
        versions.push(CacheStoreVersion.current_or_start(group).await.ok()?);
    }
    Some(versions)
}

/// Like [`remember`] for content that may not exist: what is missing is looked up again, not remembered. The keys come from
/// addresses, and anybody can make up addresses without end, each of which would leave a copy of "nothing" behind.
///
/// # Errors
///
/// Failures of `load`, or of the cache.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub async fn remember_found<T, F, Fut>(groups: &[&str], key: &str, ttl: Duration, load: F) -> laravel::Result<Option<T>>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<Option<T>>>,
{
    let Some(versions) = versions_of(groups).await else {
        return load().await;
    };
    let (copies, key) = (repository(&versions)?, versioned(key, &versions));
    if let Some(kept) = copies.get::<T>(&key).await? {
        return Ok(Some(kept));
    }
    let found = load().await?;
    if let Some(content) = &found {
        copies.put(&key, content, ttl).await?;
    }
    Ok(found)
}

/// Like [`remember`], for a caller that already read the versions and must not mix two of them.
///
/// # Errors
///
/// Failures of `load`, or of the cache.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub async fn remember_at<T, F, Fut>(versions: &[u64], key: &str, ttl: Duration, load: F) -> laravel::Result<T>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    repository(versions)?
        .remember(&versioned(key, versions), ttl, load)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_changes_with_every_version_it_depends_on() {
        assert_eq!(versioned("page:about", &[7, 12]), "page:about:7.12");
        assert_ne!(versioned("page", &[7, 12]), versioned("page", &[71, 2]));
    }

    #[test]
    fn redis_is_used_only_when_named() {
        assert!(names_redis("redis") && names_redis(" Redis "));
        for other in ["", "database", "memory", "rediss"] {
            assert!(!names_redis(other), "{other}");
        }
    }
}
