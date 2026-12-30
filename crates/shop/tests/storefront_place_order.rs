//! Feature-Test: a shopper buys with plain forms — the order keeps what was confirmed, takes the goods once, and no
//! second press, other tab or late change makes another order or another price.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-adr ADR-storefront-place-order-web
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::checkout::{Browser, CASH, all_orders, checkout_ready, d, goes_to, order_of, stock};
use support::customer::customer;
use support::storefront::{ROOT, product, setting};

/// A guest buys two mugs and has them delivered: the order, its lines, its figures, the stock and the empty cart.
#[laravel::test(app = support::checkout::create)]
async fn a_guest_buys_with_plain_forms(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "2").await;
    guest
        .get("/cart")
        .await
        .assert_see(r#"data-testid="storefront-cart-checkout""#);
    let confirmed = guest.confirm(CASH).await;
    let placed = guest.place(&confirmed).await;
    let order = order_of(&confirmed.token).await.expect("order");
    assert_eq!(goes_to(&placed), format!("/order-success?order={}", order.id));
    assert_eq!(
        (
            order.customer_id.as_str(),
            order.email.as_str(),
            order.address1.as_str()
        ),
        ("0", "ana@example.com", "1 Main St")
    );
    assert_eq!((order.comment.as_str(), order.channel.as_str()), ("Ring twice", "web"));
    assert_eq!((order.status, order.payment_status), (1, 1), "new and unpaid");
    assert_eq!(order.payment_method.as_deref(), Some(CASH));
    assert_eq!(order.shipping_method.as_deref(), Some(support::checkout::CARRIER));
    assert_eq!((order.subtotal, order.shipping), (d("10"), d("3")));
    assert_eq!((order.total.clone(), order.balance), (d("13"), d("13")));
    assert_eq!(stock(&mug).await, (d("8"), d("2")));
    let lines: Vec<(String, laravel::numeric::Decimal, laravel::numeric::Decimal)> = {
        let id = order.id.as_str();
        db::query!("SELECT product_id, qty, price FROM gp247_shop_order_detail WHERE order_id = {id}")
            .select_as()
            .await
            .expect("lines")
    };
    assert_eq!(lines, [(mug, d("2"), d("5"))]);
    guest
        .get(&format!("/order-success?order={}", order.id))
        .await
        .assert_ok()
        .assert_see(&order.id);
    guest.get("/cart").await.assert_see("storefront-cart-empty");
}

/// Pressing the button again, even after going back, leads to the same order.
#[laravel::test(app = support::checkout::create)]
async fn a_second_press_leads_to_the_same_order(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let confirmed = guest.confirm(CASH).await;
    let mut other_tab = guest.clone();
    let first = guest.place(&confirmed).await;
    let again = guest.place(&confirmed).await;
    assert_eq!(first.header("location"), again.header("location"));
    let tab = other_tab.place(&confirmed).await;
    assert_eq!(first.header("location"), tab.header("location"));
    assert_eq!(all_orders().await.len(), 1);
    assert_eq!(stock(&mug).await.0, d("9"));
}

/// A price changed after the confirmation page was shown is shown again instead of being charged.
#[laravel::test(app = support::checkout::create)]
async fn a_price_changed_meanwhile_is_confirmed_again(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let confirmed = guest.confirm(CASH).await;
    db::query!("UPDATE gp247_shop_product SET price = 7 WHERE id = {mug}")
        .update()
        .await
        .expect("price");
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/checkout-confirm");
    assert!(all_orders().await.is_empty());
    let shown = guest.confirmation().await;
    assert!(shown.html.contains("$10.00"), "7 and 3 for the delivery");
    guest.place(&shown).await.assert_status(303);
    assert_eq!(all_orders().await[0].total, d("10"));
}

/// A figure the browser made up is not taken.
#[laravel::test(app = support::checkout::create)]
async fn a_forged_confirmation_places_nothing(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    let mut confirmed = guest.confirm(CASH).await;
    confirmed.mark = "0".repeat(64);
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/checkout-confirm");
    confirmed.token = "made-up".into();
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/checkout-confirm");
    assert!(all_orders().await.is_empty());
}

/// Goods sold out meanwhile send the shopper back to the cart, with the reason and nothing taken.
#[laravel::test(app = support::checkout::create)]
async fn goods_sold_out_meanwhile_go_back_to_the_cart(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let hat = product(ROOT, "hat", "Hat", "9").await;
    let mut guest = Browser::new(&app);
    guest.add(&hat, "1").await;
    guest.add(&mug, "2").await;
    let confirmed = guest.confirm(CASH).await;
    db::query!("UPDATE gp247_shop_product SET stock = 1 WHERE id = {mug}")
        .update()
        .await
        .expect("stock");
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/cart");
    guest.get("/cart").await.assert_see("Mug");
    assert!(all_orders().await.is_empty());
    assert_eq!((stock(&mug).await.0, stock(&hat).await.0), (d("1"), d("10")));
}

/// The order of a signed-in customer is theirs, and the address is kept when they ask for it.
#[laravel::test(app = support::checkout::create)]
async fn a_customer_orders_and_keeps_the_address(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let id = customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add(&mug, "1").await;
    ana.address(&[("address1", "9 Hill Road"), ("save_address", "1")])
        .await
        .assert_status(303);
    ana.delivery().await;
    ana.payment(CASH).await;
    let confirmed = ana.confirmation().await;
    ana.place(&confirmed).await.assert_status(303);
    let order = order_of(&confirmed.token).await.expect("order");
    assert_eq!(
        (order.customer_id.as_str(), order.address1.as_str()),
        (id.as_str(), "9 Hill Road")
    );
    let book: Vec<String> =
        db::query!("SELECT address1 FROM gp247_shop_customer_address WHERE customer_id = {id} ORDER BY address1")
            .select_as()
            .await
            .expect("book");
    assert_eq!(book, ["1 Main St", "9 Hill Road"]);
}

/// A store that does not serve guests sends them to sign in; a customer locked meanwhile cannot order.
#[laravel::test(app = support::checkout::create)]
async fn only_those_the_store_serves_may_order(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let id = customer("ana@example.com").await;
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add(&mug, "1").await;
    let confirmed = ana.confirm(CASH).await;
    support::customer::lock(&id).await;
    ana.place(&confirmed).await.assert_status(303);
    assert!(all_orders().await.iter().all(|order| order.customer_id != id));

    setting("shop_allow_guest", "0").await;
    let mut guest = Browser::new(&app);
    guest.add(&mug, "1").await;
    assert_eq!(goes_to(&guest.get("/checkout").await), "/customer/login");
}

/// A product that got sizes after it went into the cart is not sold without one: the size may cost more.
#[laravel::test(app = support::checkout::create)]
async fn a_cart_older_than_the_sizes_of_a_product_must_choose_one(app: Application) {
    checkout_ready().await;
    product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(&app);
    guest.add("PRD-mug", "1").await;
    let confirmed = guest.confirm(CASH).await;
    let size = support::storefront::attribute_group(ROOT, "Size").await;
    support::storefront::option("PRD-mug", &size, "Large", "3").await;
    let before = support::checkout::all_orders().await.len();
    guest.place(&confirmed).await.assert_status(303);
    assert_eq!(
        support::checkout::all_orders().await.len(),
        before,
        "no order without a size"
    );
}
