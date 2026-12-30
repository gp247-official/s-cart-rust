//! Feature-Test: an order paid online — the shopper goes to the gateway with the order already placed, only the shop's
//! own records say it was paid, and an order whose payment failed can be paid again by its owner and by nobody else.
// @aidlc-unit storefront
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-adr ADR-storefront-checkout-payment-methods

mod support;

use std::sync::atomic::Ordering;

use gp247_core::admin_shell::AdminStore;
use gp247_core::admin_shell::application::store_info::set_active;
use gp247_shop::shop_admin::application::order::status::change_status;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, FAILED, NEW};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::checkout::{
    Browser, CASH, DOWN, GATEWAY, ONLINE, REFUSES, UP, checkout_ready, d, gateway_calls, gateway_paid, goes_to, order,
    order_of, placed_status, requests, told,
};
use support::customer::customer;
use support::storefront::{ROOT, product};

/// A shop with a mug, and a guest who has one in the cart.
async fn guest_with_a_mug(app: &Application) -> Browser {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(app);
    guest.add(&mug, "1").await;
    guest
}

fn page_of(id: &str) -> String {
    format!("/order-success?order={id}")
}

/// The order is placed first, then the shopper pays exactly what it costs at the gateway and comes back to it.
#[laravel::test(app = support::checkout::create)]
async fn the_shopper_pays_the_order_at_the_gateway(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let confirmed = guest.confirm(ONLINE).await;
    let sent = guest.place(&confirmed).await;
    let placed = order_of(&confirmed.token).await.expect("order");
    let asked = requests(&placed.id).await;
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].1.as_str(), asked[0].2.clone()), ("open", d("8")));
    assert_eq!(goes_to(&sent), format!("https://pay.example/{}/8.00", asked[0].0));
    assert!(gateway_calls()[0].1.contains(&placed.id), "it leads back to the order");
    assert_eq!((placed.status, placed.payment_status, placed.received), (1, 1, d("0")));

    let waiting = guest.get(&page_of(&placed.id)).await;
    waiting
        .assert_ok()
        .assert_see("storefront-order-success-pay")
        .assert_see("This page updates by itself");
    assert!(
        waiting
            .header("refresh")
            .is_some_and(|value| value.starts_with("10; url="))
    );

    gateway_paid(asked[0].0, "8").await;
    let paid = order(&placed.id).await;
    assert_eq!((paid.received, paid.balance, paid.payment_status), (d("8"), d("0"), 3));
    assert_eq!(paid.status, 2, "the shop can prepare it");
    let page = guest.get(&page_of(&placed.id)).await;
    assert!(!page.text().contains("storefront-order-success-pay\""));
    assert!(page.header("refresh").is_none());
}

/// Coming back from the gateway with a nice address proves nothing.
#[laravel::test(app = support::checkout::create)]
async fn the_way_back_does_not_mark_the_order_paid(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    guest
        .get(&format!("{}&status=success&paid=1", page_of(&placed.id)))
        .await
        .assert_ok();
    assert_eq!(order(&placed.id).await.received, d("0"));
    assert!(told().is_empty(), "no plugin hears of an order that is not paid");
}

/// A gateway that refuses or does not answer leaves the order in place; it is paid from its page, once, later.
#[laravel::test(app = support::checkout::create)]
async fn an_order_whose_gateway_failed_is_paid_from_its_page(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    GATEWAY.store(DOWN, Ordering::SeqCst);
    let confirmed = guest.confirm(ONLINE).await;
    let sent = guest.place(&confirmed).await;
    let placed = order_of(&confirmed.token).await.expect("order");
    assert_eq!(goes_to(&sent), page_of(&placed.id));
    let page = guest.get(&page_of(&placed.id)).await;
    page.assert_see("storefront-order-success-pay")
        .assert_see("This order has not been paid yet");
    assert!(page.header("refresh").is_none(), "nothing is awaited");

    GATEWAY.store(REFUSES, Ordering::SeqCst);
    let refused = guest.post("/order-pay", &[("order", &placed.id)]).await;
    assert_eq!(goes_to(&refused), page_of(&placed.id));

    GATEWAY.store(UP, Ordering::SeqCst);
    let again = guest.post("/order-pay", &[("order", &placed.id)]).await;
    let asked = requests(&placed.id).await;
    assert_eq!(asked.len(), 1, "the same request is used again");
    assert_eq!(goes_to(&again), format!("https://pay.example/{}/8.00", asked[0].0));
    gateway_paid(asked[0].0, "8").await;
    let late = guest.post("/order-pay", &[("order", &placed.id)]).await;
    assert_eq!(goes_to(&late), page_of(&placed.id), "nothing is owed any more");
}

/// When the shop changes what the order costs, paying it asks for the new amount and the old request is closed.
#[laravel::test(app = support::checkout::create)]
async fn an_order_changed_by_the_shop_is_paid_at_its_new_total(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    let id = placed.id.as_str();
    db::query!("UPDATE gp247_shop_order SET total = 20, balance = 20 WHERE id = {id}")
        .update()
        .await
        .expect("the shop changed the order");
    let again = guest.post("/order-pay", &[("order", &placed.id)]).await;
    let asked = requests(&placed.id).await;
    let open: Vec<_> = asked.iter().filter(|request| request.1 == "open").collect();
    assert_eq!(open.len(), 1, "{asked:?}");
    assert_eq!(open[0].2, d("20"));
    assert_eq!(goes_to(&again), format!("https://pay.example/{}/20.00", open[0].0));
}

/// An order opens for the browser that placed it and for its customer; to anyone else it is not there.
#[laravel::test(app = support::checkout::create)]
async fn nobody_else_opens_or_pays_an_order(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    customer("ana@example.com").await;
    customer("bob@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add(&mug, "1").await;
    let placed = ana.buy(ONLINE).await;
    for mut stranger in [Browser::new(&app), Browser::of(&app, "bob@example.com").await] {
        stranger.get(&page_of(&placed.id)).await.assert_status(404);
        stranger
            .post("/order-pay", &[("order", &placed.id)])
            .await
            .assert_status(404);
    }
    let mut elsewhere = Browser::of(&app, "ana@example.com").await;
    elsewhere.get(&page_of(&placed.id)).await.assert_ok();
    for nonsense in ["", "OD-nobody", "%27%20OR%201%3D1"] {
        ana.get(&page_of(nonsense)).await.assert_status(404);
    }
}

/// An order settled outside the site, and one the shop canceled, have nothing to pay online.
#[laravel::test(app = support::checkout::create)]
async fn cash_and_canceled_orders_are_not_paid_online(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let cash = guest.buy(CASH).await;
    assert!(requests(&cash.id).await.is_empty());
    let page = guest.get(&page_of(&cash.id)).await;
    assert!(!page.text().contains("storefront-order-success-pay\""));
    assert_eq!(
        goes_to(&guest.post("/order-pay", &[("order", &cash.id)]).await),
        page_of(&cash.id)
    );
    guest.add("PRD-mug", "1").await;
    let online = guest.buy(ONLINE).await;
    let context = support::order::admin_context(ROOT);
    gp247_shop::shop_admin::application::order::status::change_status(&context, &online.id, 4, None)
        .await
        .expect("database")
        .expect("canceled");
    let sent = gateway_calls().len();
    guest.post("/order-pay", &[("order", &online.id)]).await;
    assert_eq!(gateway_calls().len(), sent);
}

/// The page stops looking again after a while, and once the gateway has had its time.
#[laravel::test(app = support::checkout::create)]
async fn the_page_does_not_look_again_for_ever(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    let page = guest.get(&format!("{}&look=18", page_of(&placed.id))).await;
    assert!(page.header("refresh").is_none());
    app.travel(90.minutes());
    let page = guest.get(&page_of(&placed.id)).await;
    page.assert_ok().assert_see("storefront-order-success-pay");
    assert!(page.header("refresh").is_none());
}

/// A gateway that refuses a payer who comes back leaves the time of their first visit: nothing is awaited for longer.
#[laravel::test(app = support::checkout::create)]
async fn a_refused_return_does_not_prolong_the_wait(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    app.travel(55.minutes());
    GATEWAY.store(REFUSES, Ordering::SeqCst);
    guest
        .post("/order-pay", &[("order", &placed.id)])
        .await
        .assert_status(303);
    let page = guest.get(&page_of(&placed.id)).await;
    assert!(page.header("refresh").is_some(), "the first session may still be paid");
    app.travel(10.minutes());
    let page = guest.get(&page_of(&placed.id)).await;
    assert!(page.header("refresh").is_none());
}

/// When the new amount cannot be asked for, the earlier request stays: the order is not left without any.
#[laravel::test(app = support::checkout::create)]
async fn an_order_that_cannot_be_asked_for_again_keeps_its_request(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    let id = placed.id.as_str();
    db::query!("UPDATE gp247_shop_order SET total = 20, balance = 20, currency = 'ZZZ' WHERE id = {id}")
        .update()
        .await
        .expect("a currency the shop no longer has");
    let calls = gateway_calls().len();
    guest.post("/order-pay", &[("order", id)]).await.assert_status(303);
    let asked = requests(id).await;
    assert_eq!((asked.len(), asked[0].1.as_str()), (1, "open"));
    assert_eq!(gateway_calls().len(), calls);
}

/// Two names as long as the form allows do not keep an order from being paid online.
#[laravel::test(app = support::checkout::create)]
async fn very_long_names_can_pay_online(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let long: &'static str =
        "Maximiliana-Alexandrina-Wilhelmina-Frederica-Theodora-Josephina-Antoinetta-Carolina-Augusta-Bernard";
    guest
        .address(&[("first_name", long), ("last_name", long)])
        .await
        .assert_status(303);
    guest.delivery().await;
    guest.payment(ONLINE).await;
    let confirmed = guest.confirmation().await;
    assert!(goes_to(&guest.place(&confirmed).await).starts_with("https://pay.example/"));
}

/// A shopper who paid more than the order costs has paid it: the shop takes it in hand and its messages leave.
#[laravel::test(app = support::checkout::create)]
async fn an_order_paid_too_much_is_a_paid_order(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    assert_eq!(placed_status(&placed.id).await, "waiting");
    gateway_paid(requests(&placed.id).await[0].0, "10").await;
    let paid = order(&placed.id).await;
    assert_eq!(
        (paid.received, paid.balance, paid.payment_status),
        (d("10"), d("-2"), 4)
    );
    assert_eq!(paid.status, 2, "the shop can prepare it");
    assert_ne!(
        placed_status(&placed.id).await,
        "waiting",
        "the order is told and mailed"
    );
}

/// An order the shop marked as failed takes no money, neither from its page nor from the address the shopper still has.
#[laravel::test(app = support::checkout::create)]
async fn a_failed_order_is_not_paid_online(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    let context = support::order::admin_context(ROOT);
    change_status(&context, &placed.id, FAILED, None)
        .await
        .expect("database")
        .expect("failed");
    guest
        .get(&page_of(&placed.id))
        .await
        .assert_ok()
        .assert_dont_see("storefront-order-success-pay\"");
    let sent = gateway_calls().len();
    guest.post("/order-pay", &[("order", &placed.id)]).await;
    assert_eq!(gateway_calls().len(), sent, "the gateway is not asked");
    assert!(requests(&placed.id).await.iter().all(|request| request.1 != "open"));

    change_status(&context, &placed.id, NEW, None)
        .await
        .expect("database")
        .expect("reopened");
    let again = guest.post("/order-pay", &[("order", &placed.id)]).await;
    assert!(
        goes_to(&again).starts_with("https://pay.example/"),
        "a reopened order is paid as before"
    );
}

/// The page says what became of the order instead of thanking for one that is canceled or not paid.
#[laravel::test(app = support::checkout::create)]
async fn the_page_says_what_became_of_the_order(app: Application) {
    const THANKS: &str = "Thank you for your purchase!";
    let mut guest = guest_with_a_mug(&app).await;
    let cash = guest.buy(CASH).await;
    guest.get(&page_of(&cash.id)).await.assert_ok().assert_see(THANKS);

    guest.add("PRD-mug", "1").await;
    let online = guest.buy(ONLINE).await;
    guest
        .get(&page_of(&online.id))
        .await
        .assert_see("We are waiting for the payment to be confirmed.")
        .assert_dont_see(THANKS);
    app.travel(90.minutes());
    guest
        .get(&page_of(&online.id))
        .await
        .assert_see("Order not paid yet")
        .assert_see("no payment was received")
        .assert_dont_see(THANKS);
    let id = online.id.as_str();
    db::query!("UPDATE gp247_shop_order SET payment_method = 'SwitchedOff' WHERE id = {id}")
        .update()
        .await
        .expect("the gateway is gone");
    guest
        .get(&page_of(&online.id))
        .await
        .assert_see("Order not paid yet")
        .assert_dont_see(THANKS)
        .assert_dont_see("storefront-order-success-pay\"");
    let context = support::order::admin_context(ROOT);
    change_status(&context, &online.id, CANCELED, None)
        .await
        .expect("database")
        .expect("canceled");
    guest
        .get(&page_of(&online.id))
        .await
        .assert_see("Order cancelled")
        .assert_see("Nothing more is to be paid.")
        .assert_dont_see(THANKS);
}

/// A shopper halfway through paying is not turned away when the owner closes the shop: their order opens and can still be
/// paid. Everything else is closed to them, and their order stays closed to others.
#[laravel::test(app = support::checkout::create)]
async fn an_order_being_paid_stays_open_during_maintenance(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let placed = guest.buy(ONLINE).await;
    set_active(&AdminStore::root(), false).await.expect("closed");

    guest
        .get(&page_of(&placed.id))
        .await
        .assert_ok()
        .assert_see("storefront-order-success-pay");
    let sent = guest.post("/order-pay", &[("order", &placed.id)]).await;
    assert!(goes_to(&sent).starts_with("https://pay.example/"));
    guest.get("/cart").await.assert_status(503);
    guest.get("/checkout").await.assert_status(503);
    Browser::new(&app).get(&page_of(&placed.id)).await.assert_status(404);

    gateway_paid(requests(&placed.id).await[0].0, "8").await;
    guest
        .get(&page_of(&placed.id))
        .await
        .assert_ok()
        .assert_see("Thank you");
}
