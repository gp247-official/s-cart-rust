//! Feature-Test: stock moves atomically — the last unit goes to one order only, a shop that tracks stock
//! does not sell what it does not have, a build product moves all of its components or none, and returned
//! stock never drives the sold counter below zero.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-atomic-stock-movement
// @aidlc-story US-CMP-stock-zero-not-for-sale
// @aidlc-adr ADR-compat-foundation-framework-first

mod support;

use gp247_core::kernel::StoreId;
use gp247_shop::compat_foundation::application::stock::{return_stock, sale_settings, take_stock};
use gp247_shop::compat_foundation::domain::stock_policy::SaleSettings;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

/// Settings of a shop that tracks stock and refuses to sell beyond it.
fn tracked() -> SaleSettings {
    SaleSettings {
        show_price: true,
        preorder: false,
        sell_out_of_stock: false,
        manage_stock: true,
    }
}

/// Decimal from text.
fn d(text: &str) -> Decimal {
    text.parse().expect("decimal")
}

/// Inserts a product of the root store with `stock` on hand and `sold` already sold (rolled back with the test).
async fn product(id: &str, kind: i16, stock: &str, sold: &str) {
    let (stock, sold) = (d(stock), d(sold));
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, kind, stock, sold, status) VALUES ({id}, {id}, {id}, {kind}, {stock}, {sold}, 1)"
    )
    .insert()
    .await
    .expect("insert product");
}

/// Makes `component` part of the build product `build`, `quantity` per unit sold.
async fn component(build: &str, component: &str, quantity: &str) {
    let quantity = d(quantity);
    db::query!("INSERT INTO gp247_shop_product_build (build_id, product_id, quantity) VALUES ({build}, {component}, {quantity})")
        .insert()
        .await
        .expect("insert build component");
}

/// Stock on hand and sold counter of a product, as stored (two decimals).
async fn levels(id: &str) -> (String, String) {
    db::query!("SELECT stock::text, sold::text FROM gp247_shop_product WHERE id = {id}")
        .select_one_as()
        .await
        .expect("select product")
        .expect("product row")
}

/// Two orders for the last unit: the first takes it, the second is refused and nothing goes negative.
#[laravel::test(app = support::create)]
async fn when_two_orders_want_the_last_unit_only_one_gets_it(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-LAST", 0, "1", "0").await;

    assert!(take_stock("P-LAST", &d("1"), &tracked()).await.unwrap());
    assert!(!take_stock("P-LAST", &d("1"), &tracked()).await.unwrap());
    assert_eq!(levels("P-LAST").await, ("0.00".into(), "1.00".into()));
}

/// The sale rules come from the store's settings; with stock tracked an empty product cannot be taken,
/// while a shop that sells beyond its stock lets the stock go negative.
#[laravel::test(app = support::create)]
async fn an_out_of_stock_product_is_refused_only_when_the_shop_tracks_stock(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    for (key, value) in [
        ("product_price", "1"),
        ("product_stock", "1"),
        ("product_buy_out_of_stock", "0"),
    ] {
        db::query!("INSERT INTO gp247_admin_config (code, key, value, security, store_id) VALUES ('product_config', {key}, {value}, 0, '1')")
            .insert()
            .await
            .expect("insert config");
    }
    product("P-EMPTY", 0, "0", "4").await;

    let settings = sale_settings(&StoreId::root()).await.unwrap();
    assert_eq!(settings, tracked());
    assert!(!take_stock("P-EMPTY", &d("1"), &settings).await.unwrap());
    assert_eq!(levels("P-EMPTY").await, ("0.00".into(), "4.00".into()));

    let oversell = SaleSettings {
        sell_out_of_stock: true,
        ..settings
    };
    assert!(take_stock("P-EMPTY", &d("2"), &oversell).await.unwrap());
    assert_eq!(levels("P-EMPTY").await, ("-2.00".into(), "6.00".into()));
}

/// Selling a build product takes the product and quantity × each component in one step.
#[laravel::test(app = support::create)]
async fn selling_a_build_product_takes_each_component_times_the_quantity(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-KIT", 1, "5", "0").await;
    product("P-BOLT", 0, "10", "0").await;
    product("P-NUT", 0, "10", "0").await;
    component("P-KIT", "P-BOLT", "2").await;
    component("P-KIT", "P-NUT", "4").await;

    assert!(take_stock("P-KIT", &d("2"), &tracked()).await.unwrap());
    assert_eq!(levels("P-KIT").await, ("3.00".into(), "2.00".into()));
    assert_eq!(levels("P-BOLT").await, ("6.00".into(), "4.00".into()));
    assert_eq!(levels("P-NUT").await, ("2.00".into(), "8.00".into()));
}

/// One component short of stock leaves the build product and every other component untouched.
#[laravel::test(app = support::create)]
async fn a_build_product_with_one_short_component_moves_nothing(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-KIT", 1, "5", "0").await;
    product("P-BOLT", 0, "10", "0").await;
    product("P-NUT", 0, "3", "0").await;
    component("P-KIT", "P-BOLT", "2").await;
    component("P-KIT", "P-NUT", "4").await;

    assert!(!take_stock("P-KIT", &d("1"), &tracked()).await.unwrap());
    assert_eq!(levels("P-KIT").await, ("5.00".into(), "0.00".into()));
    assert_eq!(levels("P-BOLT").await, ("10.00".into(), "0.00".into()));
    assert_eq!(levels("P-NUT").await, ("3.00".into(), "0.00".into()));
}

/// Returning more than was recorded as sold puts the stock back but stops the sold counter at zero;
/// returning an unknown product reports it and changes nothing.
#[laravel::test(app = support::create)]
async fn returning_stock_never_makes_the_sold_counter_negative(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-BACK", 0, "2", "1").await;

    assert!(return_stock("P-BACK", &d("3")).await.unwrap());
    assert_eq!(levels("P-BACK").await, ("5.00".into(), "0.00".into()));
    assert!(!return_stock("P-MISSING", &d("1")).await.unwrap());
}

/// A build row left behind by a deleted component is skipped, as in PHP: the build and its other
/// components still sell and come back on a return.
#[laravel::test(app = support::create)]
async fn a_build_product_still_sells_when_one_of_its_components_was_deleted(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-KIT", 1, "5", "0").await;
    product("P-BOLT", 0, "10", "0").await;
    component("P-KIT", "P-BOLT", "2").await;
    component("P-KIT", "P-GONE", "1").await;

    assert!(take_stock("P-KIT", &d("1"), &tracked()).await.unwrap());
    assert_eq!(levels("P-BOLT").await, ("8.00".into(), "2.00".into()));
    assert!(return_stock("P-KIT", &d("1")).await.unwrap());
    assert_eq!(levels("P-KIT").await, ("5.00".into(), "0.00".into()));
    assert_eq!(levels("P-BOLT").await, ("10.00".into(), "0.00".into()));
}

/// A quantity of zero, a negative quantity or one finer than a cent is refused before anything moves.
#[laravel::test(app = support::create)]
async fn a_stock_movement_needs_a_positive_quantity_in_cents(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    product("P-QTY", 0, "5", "0").await;

    for bad in ["0", "-5", "0.005"] {
        assert!(take_stock("P-QTY", &d(bad), &tracked()).await.is_err(), "take {bad}");
        assert!(return_stock("P-QTY", &d(bad)).await.is_err(), "return {bad}");
    }
    assert_eq!(levels("P-QTY").await, ("5.00".into(), "0.00".into()));
}

/// Stock and sold counters left empty (NULL) by an import count as zero instead of blocking the product.
#[laravel::test(app = support::create)]
async fn empty_stock_counters_count_as_zero(_app: Application) {
    gp247_core::testing::assert_test_database().await;
    db::query!("INSERT INTO gp247_shop_product (id, sku, alias, kind, stock, sold, status) VALUES ('P-NULL', 'P-NULL', 'p-null', NULL, NULL, NULL, 1)")
        .insert()
        .await
        .expect("insert product");

    assert!(
        !take_stock("P-NULL", &d("1"), &tracked()).await.unwrap(),
        "nothing on hand"
    );
    assert!(return_stock("P-NULL", &d("2")).await.unwrap());
    assert_eq!(levels("P-NULL").await, ("2.00".into(), "0.00".into()));
    assert!(take_stock("P-NULL", &d("1"), &tracked()).await.unwrap());
    assert_eq!(levels("P-NULL").await, ("1.00".into(), "1.00".into()));
}
