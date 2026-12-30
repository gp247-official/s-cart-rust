//! Feature-Test: changing an order status — canceling puts the goods back in stock exactly once, reopening takes them
//! again or is refused when the shop is out of stock, the same status writes nothing, an unknown status is refused,
//! and two simultaneous cancels never give the goods back twice.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-story US-SADM-003
// @aidlc-story US-shop-admin-order-side-effects-durable
// @aidlc-adr ADR-shop-admin-order-status-durable-workflow
// @aidlc-adr ADR-shop-admin-order-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::order::status::{StatusOutcome, change_shipping_status, change_status};
use gp247_shop::shop_admin::domain::order::OrderRule;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, NEW, PROCESSING};
use laravel::db;
use laravel::numeric::Decimal;
use support::create;
use support::order::{ROOT, admin_context, history, order, product, set_config, statuses, stock, stock_returned};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

#[laravel::test(app = create)]
async fn canceling_an_order_puts_its_goods_back_once_and_reopening_takes_them_again() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "SHIRT", "3").await;
    db::query!("UPDATE gp247_shop_product SET sold = 2 WHERE id = {shirt}")
        .update()
        .await
        .unwrap();
    let id = order(ROOT, "OD-CANCEL", NEW, &[(&shirt, "2", "10")]).await;
    let owner = admin_context(ROOT);

    let changed = change_status(&owner, &id, CANCELED, None).await.unwrap().unwrap();
    assert!(matches!(changed, StatusOutcome::Changed { .. }));
    assert_eq!(stock(&shirt).await, (d("5"), d("0")));
    assert!(stock_returned(&id).await);

    change_status(&owner, &id, PROCESSING, None).await.unwrap().unwrap();
    assert_eq!(stock(&shirt).await, (d("3"), d("2")));
    assert!(!stock_returned(&id).await);

    change_status(&owner, &id, CANCELED, None).await.unwrap().unwrap();
    change_status(&owner, &id, CANCELED, None).await.unwrap().unwrap();
    assert_eq!(
        stock(&shirt).await,
        (d("5"), d("0")),
        "a second cancel gives nothing back"
    );
    assert_eq!(
        history(&id).await,
        vec![
            "Change <b>status</b> from '1' to '4'",
            "Change <b>status</b> from '4' to '2'",
            "Change <b>status</b> from '2' to '4'",
        ]
    );
}

#[laravel::test(app = create)]
async fn reopening_a_canceled_order_is_refused_when_the_shop_is_out_of_stock() {
    assert_test_database().await;
    statuses().await;
    // WHY GLOBAL: the shop seeds these switches there, never on the store itself.
    set_config("0", "product_stock", "1").await;
    set_config("0", "product_buy_out_of_stock", "0").await;
    let shirt = product(ROOT, "SCARCE", "5").await;
    let hat = product(ROOT, "HAT", "5").await;
    let id = order(ROOT, "OD-REOPEN", NEW, &[(&hat, "1", "5"), (&shirt, "2", "10")]).await;
    let owner = admin_context(ROOT);
    change_status(&owner, &id, CANCELED, None).await.unwrap().unwrap();
    db::query!("UPDATE gp247_shop_product SET stock = 1 WHERE id = {shirt}")
        .update()
        .await
        .unwrap();

    let refused = change_status(&owner, &id, PROCESSING, None).await.unwrap();

    assert_eq!(refused, Err(OrderRule::ReopenBlockedStock));
    assert_eq!(support::order::status(&id).await, Some(CANCELED));
    assert!(stock_returned(&id).await);
    assert_eq!(stock(&hat).await.0, d("6"), "nothing was taken from the other line");
    assert_eq!(stock(&shirt).await.0, d("1"));
}

#[laravel::test(app = create)]
async fn the_same_status_writes_nothing_and_an_unknown_status_is_refused() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "SAME", "5").await;
    let id = order(ROOT, "OD-SAME", NEW, &[(&shirt, "1", "10")]).await;
    let owner = admin_context(ROOT);

    assert_eq!(
        change_status(&owner, &id, NEW, None).await.unwrap(),
        Ok(StatusOutcome::Unchanged)
    );
    assert_eq!(
        change_status(&owner, &id, 99, None).await.unwrap(),
        Err(OrderRule::UnknownStatus)
    );
    assert!(history(&id).await.is_empty());
    assert!(
        change_status(&admin_context("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B"), &id, CANCELED, None)
            .await
            .is_err(),
        "another store's order is not found"
    );
    assert_eq!(support::order::status(&id).await, Some(NEW));
}

#[laravel::test(app = create)]
async fn two_simultaneous_cancels_give_the_goods_back_once() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "RACE", "0").await;
    let id = order(ROOT, "OD-RACE", NEW, &[(&shirt, "2", "10")]).await;
    let owner = admin_context(ROOT);

    let (first, second) = laravel::task::join!(
        change_status(&owner, &id, CANCELED, None),
        change_status(&owner, &id, CANCELED, None)
    );

    let outcomes = [first.unwrap().unwrap(), second.unwrap().unwrap()];
    assert_eq!(outcomes.iter().filter(|o| **o == StatusOutcome::Unchanged).count(), 1);
    assert_eq!(stock(&shirt).await.0, d("2"));
}

#[laravel::test(app = create)]
async fn an_administrator_sets_the_shipping_status_by_hand_with_a_history_line() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "SHIP", "5").await;
    let id = order(ROOT, "OD-SHIP", NEW, &[(&shirt, "1", "10")]).await;
    let owner = admin_context(ROOT);

    assert_eq!(change_shipping_status(&owner, &id, 2).await.unwrap(), Ok(true));
    assert_eq!(change_shipping_status(&owner, &id, 2).await.unwrap(), Ok(false));
    assert_eq!(
        change_shipping_status(&owner, &id, 42).await.unwrap(),
        Err(OrderRule::UnknownStatus)
    );
    assert_eq!(
        history(&id).await,
        vec!["Change <b>shipping_status</b> from '1' to '2'"]
    );
}
