//! Feature-Test: one source tells every payment plugin which store settings still stop shoppers from paying with it —
//! the payment step switched off, the plugin not switched on for the store — with the store value winning over the
//! global one and an external service judged by whether it runs for the store.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-plugin-readiness-check

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::settings::readiness;
use gp247_shop::payment_request::domain::readiness::{CheckState, Fix};
use laravel::db;
use laravel::testing::prelude::*;
use support::payment::{SERVICE_KEY, create_app, nothing, with_service};

/// Stores `value` for `key` in `group` of `store`.
async fn set(group: &str, key: &str, store: &str, value: &str) {
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ({group}, 'test', {key}, {value}, 0, {store}, 0, '')
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"
    )
    .insert()
    .await
    .expect("config row");
}

fn states(checks: &[gp247_shop::payment_request::domain::readiness::Check]) -> Vec<(&str, CheckState)> {
    checks.iter().map(|c| (c.key, c.state)).collect()
}

#[laravel::test(app = create_app)]
async fn the_payment_step_switched_off_is_an_error_with_where_to_fix_it(_app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    set("Order", "use_payment", StoreId::GLOBAL, "0").await;

    let checks = readiness(&root, None, &nothing()).await.unwrap();
    assert_eq!(states(&checks), vec![("payment_enabled", CheckState::Error)]);
    assert_eq!(checks[0].fix, Some(Fix::OrderSettings));

    set("Order", "use_payment", StoreId::ROOT, "1").await;
    let checks = readiness(&root, None, &nothing()).await.unwrap();
    assert_eq!(
        states(&checks),
        vec![("payment_enabled", CheckState::Ok)],
        "the store value wins"
    );
}

#[laravel::test(app = create_app)]
async fn a_plugin_not_switched_on_for_the_store_is_reported(_app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    set("Order", "use_payment", StoreId::GLOBAL, "1").await;

    let off = readiness(&root, Some("CashPayment"), &nothing()).await.unwrap();
    assert_eq!(
        states(&off),
        vec![
            ("payment_enabled", CheckState::Ok),
            ("provider_enabled", CheckState::Error)
        ]
    );
    assert_eq!(off[1].fix, Some(Fix::Plugins));

    set("Plugins", "CashPayment", StoreId::GLOBAL, "1").await;
    let on = readiness(&root, Some("CashPayment"), &nothing()).await.unwrap();
    assert_eq!(states(&on)[1], ("provider_enabled", CheckState::Ok));

    let service = readiness(&root, Some(SERVICE_KEY), &with_service(&["collect"]))
        .await
        .unwrap();
    assert_eq!(
        states(&service)[1],
        ("provider_enabled", CheckState::Ok),
        "a running service is on for the store"
    );
}

#[laravel::test(app = create_app)]
async fn the_seed_switches_the_payment_step_on_once_and_keeps_what_the_owner_changed(_app: Application) {
    assert_test_database().await;
    use gp247_shop::payment_request::infrastructure::seed::seed_payment_request;

    let first = seed_payment_request().await.unwrap();
    assert_eq!((first.permissions, first.config), (2, 1));
    assert!(first.translations > 0);
    let root = StoreId::root();
    let on = readiness(&root, None, &nothing()).await.unwrap();
    assert_eq!(states(&on), vec![("payment_enabled", CheckState::Ok)]);

    set("gp247_cart", "use_payment", StoreId::GLOBAL, "0").await;
    let again = seed_payment_request().await.unwrap();
    assert_eq!((again.permissions, again.config, again.translations), (0, 0, 0));
    let off = readiness(&root, None, &nothing()).await.unwrap();
    assert_eq!(
        states(&off),
        vec![("payment_enabled", CheckState::Error)],
        "the owner's choice survives"
    );
}
