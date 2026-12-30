//! Feature-Test: an order placed on the storefront is told to whoever may open it; an order that did not come about, or
//! that an administrator made, is told to nobody.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

mod support;

use std::time::Duration;

use gp247_core::admin_shell::application::notices::{Notice, deliver};
use gp247_core::admin_shell::domain::notice::NoticeText;
use gp247_shop::shop_admin::application::order::events::OrderCreated;
use gp247_shop::shop_admin::application::order::ledger::{Entry, Source, record_by_hand};
use gp247_shop::shop_admin::application::order::status::change_status;
use gp247_shop::shop_admin::domain::order::ledger::EntryKind;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, FAILED};
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::admin;
use support::checkout::{Browser, CASH, ONLINE, checkout_ready, d, gateway_paid, order_of, requests};
use support::storefront::{ROOT, product};

/// Every notice as `administrator: record`, once there are `count`.
async fn told_soon(count: usize) -> Vec<String> {
    for attempt in 0..100 {
        let told = db::query!("SELECT admin_id || ': ' || type_id FROM gp247_admin_notice ORDER BY admin_id, id")
            .select_as::<String>()
            .await
            .expect("read the notices");
        if told.len() >= count || attempt == 99 {
            return told;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    unreachable!("the last attempt returns")
}

/// A shopper's order is told to those who may open orders, and nobody else.
#[laravel::test(app = support::checkout::create)]
async fn an_order_of_a_shopper_is_told_to_those_who_may_open_it(app: Application) {
    checkout_ready().await;
    admin("owner", Some("administrator")).await;
    admin("stranger", None).await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let placed = guest.buy(CASH).await;
    assert_eq!(told_soon(1).await, [format!("AU-owner: {}", placed.id)]);
}

/// The last piece was sold while the shopper confirmed: the order is refused at its last step and tells nobody.
#[laravel::test(app = support::checkout::create)]
async fn an_order_refused_for_want_of_stock_is_not_told(app: Application) {
    checkout_ready().await;
    admin("owner", Some("administrator")).await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let confirmed = guest.confirm(CASH).await;
    db::query!("UPDATE gp247_shop_product SET stock = 0 WHERE id = {mug}")
        .update()
        .await
        .expect("sell the last piece");
    guest.place(&confirmed).await;
    assert!(order_of(&confirmed.token).await.is_none(), "no order");
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(told_soon(0).await.is_empty());
}

/// An order made by an administrator, one undone before it was committed and one that is not there tell nobody.
#[laravel::test(app = support::checkout::create)]
async fn other_orders_are_not_told(_app: Application) {
    checkout_ready().await;
    admin("owner", Some("administrator")).await;
    let event = |from_storefront| OrderCreated {
        id: "OD-none".into(),
        from_storefront,
    };
    event(false).dispatch().await.expect("dispatch");
    let undone: laravel::Result<()> = db::transaction(async |_| {
        event(true).dispatch().await?;
        Err(laravel::Error::msg("undone"))
    })
    .await;
    assert!(undone.is_err());
    let missing = Notice {
        kind: "Order".into(),
        id: "OD-none".into(),
        text: NoticeText::new("k"),
        author: None,
    };
    assert_eq!(deliver(&missing).await.expect("deliver"), 0);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(told_soon(0).await.is_empty());
}

/// The texts of the notices about order `id`.
async fn texts_of(id: &str) -> Vec<String> {
    db::query!("SELECT content FROM gp247_admin_notice WHERE type_id = {id} ORDER BY id")
        .select_as()
        .await
        .expect("read the notices")
}

/// Waits until a notice about order `id` says `key`.
async fn told_of_money(id: &str, key: &str) -> bool {
    for _ in 0..100 {
        if texts_of(id).await.iter().any(|text| text.starts_with(key)) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// A gateway took more than the order costs, or money for an order that is over: somebody has to give it back, so those who
/// may open the order are told. Money as expected, or typed by an administrator, tells nobody.
#[laravel::test(app = support::checkout::create)]
async fn money_to_give_back_is_told_to_those_who_may_open_the_order(app: Application) {
    const OVER: &str = "admin.notice.payment_over_order";
    const ENDED: &str = "admin.notice.payment_on_ended_order";
    checkout_ready().await;
    admin("owner", Some("administrator")).await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    let mut buy = async || {
        guest.add(&mug, "1").await;
        let placed = guest.buy(ONLINE).await;
        let request = requests(&placed.id).await[0].0;
        (placed.id, request)
    };

    let (exact, request) = buy().await;
    gateway_paid(request, "8").await;
    let (over, request) = buy().await;
    gateway_paid(request, "10").await;
    assert!(told_of_money(&over, OVER).await);

    let context = support::order::admin_context(ROOT);
    for status in [CANCELED, FAILED] {
        let (ended, request) = buy().await;
        change_status(&context, &ended, status, None)
            .await
            .expect("database")
            .expect("ended");
        gateway_paid(request, "8").await;
        assert!(told_of_money(&ended, ENDED).await, "status {status}");
    }

    let (typed, _) = buy().await;
    let entry = Entry {
        kind: EntryKind::Payment,
        amount: d("20"),
        method: None,
        reference: None,
        paid_at: None,
        note: None,
        source: Source::Manual,
        history: None,
    };
    record_by_hand(&context, &typed, entry)
        .await
        .expect("database")
        .expect("recorded");
    tokio::time::sleep(Duration::from_millis(200)).await;
    for quiet in [&exact, &typed] {
        assert!(
            !texts_of(quiet).await.iter().any(|text| text.contains("payment_")),
            "{quiet}"
        );
    }
}
