//! Feature-Test: the orders of a customer in their account — newest first, page by page, each with its details and how to
//! pay what is still owed — and never an order of somebody else.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-story US-TPL-storefront-plugin-hooks

mod support;

use std::fs;

use gp247_core::testing::extensions::{install_and_activate, scratch_dir};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::checkout::{Browser, CASH, ONLINE, checkout_ready};
use support::customer::customer;
use support::storefront::{ROOT, product};

/// What was bought is in the history and opens with its lines, figures, delivery and note.
#[laravel::test(app = support::checkout::create)]
async fn a_customer_reads_their_orders(app: Application) {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.get("/customer/order-list")
        .await
        .assert_ok()
        .assert_see("storefront-orders-empty");
    ana.add("PRD-mug", "2").await;
    let placed = ana.buy(CASH).await;
    ana.get("/customer/order-list")
        .await
        .assert_see(&placed.id)
        .assert_see("$13.00");
    let detail = ana.get(&format!("/customer/order-detail/{}", placed.id)).await;
    detail
        .assert_ok()
        .assert_see("Mug × 2")
        .assert_see("$13.00")
        .assert_see("1 Main St")
        .assert_see("Standard post")
        .assert_see("Ring twice");
    assert!(!detail.text().contains("/order-pay"), "nothing to pay online");
}

/// An order still to be paid online is paid from the account as well.
#[laravel::test(app = support::checkout::create)]
async fn an_unpaid_order_is_paid_from_the_account(app: Application) {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    let placed = ana.buy(ONLINE).await;
    ana.get(&format!("/customer/order-detail/{}", placed.id))
        .await
        .assert_see("/order-pay")
        .assert_see("$8.00");
}

/// Long histories go page by page, newest first; a page that does not exist shows the last one.
#[laravel::test(app = support::checkout::create)]
async fn a_long_history_goes_page_by_page(app: Application) {
    checkout_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    for n in 1..=13 {
        let order = support::order::order(ROOT, &format!("OD-{n:02}"), 1, &[(&mug, "1", "5")]).await;
        db::query!(
            "UPDATE gp247_shop_order SET customer_id = {id}, created_at = timestamp '2026-01-01' + make_interval(days => {n})
             WHERE id = {order}"
        )
        .update()
        .await
        .expect("order of the customer");
    }
    let mut ana = Browser::of(&app, "ana@example.com").await;
    let first = ana.get("/customer/order-list").await.text();
    assert_eq!(first.matches(r#"data-testid="storefront-orders-row""#).count(), 12);
    assert!(first.find("OD-13").unwrap() < first.find("OD-02").unwrap() && !first.contains("OD-01"));
    let last = ana.get("/customer/order-list?page=2").await.text();
    assert!(last.contains("OD-01") && !last.contains("OD-13"));
    assert!(ana.get("/customer/order-list?page=99").await.text().contains("OD-01"));
}

/// The order of another customer, of a guest, or of nobody is not there; a visitor signs in first.
#[laravel::test(app = support::checkout::create)]
async fn an_order_of_somebody_else_is_not_there(app: Application) {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    customer("bob@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    let hers = ana.buy(CASH).await.id;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    let guests = guest.buy(CASH).await.id;
    let mut bob = Browser::of(&app, "bob@example.com").await;
    for id in [hers.as_str(), guests.as_str(), "OD-nobody"] {
        bob.get(&format!("/customer/order-detail/{id}"))
            .await
            .assert_status(404);
    }
    bob.get("/customer/order-list")
        .await
        .assert_see("storefront-orders-empty");
    guest
        .get(&format!("/customer/order-detail/{hers}"))
        .await
        .assert_status(303);
}

/// The checkout application with a plugin storage of its own.
fn with_plugin_storage() -> Application {
    let root = scratch_dir("gp247-shop-order-plugins");
    let dir = |name: &str| root.join(name).to_string_lossy().into_owned();
    support::checkout::configure()
        .with_env("GP247_PLUGIN_STORAGE", dir("plugins"))
        .with_env("GP247_EXTENSION_STAGING", dir(".staging"))
        .create()
}

/// A plugin adds its part below an order, and the part knows which order it is.
#[laravel::test(app = with_plugin_storage)]
async fn a_plugin_adds_its_part_to_an_order_of_the_customer(app: Application) {
    checkout_ready().await;
    let package = scratch_dir("gp247-shop-order-packages").join("Warranty");
    fs::create_dir_all(package.join("views/hooks")).expect("hooks folder");
    fs::write(
        package.join("views/hooks/shop_order_detail_bottom.html"),
        r#"<p class="warranty">Warranty of {{ order.id }}</p>"#,
    )
    .expect("hook partial");
    let manifest = json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": "Warranty", "configCode": "Other", "name": "Warranty", "version": "1.0",
        "permissions": ["storefront.blocks"]
    });
    fs::write(package.join("gp247.json"), manifest.to_string()).expect("manifest");
    install_and_activate(&package).await.expect("install Warranty");
    product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add("PRD-mug", "1").await;
    let placed = ana.buy(CASH).await;

    ana.get(&format!("/customer/order-detail/{}", placed.id))
        .await
        .assert_ok()
        .assert_see(&format!(r#"<p class="warranty">Warranty of {}</p>"#, placed.id));
}
