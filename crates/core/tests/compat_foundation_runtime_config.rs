//! Feature-Test: store configuration reaches every worker, secrets are encrypted at rest and keys can rotate.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-story US-CMP-config-secret-at-rest
// @aidlc-story US-CMP-secret-decrypt-diagnosable
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache

mod support;

use std::sync::LazyLock;

use gp247_core::CoreConfig;
use gp247_core::compat_foundation::application::config_repository::ConfigEntry;
use gp247_core::compat_foundation::infrastructure::runtime_config::{
    CacheStoreVersion, CoreConfigRepository, FrameworkSecretCipher, diagnostics, repository, rotate_secrets,
};
use gp247_core::kernel::StoreId;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;

static OLD_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
static NEW_KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));

/// Application with only the current secret key (no rotation under way).
fn current_key_only() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", NEW_KEY.as_str())
        .create()
}

/// Application whose configuration secrets use `NEW_KEY`, previously `OLD_KEY`; workers re-check versions on every read.
fn with_keys() -> Application {
    support::configure()
        .with_env("GP247_SECRET_KEY", NEW_KEY.as_str())
        .with_env("GP247_SECRET_PREVIOUS_KEY", OLD_KEY.as_str())
        .with_env("GP247_CONFIG_CHECK_INTERVAL_MS", "0")
        .create()
}

/// Inserts a configuration row of the root store (rolled back with the test).
async fn insert_config(key: &str, value: &str, secret: bool) {
    let security = i32::from(secret);
    db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('gp247_test', {key}, {value}, {security}, '1')")
        .insert()
        .await
        .expect("insert config");
}

/// Raw stored value of a configuration row.
async fn stored_value(key: &str) -> String {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = '1'")
        .scalar::<String>()
        .await
        .expect("select config")
        .expect("config row")
}

/// A second worker process that has not seen any configuration yet.
fn another_worker() -> CoreConfigRepository {
    repository(laravel::config().section::<CoreConfig>())
}

/// An admin's change reaches a worker that already cached the old value, once the change is announced.
#[laravel::test(app = with_keys)]
async fn a_configuration_change_reaches_a_worker_that_cached_the_old_value(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let root = StoreId::root();
    insert_config("gp247_test_tax", "10", false).await;
    let (worker_a, admin) = (another_worker(), another_worker());
    assert_eq!(
        worker_a.get(&root, "gp247_test_tax").await.unwrap().as_deref(),
        Some("10")
    );
    db::query!("UPDATE gp247_admin_config SET value = '8' WHERE key = 'gp247_test_tax' AND store_id = '1'")
        .update()
        .await
        .unwrap();
    assert_eq!(
        worker_a.get(&root, "gp247_test_tax").await.unwrap().as_deref(),
        Some("10"),
        "served from the memo until announced"
    );
    admin.invalidate(&root).await.unwrap();
    assert_eq!(
        worker_a.get(&root, "gp247_test_tax").await.unwrap().as_deref(),
        Some("8")
    );
}

/// A payment or mail password is stored encrypted and comes back in plain text to the code that needs it.
#[laravel::test(app = with_keys)]
async fn a_secret_is_stored_encrypted_and_read_back_in_plain_text(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let repo = laravel::resolve::<CoreConfigRepository>()
        .await
        .expect("config repository");
    insert_config("gp247_test_api_key", &repo.seal("sk_test_51abc").unwrap(), true).await;
    let raw = stored_value("gp247_test_api_key").await;
    assert!(
        !raw.contains("sk_test_51abc"),
        "the database must not hold the secret in clear"
    );
    assert_eq!(
        another_worker()
            .get(&StoreId::root(), "gp247_test_api_key")
            .await
            .unwrap()
            .as_deref(),
        Some("sk_test_51abc")
    );
}

/// A secret written with an unknown key reads as blank instead of breaking the storefront.
#[laravel::test(app = with_keys)]
async fn a_secret_from_an_unknown_key_reads_as_blank_without_breaking_the_page(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let stranger = FrameworkSecretCipher::from_keys(Some(&Encrypter::generate_key(Cipher::Aes256Gcm)), None);
    insert_config("gp247_test_smtp_password", &stranger.encrypt("hunter2").unwrap(), true).await;
    assert_eq!(
        another_worker()
            .get(&StoreId::root(), "gp247_test_smtp_password")
            .await
            .unwrap()
            .as_deref(),
        Some("")
    );
}

/// While a key rotation is under way, a secret still sealed with the previous key keeps working.
#[laravel::test(app = with_keys)]
async fn a_secret_sealed_with_the_previous_key_still_reads_during_a_rotation(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let old = FrameworkSecretCipher::from_keys(Some(&OLD_KEY), None);
    insert_config("gp247_test_old_secret", &old.encrypt("old-secret-value").unwrap(), true).await;
    assert_eq!(
        another_worker()
            .get(&StoreId::root(), "gp247_test_old_secret")
            .await
            .unwrap()
            .as_deref(),
        Some("old-secret-value")
    );
}

/// Rotating the secret key re-encrypts stored secrets only when the operator confirms with --execute.
#[laravel::test(app = with_keys)]
async fn rotating_the_secret_key_re_encrypts_stored_secrets_only_on_execute(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let (old, new, both) = (
        FrameworkSecretCipher::from_keys(Some(&OLD_KEY), None),
        FrameworkSecretCipher::from_keys(Some(&NEW_KEY), None),
        FrameworkSecretCipher::from_keys(Some(&NEW_KEY), Some(&OLD_KEY)),
    );
    insert_config("gp247_test_rotate", &old.encrypt("s3cret").unwrap(), true).await;
    let before = stored_value("gp247_test_rotate").await;

    let dry_run = rotate_secrets(&both, false).await.unwrap();
    assert_eq!((dry_run.rotated, dry_run.skipped, dry_run.unreadable.len()), (1, 0, 0));
    assert_eq!(
        stored_value("gp247_test_rotate").await,
        before,
        "a dry run changes nothing"
    );

    app.command("gp247:secret-rotate --execute")
        .await
        .assert_exit_code(0)
        .assert_error_output_contains("Re-encrypted 1 secret(s)");
    let after = stored_value("gp247_test_rotate").await;
    assert_eq!(new.decrypt(&after).unwrap().0, "s3cret");
    assert!(old.decrypt(&after).is_err());
}

/// The operator gets a fresh secret key from the console.
#[laravel::test(app = with_keys)]
async fn the_operator_can_generate_a_secret_key(app: Application) {
    app.command("gp247:secret-key")
        .await
        .assert_exit_code(0)
        .assert_output_contains("base64:");
}

/// Rotation is refused unless both the new and the old key are set, so nothing is re-encrypted by mistake.
#[laravel::test(app = current_key_only)]
async fn rotating_without_the_previous_key_is_refused(app: Application) {
    app.command("gp247:secret-rotate --execute")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("GP247_SECRET_PREVIOUS_KEY");
}

/// A secret neither key can read is reported by row and left untouched by the rotation.
#[laravel::test(app = with_keys)]
async fn a_secret_neither_key_can_read_is_reported_and_left_untouched_by_the_rotation(app: Application) {
    gp247_core::testing::assert_test_database().await;
    let stranger = FrameworkSecretCipher::from_keys(Some(&Encrypter::generate_key(Cipher::Aes256Gcm)), None);
    let current = FrameworkSecretCipher::from_keys(Some(&NEW_KEY), None);
    insert_config("gp247_test_lost", &stranger.encrypt("x").unwrap(), true).await;
    insert_config("gp247_test_fresh", &current.encrypt("y").unwrap(), true).await;
    let before = stored_value("gp247_test_lost").await;

    let both = FrameworkSecretCipher::from_keys(Some(&NEW_KEY), Some(&OLD_KEY));
    let report = rotate_secrets(&both, true).await.unwrap();
    assert_eq!(report.unreadable, ["1:gp247_test.gp247_test_lost"]);
    assert_eq!((report.rotated, report.current), (0, 1));
    assert_eq!(stored_value("gp247_test_lost").await, before);
    app.command("gp247:secret-rotate")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("Unreadable with both keys (left unchanged): 1:gp247_test.gp247_test_lost");
}

/// An unreadable secret is reported once per row and period, shared by every process through the cache.
#[laravel::test(app = with_keys)]
async fn an_unreadable_secret_is_reported_once_per_period(_app: Application) {
    let entry = ConfigEntry {
        group: "gp247_test".into(),
        key: "gp247_test_report".into(),
        value: "?".into(),
        secret: true,
    };
    let throttle = "gp247:decrypt-report:1:gp247_test.gp247_test_report";
    assert!(!laravel::cache::has(throttle).await.unwrap());
    let diagnostics = diagnostics(laravel::config().section::<CoreConfig>());
    diagnostics.secret_unreadable(&StoreId::root(), &entry, 2).await;
    assert!(
        laravel::cache::has(throttle).await.unwrap(),
        "the next report waits for the period"
    );
    diagnostics.secret_unreadable(&StoreId::root(), &entry, 2).await;
}

/// Announcing a change on a group never seen before starts its version from the current time, so a version
/// that expired from the cache can never come back to a value a worker still holds.
#[laravel::test(app = with_keys)]
async fn a_first_announcement_starts_the_version_from_the_current_time(_app: Application) {
    let before_ms = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let first = CacheStoreVersion.bump("gp247_test:fresh").await.unwrap();
    assert!(first >= before_ms, "{first} < {before_ms}");
    assert_eq!(CacheStoreVersion.bump("gp247_test:fresh").await.unwrap(), first + 1);
    assert_eq!(CacheStoreVersion.current("gp247_test:fresh").await.unwrap(), first + 1);
    assert_eq!(CacheStoreVersion.current("gp247_test:never").await.unwrap(), 0);
}

/// Cache versions start from the application's clock, so a test (or a scheduler) that moves the framework
/// time moves the version start with it.
#[laravel::test(app = support::create)]
async fn a_new_cache_version_starts_at_the_application_time(app: Application) {
    app.travel_to(laravel::time::Timestamp::from_second(1_800_000_000).unwrap());
    assert_eq!(
        CacheStoreVersion.bump("gp247_test:clock").await.unwrap(),
        1_800_000_000_000
    );
}
