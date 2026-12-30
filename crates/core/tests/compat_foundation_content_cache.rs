//! Feature-Test: page content kept in Redis never comes back old, and a Redis that does not answer stops nothing.
//!
//! The Redis of these tests is a store the test makes fail at will; everything else is what the core sets up itself.
// @aidlc-unit compat-foundation
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime

mod support;

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::compat_foundation::application::content_cache;
use laravel::cache::{self, Store};
use laravel::config::cache::StoreConfig;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

const GROUP: &str = "gp247_test:page";
const TTL: Duration = Duration::from_secs(600);

// WHY statics: the application builds the store, and every test runs in a process (nextest) of its own.
/// Whether the stand-in for Redis does not answer.
static DOWN: AtomicBool = AtomicBool::new(false);
/// What it keeps, also while it does not answer.
static KEPT: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// Times the content was read from its source.
static LOADS: AtomicUsize = AtomicUsize::new(0);

/// Times the version of a group was asked for.
static VERSION_READS: AtomicUsize = AtomicUsize::new(0);

/// The stand-in for Redis.
struct Remote;

impl Remote {
    fn with<T>(run: impl FnOnce(&mut HashMap<String, String>) -> T) -> laravel::Result<T> {
        if DOWN.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("connection refused").into());
        }
        Ok(run(KEPT.lock().expect("kept").get_or_insert_default()))
    }
}

impl Store for Remote {
    async fn get(&self, key: &str) -> laravel::Result<Option<String>> {
        if key.contains("gp247:version:") {
            VERSION_READS.fetch_add(1, Ordering::SeqCst);
        }
        Self::with(|kept| kept.get(key).cloned())
    }

    async fn put(&self, key: &str, value: String, _ttl: Duration) -> laravel::Result<()> {
        Self::with(|kept| drop(kept.insert(key.into(), value)))
    }

    async fn add(&self, key: &str, value: String, _ttl: Duration) -> laravel::Result<bool> {
        Self::with(|kept| {
            let free = !kept.contains_key(key);
            kept.entry(key.into()).or_insert(value);
            free
        })
    }

    async fn increment(&self, key: &str, by: i64) -> laravel::Result<Option<i64>> {
        Self::with(|kept| {
            let number = kept.get(key)?.parse::<i64>().ok()? + by;
            kept.insert(key.into(), number.to_string());
            Some(number)
        })
    }

    async fn forget(&self, key: &str) -> laravel::Result<bool> {
        Self::with(|kept| kept.remove(key).is_some())
    }

    async fn flush(&self) -> laravel::Result<()> {
        Self::with(HashMap::clear)
    }
}

/// A site that keeps page content in Redis.
fn with_redis() -> Application {
    support::configure()
        .with_env("GP247_CONTENT_CACHE", "redis")
        .with_config(|config, _| {
            config.cache.add_store("redis", StoreConfig::custom("test-remote"));
            // WHY: the table of the `database` store belongs to the application, not to the core.
            config.cache.add_store("database", StoreConfig::Memory);
        })
        .with_services(|app| {
            app.cache()
                .extend("test-remote", |_app, _definition| async { Ok(Remote) });
        })
        .create()
}

/// Reads the page the way a screen does; `source` is what the database says now.
async fn page(source: &str) -> String {
    let source = source.to_string();
    content_cache::remember(&[GROUP], "gp247_test:page:about", TTL, async move || {
        LOADS.fetch_add(1, Ordering::SeqCst);
        Ok(source)
    })
    .await
    .expect("the page")
}

fn kept_in_redis() -> usize {
    KEPT.lock().expect("kept").as_ref().map_or(0, HashMap::len)
}

/// Content is read once and then comes from Redis; a change is seen at once.
#[laravel::test(app = with_redis)]
async fn content_is_read_once_until_it_changes(_app: Application) {
    CacheStoreVersion.bump(GROUP).await.expect("version");
    assert_eq!((page("one").await, page("two").await), ("one".into(), "one".into()));
    assert_eq!((LOADS.load(Ordering::SeqCst), kept_in_redis()), (1, 1));
    CacheStoreVersion.bump(GROUP).await.expect("version");
    assert_eq!(page("two").await, "two");
}

/// A page changed while Redis does not answer shows its new text, during the outage and after it: what Redis kept from
/// before never comes back.
#[laravel::test(app = with_redis)]
async fn a_change_during_an_outage_is_not_undone_when_redis_returns(app: Application) {
    CacheStoreVersion.bump(GROUP).await.expect("version");
    assert_eq!(page("old").await, "old");

    DOWN.store(true, Ordering::SeqCst);
    assert_eq!(page("old").await, "old", "the page still opens");
    CacheStoreVersion.bump(GROUP).await.expect("a change needs no Redis");
    assert_eq!(page("new").await, "new");

    DOWN.store(false, Ordering::SeqCst);
    app.travel(11.seconds());
    assert_eq!(page("new").await, "new", "the old text is still in Redis");

    DOWN.store(true, Ordering::SeqCst);
    app.travel(1.seconds());
    let loads = LOADS.load(Ordering::SeqCst);
    assert_eq!(
        page("not read").await,
        "new",
        "the copy made during the first outage is the new text"
    );
    assert_eq!(LOADS.load(Ordering::SeqCst), loads);
}

/// Everything that must not be lost or come back old — locks, one-time marks, counters, versions — is not in Redis.
#[laravel::test(app = with_redis)]
async fn only_page_content_is_in_redis(_app: Application) {
    DOWN.store(true, Ordering::SeqCst);
    let once = async || cache::add("gp247_test:once", true, TTL).await.expect("a mark");
    assert_eq!((once().await, once().await), (true, false));
    let lock = cache::lock("gp247_test:money", TTL).expect("a lock");
    assert!(lock.acquire().await.expect("taken"));
    DOWN.store(false, Ordering::SeqCst);
    assert!(!once().await, "the mark still counts when Redis is back");
    assert_eq!(kept_in_redis(), 0);
}

/// A site nobody changed yet, or whose cache was cleared, uses Redis too — without the copies from before.
#[laravel::test(app = with_redis)]
async fn a_cleared_cache_does_not_bring_old_copies_back(app: Application) {
    assert_eq!((page("one").await, page("two").await), ("one".into(), "one".into()));
    assert_eq!(kept_in_redis(), 1);
    cache::flush()
        .await
        .expect("clear the default store, as `cache:clear` does");
    // WHY: a lost version starts again at the current time, in milliseconds.
    app.travel(1.seconds());
    assert_eq!(page("two").await, "two");
}

/// Where the caller could not tell the version, nothing tells an old copy from a new one: none is kept in Redis.
#[laravel::test(app = with_redis)]
async fn content_without_a_version_stays_out_of_redis(_app: Application) {
    let copy = content_cache::remember_at(&[0], "gp247_test:count", TTL, async || Ok(3)).await;
    assert_eq!((copy.expect("a number"), kept_in_redis()), (3, 0));
}

/// Without the setting, content is kept with every other cached value.
#[laravel::test(app = support::create)]
async fn without_redis_content_is_in_the_shared_cache(_app: Application) {
    let version = CacheStoreVersion.bump(GROUP).await.expect("version");
    assert_eq!((page("one").await, page("two").await), ("one".into(), "one".into()));
    let copy = cache::get::<String>(&format!("gp247_test:page:about:{version}")).await;
    assert_eq!(copy.expect("the default store").as_deref(), Some("one"));
}

/// A site that keeps everything in the store that counts the reads.
fn counting() -> Application {
    support::configure()
        .with_config(|config, _| {
            config.cache.add_store("counting", StoreConfig::custom("test-remote"));
            config.cache.default = "counting".into();
        })
        .with_services(|app| {
            app.cache()
                .extend("test-remote", |_app, _definition| async { Ok(Remote) });
        })
        .create()
}

/// A page made of many pieces asks once whether they changed, the next page asks again, and a change made on the way is
/// seen at once.
#[laravel::test(app = counting)]
async fn one_page_asks_for_a_version_once(app: Application) {
    CacheStoreVersion.bump(GROUP).await.expect("version");
    let reads = || VERSION_READS.swap(0, Ordering::SeqCst);
    let three_pieces = async || (page("one").await, page("two").await, page("three").await);
    reads();
    app.scope(async || {
        assert_eq!(three_pieces().await, ("one".into(), "one".into(), "one".into()));
    })
    .await;
    assert_eq!(reads(), 1, "one page");
    app.travel(1.seconds());
    app.scope(async || {
        assert_eq!(page("four").await, "one");
        CacheStoreVersion.bump(GROUP).await.expect("version");
        assert_eq!(page("four").await, "four", "its own change");
    })
    .await;
    assert!(reads() >= 2, "the next page asks again");
}
