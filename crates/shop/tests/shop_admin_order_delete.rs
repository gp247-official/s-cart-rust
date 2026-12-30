//! Feature-Test: deleting an order — refused while money was recorded, the goods left or a carrier shipment still
//! runs; otherwise the goods come back once, the lines and totals go, and the history stays with a last
//! "Order deleted" line.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-delete-money-guard
// @aidlc-story US-SADM-order-cancel-restock
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards
// @aidlc-adr ADR-shop-admin-order-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::order::remove::delete_order;
use gp247_shop::shop_admin::application::order::status::change_status;
use gp247_shop::shop_admin::domain::order::OrderRule;
use gp247_shop::shop_admin::domain::order::guards::DeleteBlock;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, NEW};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::prelude::ToSpan;
use support::create;
use support::order::{ROOT, admin_context, history, order, product, statuses, stock};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

async fn lines(id: &str) -> i64 {
    db::query!("SELECT count(*) FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

#[laravel::test(app = create)]
async fn an_order_without_money_or_goods_out_is_deleted_its_goods_return_and_its_history_stays() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "DEL", "3").await;
    let id = order(ROOT, "OD-DEL", NEW, &[(&shirt, "2", "10")]).await;

    delete_order(&admin_context(ROOT), &id).await.unwrap().unwrap();

    assert_eq!(support::order::status(&id).await, None);
    assert_eq!(lines(&id).await, 0);
    assert_eq!(stock(&shirt).await.0, d("5"));
    assert_eq!(history(&id).await, vec!["Order deleted"]);
}

#[laravel::test(app = create)]
async fn deleting_a_canceled_order_does_not_give_the_goods_back_twice() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "DEL2", "3").await;
    let id = order(ROOT, "OD-DEL2", NEW, &[(&shirt, "2", "10")]).await;
    change_status(&admin_context(ROOT), &id, CANCELED, None)
        .await
        .unwrap()
        .unwrap();

    delete_order(&admin_context(ROOT), &id).await.unwrap().unwrap();

    assert_eq!(stock(&shirt).await.0, d("5"));
    assert_eq!(history(&id).await.last().map(String::as_str), Some("Order deleted"));
}

#[laravel::test(app = create)]
async fn money_goods_on_their_way_or_a_running_shipment_block_a_delete() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "DEL3", "3").await;
    let owner = admin_context(ROOT);

    let paid = order(ROOT, "OD-PAID", NEW, &[(&shirt, "1", "10")]).await;
    db::query!(
        "INSERT INTO gp247_shop_order_transaction (id, order_id, type, amount, amount_base, deleted_at) VALUES ('TX-1', {paid}, 'refund', 1, 1, LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .unwrap();
    assert_eq!(
        delete_order(&owner, &paid).await.unwrap(),
        Err(OrderRule::DeleteBlocked(DeleteBlock::HasMoney))
    );

    let sent = order(ROOT, "OD-SENT", NEW, &[(&shirt, "1", "10")]).await;
    db::query!("UPDATE gp247_shop_order SET shipping_status = 2 WHERE id = {sent}")
        .update()
        .await
        .unwrap();
    assert_eq!(
        delete_order(&owner, &sent).await.unwrap(),
        Err(OrderRule::DeleteBlocked(DeleteBlock::HasShipped))
    );

    let booked = order(ROOT, "OD-BOOKED", NEW, &[(&shirt, "1", "10")]).await;
    db::query!(
        "INSERT INTO gp247_shop_shipment (id, order_id, plugin_key, status, store_id, created_at, updated_at) VALUES ('SHP-1', {booked}, 'manual', 'in_transit', '1', LOCALTIMESTAMP(0), LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .unwrap();
    assert_eq!(
        delete_order(&owner, &booked).await.unwrap(),
        Err(OrderRule::DeleteBlocked(DeleteBlock::ActiveShipment))
    );

    for id in [&paid, &sent, &booked] {
        assert_eq!(support::order::status(id).await, Some(NEW));
        assert!(history(id).await.is_empty());
    }
    assert_eq!(stock(&shirt).await.0, d("3"));
}

#[laravel::test(app = create)]
async fn an_open_payment_request_blocks_a_delete() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "DEL4", "3").await;
    let id = order(ROOT, "OD-REQ", NEW, &[(&shirt, "1", "10")]).await;
    db::query!(
        "INSERT INTO gp247_payment_request (direction, amount, currency, settled_amount, status, purpose, subject_type, subject_id, store_id, created_at, updated_at)
         VALUES ('in', 10, 'USD', 0, 'open', 'order.balance', 'shop_order', {id}, '1', LOCALTIMESTAMP(0), LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .unwrap();

    assert_eq!(
        delete_order(&admin_context(ROOT), &id).await.unwrap(),
        Err(OrderRule::DeleteBlocked(DeleteBlock::OpenPaymentRequest))
    );
    assert_eq!(support::order::status(&id).await, Some(NEW));
}

#[laravel::test(app = create)]
async fn no_write_reaches_an_order_of_another_store() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "OTHER", "3").await;
    let id = order(ROOT, "OD-OTHER", NEW, &[(&shirt, "1", "10")]).await;
    let other = admin_context("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B");
    let entry = gp247_shop::shop_admin::application::order::ledger::Entry {
        kind: gp247_shop::shop_admin::domain::order::ledger::EntryKind::Payment,
        amount: d("1"),
        method: None,
        reference: None,
        paid_at: None,
        note: None,
        source: gp247_shop::shop_admin::application::order::ledger::Source::Manual,
        history: None,
    };

    assert!(delete_order(&other, &id).await.is_err());
    assert!(
        gp247_shop::shop_admin::application::order::ledger::record_by_hand(&other, &id, entry)
            .await
            .is_err()
    );
    assert!(
        gp247_shop::shop_admin::application::order::status::change_shipping_status(&other, &id, 2)
            .await
            .is_err()
    );
    assert!(
        gp247_shop::shop_admin::application::order::effects::retry(&other.store, &id, 1)
            .await
            .is_err(),
        "an effect of another store's order is not found"
    );
    assert_eq!(support::order::status(&id).await, Some(NEW));
    assert!(history(&id).await.is_empty());
}

/// An order whose customer was just sent to a payment page stays, though its request is closed: the money may still come. A
/// day later it may go.
#[laravel::test(app = create)]
async fn an_order_somebody_may_still_be_paying_is_not_deleted() {
    assert_test_database().await;
    statuses().await;
    let shirt = product(ROOT, "DEL5", "3").await;
    let id = order(ROOT, "OD-PAYING", NEW, &[(&shirt, "1", "10")]).await;
    let sent = |hours: i64| {
        let at = laravel::now().timestamp() - hours.hours();
        serde_json::json!({ "collect_started_at": at.to_string() }).to_string()
    };
    let lately = sent(1);
    db::query!(
        "INSERT INTO gp247_payment_request (direction, amount, currency, settled_amount, status, purpose, subject_type, subject_id, store_id, metadata, created_at, updated_at)
         VALUES ('in', 10, 'USD', 0, 'cancelled', 'order.checkout', 'shop_order', {id}, '1', {lately}, LOCALTIMESTAMP(0), LOCALTIMESTAMP(0))"
    )
    .insert()
    .await
    .unwrap();
    assert_eq!(
        delete_order(&admin_context(ROOT), &id).await.unwrap(),
        Err(OrderRule::DeleteBlocked(DeleteBlock::PayerAtGateway))
    );
    let yesterday = sent(25);
    db::query!("UPDATE gp247_payment_request SET metadata = {yesterday} WHERE subject_id = {id}")
        .update()
        .await
        .unwrap();
    delete_order(&admin_context(ROOT), &id).await.unwrap().unwrap();
}
