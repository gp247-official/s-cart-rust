//! Feature-Test (app level): the S-Cart binary carries a flat-rate carrier — listed off as it ships, turned on from the
//! extension manager it quotes one rate in the store's fee, free from the store's threshold; a store where it is off
//! gets no rate from it. Its settings screen exists only while it is on and shows the shop's shipping checks.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-adr ADR-shop-shipping-bundled-standard-provider

use std::str::FromStr;

use gp247_core::admin_shell::AdminUser;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::application::lifecycle::ExtensionLifecycle;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::testing::assert_test_database;
use gp247_shipping_standard::CONFIG_KEY;
use gp247_shop::shipping::{Money, RateRequest, ShippingAddress};
use gp247_shop::shop_shipping::application::rate_service::{DisplayCurrency, QuoteScope, quote_with};
use laravel::db;
use laravel::model::create;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;

fn create_app() -> Application {
    app::testing::configure().create()
}

/// Stores `value` for `key` on `store`.
async fn set(store: &str, key: &str, value: &str) {
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ('test', 'test', {key}, {value}, 0, {store}, 0, '')
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"
    )
    .insert()
    .await
    .expect("config");
    let repository =
        laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
            .await
            .expect("repository");
    repository
        .invalidate(&StoreId::parse(store).expect("store"))
        .await
        .expect("invalidate");
}

/// VND base currency and shipping on.
async fn shop() {
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, status, is_base, sort)
         SELECT 'VND', 'VND', 'đ', 1, 0, 1, 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_currency WHERE code = 'VND')"
    )
    .insert()
    .await
    .expect("currency");
    set("0", "use_shipping", "1").await;
}

fn ask(store: &str, declared: &str) -> RateRequest {
    RateRequest {
        store_id: store.into(),
        origin: ShippingAddress::default(),
        destination: ShippingAddress {
            country: "VN".into(),
            province: "Hà Nội".into(),
            ..ShippingAddress::default()
        },
        items: Vec::new(),
        declared_value: Money::parse(declared, "VND"),
        cod_amount: None,
        payment_method: String::new(),
    }
}

fn vnd() -> DisplayCurrency {
    DisplayCurrency {
        code: "VND".into(),
        rate: Decimal::from(1),
        precision: 0,
    }
}

#[laravel::test(app = create_app)]
async fn the_flat_rate_carrier_ships_off_and_quotes_the_store_fee_once_turned_on(_app: Application) {
    assert_test_database().await;
    shop().await;
    let lifecycle = laravel::resolve::<ExtensionLifecycle>().await.expect("lifecycle");
    let entries = catalog(lifecycle.active(), Some(ExtensionGroup::Plugins))
        .await
        .expect("catalog");
    let entry = entries.iter().find(|e| e.key == CONFIG_KEY).expect("listed");
    assert_eq!((entry.tier_label.as_str(), entry.enabled), ("P4", false));
    let off = quote_with(
        &QuoteScope::new("std1"),
        &ask("1", "100"),
        &vnd(),
        lifecycle.active().current().await,
        false,
    )
    .await
    .expect("quote");
    assert!(off.rate(CONFIG_KEY).is_none(), "off as it ships");

    lifecycle
        .set_enabled(ExtensionGroup::Plugins, CONFIG_KEY, None, true, &Actor::cli())
        .await
        .expect("turn on");
    set("0", "fee", "30000").await;
    set("0", "shipping_free", "500000").await;
    let running = lifecycle.active().current().await;
    let below = quote_with(
        &QuoteScope::new("std2"),
        &ask("1", "100000"),
        &vnd(),
        running.clone(),
        false,
    )
    .await
    .expect("quote");
    assert_eq!(
        below.rate(CONFIG_KEY).expect("quoted").display_amount,
        Decimal::from(30_000)
    );
    let above = quote_with(&QuoteScope::new("std3"), &ask("1", "500000"), &vnd(), running, false)
        .await
        .expect("quote");
    assert_eq!(
        above.rate(CONFIG_KEY).expect("quoted").display_amount,
        Decimal::from_str("0").expect("zero")
    );
}

/// An administrator holding the `administrator` role.
async fn administrator() -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role("owner", "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
    admin
}

const SETTINGS: &str = "/gp247_admin/shipping-standard/config";

#[laravel::test(app = create_app)]
async fn the_flat_rate_settings_screen_exists_only_while_the_carrier_is_on(app: Application) {
    assert_test_database().await;
    shop().await;
    let owner = administrator().await;
    app.get(SETTINGS).acting_as(&owner).await.assert_not_found();

    let lifecycle = laravel::resolve::<ExtensionLifecycle>().await.expect("lifecycle");
    lifecycle
        .set_enabled(ExtensionGroup::Plugins, CONFIG_KEY, None, true, &Actor::cli())
        .await
        .expect("turn on");
    let page = app.get(SETTINGS).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_eq!(page.page().component, "shop::shipping/ProviderSettings");
    let shown: Vec<String> = page.page().props["readiness"]
        .as_array()
        .expect("checks")
        .iter()
        .map(|c| c["key"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(shown, ["shipping_enabled", "provider_enabled"]);
    app.post(SETTINGS)
        .acting_as(&owner)
        .json(json!({ "values": { "fee": "45000", "shipping_free": "0" } }))
        .await
        .assert_redirect();
    let running = lifecycle.active().current().await;
    let quote = quote_with(&QuoteScope::new("std4"), &ask("1", "100"), &vnd(), running, false)
        .await
        .expect("quote");
    assert_eq!(
        quote.rate(CONFIG_KEY).expect("quoted").display_amount,
        Decimal::from(0),
        "a threshold of 0 makes shipping free"
    );
}
