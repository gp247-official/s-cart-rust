//! Characterization tests of the per-process runtime caches (configuration, store hosts, translations),
//! run on the production services with the framework's memory cache and clock.
//!
//! They pin the refresh rules — re-check the shared version at most once per interval, reload only when the
//! version moved, keep one memo per store — and the shared version keys, so the services can be
//! restructured without changing them.
// @aidlc-unit compat-foundation
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache

mod support;

use std::sync::LazyLock;
use std::time::Duration;

use gp247_core::CoreConfig;
use gp247_core::compat_foundation::infrastructure::runtime_config::repository;
use gp247_core::compat_foundation::infrastructure::store_context::store_hosts;
use gp247_core::compat_foundation::infrastructure::translations::translations;
use gp247_core::kernel::{Locale, StoreId};
use laravel::cache;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use support::insert_store;

/// Seconds of the instant every test starts at.
const T0: i64 = 1_800_000_000;
const OTHER_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
const SECOND_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";
const THIRD_STORE: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0X";

static OLD_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
static NEW_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));

/// Application re-checking versions at most once a minute, with a current and a previous secret key.
fn one_minute_interval() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", NEW_KEY.as_str())
        .with_env("GP247_SECRET_PREVIOUS_KEY", OLD_KEY.as_str())
        .with_env("GP247_CONFIG_CHECK_INTERVAL_MS", "60000")
        .create()
}

/// Application with no secret key configured.
fn without_key() -> Application {
    support::configure()
        .with_env("GP247_CONFIG_CHECK_INTERVAL_MS", "0")
        .create()
}

/// Moves the framework clock to `T0 + secs`.
fn at(app: &Application, secs: i64) {
    app.travel_to(Timestamp::from_second(T0 + secs).unwrap());
}

/// Moves the shared version of `group` the way another process announcing a change does.
async fn announce(group: &str) {
    cache::increment_or_add(&format!("gp247:version:{group}"), 1, Duration::from_secs(3600))
        .await
        .expect("bump version");
}

/// Inserts a configuration row (rolled back with the test).
async fn insert_config(store: &str, key: &str, value: &str, secret: bool) {
    let security = i32::from(secret);
    db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('gp247_test', {key}, {value}, {security}, {store})")
        .insert()
        .await
        .expect("insert config");
}

/// Changes a configuration row behind the cache's back, as an admin request in another process would.
async fn update_config(store: &str, key: &str, value: &str) {
    db::query!("UPDATE gp247_admin_config SET value = {value} WHERE key = {key} AND store_id = {store}")
        .update()
        .await
        .expect("update config");
}

/// `plain` encrypted with `key` alone, as stored by a process holding that key.
fn sealed(key: &str, plain: &str) -> String {
    Encrypter::new(key, Cipher::Aes256Gcm)
        .unwrap()
        .encrypt_string(plain)
        .unwrap()
}

#[laravel::test(app = one_minute_interval)]
async fn configuration_is_rechecked_only_after_the_interval_and_reloaded_only_once_announced(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let root = StoreId::root();
    insert_config("1", "gp247_test_rate", "10", false).await;
    let worker = repository(laravel::config().section::<CoreConfig>());
    at(&app, 0);
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("10")
    );
    update_config("1", "gp247_test_rate", "8").await;
    at(&app, 61);
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("10"),
        "version unchanged: the rows are not read again"
    );
    repository(laravel::config().section::<CoreConfig>())
        .invalidate(&root)
        .await
        .unwrap();
    at(&app, 90);
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("10"),
        "announced, but the last check was less than an interval ago"
    );
    at(&app, 122);
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("8")
    );
}

#[laravel::test(app = one_minute_interval)]
async fn configuration_memos_are_kept_per_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(OTHER_STORE, "other", "other.test").await;
    let (root, other) = (StoreId::root(), StoreId::parse(OTHER_STORE).unwrap());
    insert_config("1", "gp247_test_rate", "10", false).await;
    insert_config(OTHER_STORE, "gp247_test_rate", "20", false).await;
    let worker = repository(laravel::config().section::<CoreConfig>());
    at(&app, 0);
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("10")
    );
    assert_eq!(
        worker.get(&other, "gp247_test_rate").await.unwrap().as_deref(),
        Some("20")
    );
    update_config("1", "gp247_test_rate", "11").await;
    update_config(OTHER_STORE, "gp247_test_rate", "21").await;
    announce(&format!("config:{OTHER_STORE}")).await;
    at(&app, 61);
    assert_eq!(
        worker.get(&other, "gp247_test_rate").await.unwrap().as_deref(),
        Some("21")
    );
    assert_eq!(
        worker.get(&root, "gp247_test_rate").await.unwrap().as_deref(),
        Some("10"),
        "only the announced store reloads"
    );
}

#[laravel::test(app = one_minute_interval)]
async fn secrets_under_the_current_or_previous_key_are_revealed_and_unreadable_ones_are_blank(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let stranger = Encrypter::generate_key(Cipher::Aes256Gcm);
    insert_config("1", "gp247_test_new", &sealed(&NEW_KEY, "fresh"), true).await;
    insert_config("1", "gp247_test_old", &sealed(&OLD_KEY, "legacy"), true).await;
    insert_config("1", "gp247_test_bad", &sealed(&stranger, "lost"), true).await;
    insert_config("1", "gp247_test_empty", "", true).await;
    insert_config("1", "gp247_test_plain", "visible", false).await;
    let values = repository(laravel::config().section::<CoreConfig>())
        .values(&StoreId::root())
        .await
        .unwrap();
    assert_eq!(values.get("gp247_test_new").map(String::as_str), Some("fresh"));
    assert_eq!(values.get("gp247_test_old").map(String::as_str), Some("legacy"));
    assert_eq!(values.get("gp247_test_bad").map(String::as_str), Some(""));
    assert_eq!(values.get("gp247_test_empty").map(String::as_str), Some(""));
    assert_eq!(values.get("gp247_test_plain").map(String::as_str), Some("visible"));
    assert!(
        cache::has("gp247:decrypt-report:1:gp247_test.gp247_test_bad")
            .await
            .unwrap(),
        "the unreadable row is reported (and throttled) under its own key"
    );
}

#[laravel::test(app = without_key)]
async fn secrets_read_as_blank_when_no_key_is_configured(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_config("1", "gp247_test_secret", &sealed(&NEW_KEY, "hidden"), true).await;
    insert_config("1", "gp247_test_plain", "visible", false).await;
    let values = repository(laravel::config().section::<CoreConfig>())
        .values(&StoreId::root())
        .await
        .unwrap();
    assert_eq!(values.get("gp247_test_secret").map(String::as_str), Some(""));
    assert_eq!(values.get("gp247_test_plain").map(String::as_str), Some("visible"));
    assert!(
        !cache::has("gp247:decrypt-report:1:gp247_test.gp247_test_secret")
            .await
            .unwrap(),
        "a missing key is one error for the store, not one report per row"
    );
}

#[laravel::test(app = one_minute_interval)]
async fn a_new_store_domain_resolves_only_once_announced_and_after_the_interval(app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(OTHER_STORE, "other", "a.test").await;
    let hosts = store_hosts(laravel::config().section::<CoreConfig>());
    at(&app, 0);
    assert_eq!(
        hosts.resolve("a.test", None).await.unwrap(),
        Some(StoreId::parse(OTHER_STORE).unwrap())
    );
    insert_store(SECOND_STORE, "second", "b.test").await;
    at(&app, 61);
    assert_eq!(hosts.resolve("b.test", None).await.unwrap(), None, "not announced yet");
    announce("stores").await;
    at(&app, 90);
    assert_eq!(
        hosts.resolve("b.test", None).await.unwrap(),
        None,
        "checked less than an interval ago"
    );
    at(&app, 122);
    assert_eq!(
        hosts.resolve("b.test", None).await.unwrap(),
        Some(StoreId::parse(SECOND_STORE).unwrap())
    );
}

#[laravel::test(app = one_minute_interval)]
async fn a_domain_claimed_by_two_stores_is_refused_while_others_still_resolve(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    insert_store(OTHER_STORE, "other", "dup.test").await;
    insert_store(SECOND_STORE, "second", "dup.test").await;
    insert_store(THIRD_STORE, "third", "c.test").await;
    let hosts = store_hosts(laravel::config().section::<CoreConfig>());
    assert_eq!(hosts.resolve("dup.test", None).await.unwrap(), None);
    assert_eq!(
        hosts.resolve("c.test", None).await.unwrap(),
        Some(StoreId::parse(THIRD_STORE).unwrap())
    );
}

#[laravel::test(app = one_minute_interval)]
async fn a_translation_edit_is_served_from_the_memo_until_announced_and_due(app: Application) {
    gp247_core::testing::assert_test_database().await;
    db::query!("INSERT INTO gp247_languages (code, text, position, location) VALUES ('gp247_test.cache', 'One', 'gp247_test', 'en')")
        .insert()
        .await
        .unwrap();
    let en = Locale::parse("en").unwrap();
    let store = translations(laravel::config().section::<CoreConfig>());
    at(&app, 0);
    let label = |catalog: &gp247_core::compat_foundation::application::translation::Catalog| {
        catalog.translate(&en, "gp247_test.cache", None, &[])
    };
    assert_eq!(label(&store.refresh().await.unwrap()), "One");
    db::query!("UPDATE gp247_languages SET text = 'Two' WHERE code = 'gp247_test.cache' AND location = 'en'")
        .update()
        .await
        .unwrap();
    at(&app, 61);
    assert_eq!(label(&store.refresh().await.unwrap()), "One", "not announced yet");
    translations(laravel::config().section::<CoreConfig>())
        .invalidate()
        .await
        .unwrap();
    at(&app, 90);
    assert_eq!(
        label(&store.refresh().await.unwrap()),
        "One",
        "checked less than an interval ago"
    );
    assert_eq!(
        label(&store.snapshot()),
        "One",
        "rendering reads the memo, never the database"
    );
    at(&app, 122);
    assert_eq!(label(&store.refresh().await.unwrap()), "Two");
}
