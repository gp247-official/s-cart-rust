//! Feature-Test: orders meant to be paid online and never paid — after the time the store allows they are canceled and
//! their goods are for sale again; nothing else is ever canceled.
// @aidlc-unit storefront
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-checkout-payment-methods

mod support;

use std::sync::atomic::Ordering;

use std::collections::BTreeMap;

use gp247_shop::shop_admin::application::order::edit::update_header;
use gp247_shop::shop_admin::application::order::status::change_status;
use gp247_shop::storefront::application::unpaid::{UnpaidRun, cancel_overdue};
use laravel::db;
use laravel::testing::prelude::*;
use support::checkout::{
    Browser, CASH, DOWN, GATEWAY, ONLINE, REFUSES, checkout_ready, d, gateway_calls, gateway_paid, order, requests,
    stock, told,
};
use support::order::{admin_context, history};
use support::storefront::{ROOT, product, setting};

/// The request of order `id` was made `minutes` ago.
async fn asked_ago(id: &str, minutes: i32) {
    db::query!(
        "UPDATE gp247_payment_request SET created_at = created_at - make_interval(mins => {minutes}) WHERE subject_id = {id}"
    )
    .update()
    .await
    .expect("age");
}

/// Buys a mug online from a gateway that refuses (so nobody is there paying), `minutes` ago.
async fn unpaid(app: &Application, minutes: i32) -> String {
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let mut guest = Browser::new(app);
    guest.add("PRD-mug", "2").await;
    let placed = guest.buy(ONLINE).await;
    asked_ago(&placed.id, minutes).await;
    placed.id
}

async fn ready() {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
}

/// A day later the order is canceled, its request closed, its goods back, and the shop reads why.
#[laravel::test(app = support::checkout::create)]
async fn an_order_nobody_paid_is_canceled_after_a_day(app: Application) {
    ready().await;
    let late = unpaid(&app, 1441).await;
    let fresh = unpaid(&app, 1438).await;
    assert_eq!(stock("PRD-mug").await.0, d("6"));
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun { canceled: 1, failed: 0 });
    assert_eq!((order(&late).await.status, order(&fresh).await.status), (4, 1));
    assert_eq!(stock("PRD-mug").await, (d("8"), d("2")));
    assert_eq!(requests(&late).await[0].1, "cancelled");
    assert!(
        history(&late)
            .await
            .iter()
            .any(|line| line.contains("not paid online within 1440 minutes"))
    );
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun::default(), "once");
}

/// The store decides how long, and may never cancel.
#[laravel::test(app = support::checkout::create)]
async fn the_store_decides_how_long_an_order_waits(app: Application) {
    ready().await;
    let placed = unpaid(&app, 45).await;
    setting("order_unpaid_cancel_minutes", "0").await;
    assert_eq!(cancel_overdue().await.unwrap().canceled, 0);
    setting("order_unpaid_cancel_minutes", "30").await;
    assert_eq!(cancel_overdue().await.unwrap().canceled, 1);
    assert_eq!(order(&placed).await.status, 4);
}

/// Cash orders, paid orders, orders the shop took up and shoppers at the gateway right now are left alone.
#[laravel::test(app = support::checkout::create)]
async fn only_orders_waiting_for_their_first_money_are_canceled(app: Application) {
    ready().await;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    let cash = guest.buy(CASH).await.id;
    guest.add("PRD-mug", "1").await;
    let at_gateway = guest.buy(ONLINE).await.id;
    GATEWAY.store(DOWN, Ordering::SeqCst);
    guest.add("PRD-mug", "1").await;
    let silent = guest.buy(ONLINE).await.id;
    asked_ago(&silent, 1700).await;
    let part_paid = unpaid(&app, 3000).await;
    gateway_paid(requests(&part_paid).await[0].0, "5").await;
    let taken_up = unpaid(&app, 3000).await;
    change_status(&admin_context(ROOT), &taken_up, 2, None)
        .await
        .expect("database")
        .expect("processing");
    asked_ago(&at_gateway, 1700).await;
    db::query!("UPDATE gp247_shop_order SET created_at = created_at - interval '9 days'")
        .update()
        .await
        .expect("old orders");
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun::default());
    for id in [&cash, &at_gateway, &silent, &part_paid, &taken_up] {
        assert_ne!(order(id).await.status, 4);
    }
}

/// Money that arrives after the cancellation is not lost: it is recorded and the shop is told.
#[laravel::test(app = support::checkout::create)]
async fn money_arriving_after_the_cancellation_is_recorded(app: Application) {
    ready().await;
    let placed = unpaid(&app, 1441).await;
    let request = requests(&placed).await[0].0;
    cancel_overdue().await.unwrap();
    gateway_paid(request, "13").await;
    let now = order(&placed).await;
    assert_eq!((now.status, now.received), (4, d("13")));
    assert!(
        history(&placed)
            .await
            .iter()
            .any(|line| line == gp247_shop::shop_admin::domain::order::history::PAID_AFTER_CANCEL),
        "{:?}",
        history(&placed).await
    );
}

/// The command says what it did, for a person and for a script; the scheduler knows both tasks.
#[laravel::test(app = support::checkout::create)]
async fn the_operator_can_run_it_by_hand(app: Application) {
    ready().await;
    unpaid(&app, 1441).await;
    app.command("gp247:orders-cancel-unpaid --json")
        .await
        .assert_exit_code(0)
        .assert_output_contains("\"canceled\":1");
    app.command("gp247:order-effects-resume").await.assert_exit_code(0);
    app.command("schedule:list")
        .await
        .assert_output_contains("gp247-orders-cancel-unpaid")
        .assert_output_contains("gp247-order-effects-resume");
}

/// Going to the gateway again and again does not hold the goods for ever.
#[laravel::test(app = support::checkout::create)]
async fn returning_to_the_gateway_does_not_hold_the_goods_for_ever(app: Application) {
    ready().await;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "2").await;
    let placed = guest.buy(ONLINE).await.id;
    asked_ago(&placed, 1440 + 359).await;
    guest.post("/order-pay", &[("order", &placed)]).await.assert_status(303);
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun::default(), "still paying");
    asked_ago(&placed, 2).await;
    assert_eq!(cancel_overdue().await.unwrap().canceled, 1);
}

/// When the shop agrees on cash, the order no longer waits for the gateway: nothing cancels it, its messages leave and
/// it cannot be paid online any more.
#[laravel::test(app = support::checkout::create)]
async fn an_order_changed_to_cash_no_longer_waits(app: Application) {
    ready().await;
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    let placed = guest.buy(ONLINE).await.id;
    assert!(told().is_empty());
    let cash = BTreeMap::from([("payment_method".to_string(), CASH.to_string())]);
    update_header(&admin_context(ROOT), &placed, &cash)
        .await
        .expect("database")
        .expect("the order is open")
        .expect("the shop agreed");
    assert_eq!(requests(&placed).await[0].1, "cancelled");
    assert_eq!(told(), std::slice::from_ref(&placed));
    asked_ago(&placed, 3000).await;
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun::default());
    assert_eq!(order(&placed).await.status, 1);
    let calls = gateway_calls().len();
    guest.post("/order-pay", &[("order", &placed)]).await.assert_status(303);
    assert_eq!(gateway_calls().len(), calls);
}

/// An order whose money the shop asked for with a payment link of its own is in its hands, not canceled under it.
#[laravel::test(app = support::checkout::create)]
async fn an_order_with_another_payment_link_is_left_to_the_shop(app: Application) {
    ready().await;
    let placed = unpaid(&app, 3000).await;
    let id = placed.as_str();
    db::query!(
        "INSERT INTO gp247_payment_request (store_id, direction, purpose, subject_type, subject_id, amount, currency,
                                            status, created_at, updated_at)
         SELECT store_id, direction, 'order.balance', subject_type, subject_id, amount, currency, 'open', created_at,
                updated_at
         FROM gp247_payment_request WHERE subject_id = {id}"
    )
    .update()
    .await
    .expect("the link of the shop");
    assert_eq!(cancel_overdue().await.unwrap(), UnpaidRun::default());
    assert_eq!(order(&placed).await.status, 1);
    db::query!(
        "UPDATE gp247_payment_request SET expires_at = (now() AT TIME ZONE 'UTC') - interval '1 minute'
         WHERE subject_id = {id} AND purpose = 'order.balance'"
    )
    .update()
    .await
    .expect("the link of the shop ran out");
    assert_eq!(
        cancel_overdue().await.unwrap().canceled,
        1,
        "nobody can pay it any more"
    );
}
