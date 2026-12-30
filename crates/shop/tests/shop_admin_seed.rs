//! Feature-Test: installing the shop catalog adds the product switches of the shop configuration with the S-Cart
//! defaults, the product form reads them, and seeding again never overwrites what the owner changed.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-tag-config
// @aidlc-story US-SADM-money-input-currency-hint
// @aidlc-adr ADR-shop-admin-product-field-gates

mod support;

use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::currency::base_currency_code;
use gp247_shop::compat_foundation::infrastructure::currency_seed::seed_currencies;
use gp247_shop::shop_admin::application::gates::product_gates;
use gp247_shop::shop_admin::domain::field_gates::GatedField;
use gp247_shop::shop_admin::infrastructure::seed::seed_shop_admin;
use laravel::db;
use laravel::testing::prelude::*;

/// Value of a site-wide configuration key.
async fn global_value(key: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = '0'")
        .select_as::<String>()
        .await
        .expect("select config")
        .into_iter()
        .next()
}

/// A fresh shop gets every product switch on, the price required and whole-number quantities.
#[laravel::test(app = support::create)]
async fn a_fresh_shop_gets_the_product_switches_with_the_s_cart_defaults(app: Application) {
    gp247_core::testing::assert_test_database().await;
    app.command("gp247:seed-shop-admin").await.assert_exit_code(0);
    assert_eq!(global_value("product_stock").await.as_deref(), Some("1"));
    assert_eq!(global_value("product_price_required").await.as_deref(), Some("1"));
    assert_eq!(global_value("product_tags").await.as_deref(), Some("1"));
    assert_eq!(global_value("product_qty_decimal").await.as_deref(), Some("0"));
    assert_eq!(global_value("product_tax").await.as_deref(), Some("auto"));

    let gates = product_gates(&StoreId::root()).await.unwrap();
    assert!(GatedField::ALL.iter().all(|field| gates.enabled(*field)));
    assert!(gates.required(GatedField::Price));
    assert!(!gates.required(GatedField::Cost));
    assert!(gates.kinds_enabled() && !gates.decimal_quantities());
}

/// Seeding again adds nothing and keeps a switch the owner turned off.
#[laravel::test(app = support::create)]
async fn seeding_again_keeps_a_switch_the_owner_turned_off(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    let first = seed_shop_admin().await.unwrap();
    assert!(first.config >= 32 && first.translations > 0);
    db::query!("UPDATE gp247_admin_config SET value = '0' WHERE key = 'product_tags' AND store_id = '0'")
        .update()
        .await
        .unwrap();
    let again = seed_shop_admin().await.unwrap();
    assert_eq!((again.config, again.translations), (0, 0));
    assert_eq!(global_value("product_tags").await.as_deref(), Some("0"));
}

/// A store's own value of a switch overrides the site-wide one for that store's products only.
#[laravel::test(app = support::create)]
async fn a_store_value_overrides_the_site_wide_switch_for_that_store(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    seed_shop_admin().await.unwrap();
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, store_id, sort)
         VALUES ('gp247_cart', 'product_config_attribute', 'product_cost', '0', '1', 0)"
    )
    .update()
    .await
    .unwrap();
    laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
        .await
        .unwrap()
        .invalidate(&StoreId::root())
        .await
        .unwrap();
    assert!(!product_gates(&StoreId::root()).await.unwrap().enabled(GatedField::Cost));
    assert!(
        product_gates(&StoreId::global())
            .await
            .unwrap()
            .enabled(GatedField::Cost)
    );
}

/// Money fields of the product form are labelled with the currency flagged as base, and with nothing before any
/// currency exists.
#[laravel::test(app = support::create)]
async fn money_fields_name_the_base_currency(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    assert_eq!(base_currency_code().await.unwrap(), None);
    seed_currencies().await.unwrap();
    assert_eq!(base_currency_code().await.unwrap().as_deref(), Some("USD"));
}
