//! Feature-Test: the steps of the checkout — address, delivery, payment — each a plain form; what is missing or no
//! longer offered is asked again, never guessed, and scripts get the same answers as JSON or a redirect header.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

mod support;

use std::sync::atomic::Ordering;

use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::checkout::{
    Browser, CASH, CASH_NOTE, DELIVERS, FEE_CENTS, ONLINE, all_orders, checkout_ready, field, goes_to, order_of,
};
use support::customer::customer;
use support::storefront::{ROOT, VENDOR, product, setting, vendor_store};

/// A shop with a mug, and a guest who has one in the cart.
async fn guest_with_a_mug(app: &Application) -> Browser {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Browser::new(app);
    guest.add(&mug, "1").await;
    guest
}

/// A later step asked for too early leads to the first one still to answer.
#[laravel::test(app = support::checkout::create)]
async fn a_step_cannot_be_skipped(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    for path in ["/checkout", "/checkout?step=payment", "/checkout?step=nonsense"] {
        guest
            .get(path)
            .await
            .assert_ok()
            .assert_see(r#"data-testid="storefront-checkout-address-form""#);
    }
    assert_eq!(goes_to(&guest.get("/checkout-confirm").await), "/checkout?step=address");
    let early = guest
        .post("/checkout-process", &[("step", "payment"), ("paymentMethod", CASH)])
        .await;
    assert_eq!(goes_to(&early), "/checkout?step=address");
    assert_eq!(goes_to(&guest.address(&[]).await), "/checkout?step=shipping");
    assert_eq!(
        goes_to(&guest.get("/checkout-confirm").await),
        "/checkout?step=shipping"
    );
}

/// Nothing in the cart, nothing to check out.
#[laravel::test(app = support::checkout::create)]
async fn an_empty_cart_has_no_checkout(app: Application) {
    checkout_ready().await;
    let mut guest = Browser::new(&app);
    for path in ["/checkout", "/checkout-confirm"] {
        assert_eq!(goes_to(&guest.get(path).await), "/cart");
    }
    assert_eq!(
        goes_to(&guest.post("/checkout-process", &[("step", "address")]).await),
        "/cart"
    );
    assert_eq!(
        goes_to(&guest.post("/order-add", &[("checkout_token", "x")]).await),
        "/cart"
    );
}

/// A refused address comes back filled in, each mistake next to its field, and nothing is kept of it.
#[laravel::test(app = support::checkout::create)]
async fn a_refused_address_comes_back_with_its_mistakes(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let long = "x".repeat(301);
    let long: &'static str = Box::leak(long.into_boxed_str());
    let refused = guest
        .address(&[
            ("first_name", ""),
            ("email", "not-an-email"),
            ("address1", "7 Oak Street"),
            ("comment", long),
        ])
        .await;
    assert_eq!(goes_to(&refused), "/checkout?step=address");
    guest
        .get("/checkout?step=address")
        .await
        .assert_see("7 Oak Street")
        .assert_see("storefront-checkout-first_name-error")
        .assert_see("storefront-checkout-email-error")
        .assert_see("storefront-checkout-comment-error");
    guest
        .get("/checkout?step=shipping")
        .await
        .assert_see("storefront-checkout-address-form");
}

/// A script gets the next step, or what is wrong, as JSON or as a redirect header.
#[laravel::test(app = support::checkout::create)]
async fn scripts_get_the_same_answers(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let page = guest.get("/checkout").await;
    let wrong = app
        .post("/checkout-process")
        .with_cookies_from(&page)
        .header("accept", "application/json")
        .form([("step", "address"), ("first_name", "")])
        .await;
    wrong.assert_status(422);
    let body: serde_json::Value = serde_json::from_str(&wrong.text()).expect("json");
    assert_eq!(body["ok"], false);
    assert!(body["errors"]["first_name"].is_array() || body["errors"]["first_name"].is_string());

    guest.address(&[]).await.assert_status(303);
    let page = guest.get("/checkout?step=shipping").await;
    let rate = field(&page.text(), "shippingMethod");
    let right = app
        .post("/checkout-process")
        .with_cookies_from(&page)
        .header("hx-request", "true")
        .form([("step", "shipping"), ("shippingMethod", rate.as_str())])
        .await;
    right.assert_ok();
    assert!(
        right
            .header("hx-redirect")
            .unwrap_or_default()
            .ends_with("/checkout.html?step=payment")
    );
}

/// The payment methods carry what the shop wants its customers to know, before they choose and before they confirm.
#[laravel::test(app = support::checkout::create)]
async fn the_note_of_a_payment_method_is_read_before_ordering(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest.address(&[]).await;
    guest.delivery().await;
    let page = guest.get("/checkout?step=payment").await;
    page.assert_ok()
        .assert_see(CASH)
        .assert_see(ONLINE)
        .assert_see(CASH_NOTE);
    guest.payment(CASH).await;
    guest
        .get("/checkout-confirm")
        .await
        .assert_see(r#"data-testid="storefront-confirm-payment""#)
        .assert_see(CASH_NOTE);
}

/// A delivery or payment method that is not offered is refused, never taken as free.
#[laravel::test(app = support::checkout::create)]
async fn only_what_is_offered_can_be_chosen(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest.address(&[]).await;
    let made_up = guest
        .post(
            "/checkout-process",
            &[("step", "shipping"), ("shippingMethod", "TestPost:free")],
        )
        .await;
    assert_eq!(goes_to(&made_up), "/checkout?step=shipping");
    guest
        .get("/checkout?step=shipping")
        .await
        .assert_see("storefront-checkout-shippingMethod-error");
    guest.delivery().await;
    let made_up = guest
        .post("/checkout-process", &[("step", "payment"), ("paymentMethod", "Gratis")])
        .await;
    assert_eq!(goes_to(&made_up), "/checkout?step=payment");
    guest
        .get("/checkout?step=payment")
        .await
        .assert_see("storefront-checkout-paymentMethod-error");
}

/// No carrier delivers there: the shopper is told, and cannot go on.
#[laravel::test(app = support::checkout::create)]
async fn no_delivery_means_no_order(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    DELIVERS.store(false, Ordering::SeqCst);
    guest.address(&[]).await;
    guest
        .get("/checkout?step=shipping")
        .await
        .assert_ok()
        .assert_see("storefront-checkout-no-rate");
    assert_eq!(
        goes_to(&guest.get("/checkout-confirm").await),
        "/checkout?step=shipping"
    );
}

/// The price of the delivery the shopper chose holds while the quote is good, whatever the carrier asks meanwhile.
#[laravel::test(app = support::checkout::create)]
async fn the_quoted_delivery_price_holds_for_half_an_hour(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let confirmed = guest.confirm(CASH).await;
    FEE_CENTS.store(450, Ordering::SeqCst);
    guest.place(&confirmed).await;
    let order = order_of(&confirmed.token).await.expect("order");
    assert_eq!(order.shipping, support::checkout::d("3"));
}

/// Once the quote ran out, the price the carrier asks now is shown and confirmed before anything is ordered.
#[laravel::test(app = support::checkout::create)]
async fn a_delivery_price_that_changed_is_confirmed_again(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let confirmed = guest.confirm(CASH).await;
    FEE_CENTS.store(450, Ordering::SeqCst);
    app.travel(31.minutes());
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/checkout-confirm");
    assert!(all_orders().await.is_empty());
    let shown = guest.confirmation().await;
    assert!(shown.html.contains("$4.50"));
    guest.place(&shown).await;
    let order = order_of(&shown.token).await.expect("order");
    assert_eq!(order.shipping, support::checkout::d("4.5"));
}

/// Goods added after the delivery was chosen, and a carrier that no longer delivers: the delivery is asked again, and the
/// order is never shipped for free.
#[laravel::test(app = support::checkout::create)]
async fn a_delivery_that_is_gone_is_asked_again(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest.confirm(CASH).await;
    DELIVERS.store(false, Ordering::SeqCst);
    let hat = product(ROOT, "hat", "Hat", "9").await;
    guest.add(&hat, "1").await;
    assert_eq!(
        goes_to(&guest.get("/checkout-confirm").await),
        "/checkout?step=shipping"
    );
    guest
        .get("/checkout?step=shipping")
        .await
        .assert_see("storefront-checkout-no-rate");
    assert!(all_orders().await.is_empty());
}

/// Another address asks for the delivery again, as it may cost something else there.
#[laravel::test(app = support::checkout::create)]
async fn another_address_asks_for_the_delivery_again(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest.confirm(CASH).await;
    assert_eq!(goes_to(&guest.address(&[]).await), "/checkout?step=shipping");
    assert!(
        guest.get("/checkout-confirm").await.status() == 200,
        "the same address keeps the delivery"
    );
    guest.address(&[("address1", "99 Far Road")]).await;
    assert_eq!(
        goes_to(&guest.get("/checkout-confirm").await),
        "/checkout?step=shipping"
    );
}

/// A store that asks for neither delivery nor payment goes from the address to the confirmation.
#[laravel::test(app = support::checkout::create)]
async fn steps_a_store_does_not_use_are_not_asked(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    setting("use_shipping", "0").await;
    setting("use_payment", "0").await;
    assert_eq!(goes_to(&guest.address(&[]).await), "/checkout-confirm");
    let confirmed = guest.confirmation().await;
    guest.place(&confirmed).await.assert_status(303);
    let order = order_of(&confirmed.token).await.expect("order");
    assert_eq!(
        (order.shipping, order.total),
        (support::checkout::d("0"), support::checkout::d("5"))
    );
    assert_eq!((order.payment_method, order.shipping_method), (None, None));
}

/// A customer starts with their default address and can pick another of theirs, never one of somebody else.
#[laravel::test(app = support::checkout::create)]
async fn a_customer_picks_from_their_address_book(app: Application) {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let id = customer("ana@example.com").await;
    let other = customer("bob@example.com").await;
    db::query!(
        "INSERT INTO gp247_shop_customer_address (id, customer_id, first_name, last_name, address1, country, created_at, updated_at)
         VALUES ('CAD-second', {id}, 'Ana', 'Lee', '2 Lake View', 'US', now(), now())"
    )
    .insert()
    .await
    .expect("second address");
    db::query!("UPDATE gp247_shop_customer_address SET address1 = 'Secret Street' WHERE customer_id = {other}")
        .update()
        .await
        .expect("address of somebody else");
    let theirs = db::query!("SELECT id FROM gp247_shop_customer_address WHERE customer_id = {other}")
        .scalar::<String>()
        .await
        .expect("address")
        .expect("id");
    let mut ana = Browser::of(&app, "ana@example.com").await;
    ana.add(&mug, "1").await;
    ana.get("/checkout")
        .await
        .assert_see(r#"value="1 Main St""#)
        .assert_see("storefront-checkout-book")
        .assert_see("storefront-checkout-save-address");
    ana.get("/checkout?step=address&address=CAD-second")
        .await
        .assert_see(r#"value="2 Lake View""#);
    let stolen = ana.get(&format!("/checkout?step=address&address={theirs}")).await;
    assert!(!stolen.text().contains("Secret Street"));
}

/// Two stores on one site keep their checkouts apart: an order takes only the goods of its store.
#[laravel::test(app = support::checkout::create)]
async fn each_store_checks_out_its_own_goods(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    vendor_store().await;
    let vase = product(VENDOR, "vase", "Vase", "50").await;
    let confirmed = guest.confirm(CASH).await;
    assert!(!confirmed.html.contains("Vase"));
    guest.place(&confirmed).await;
    let order = order_of(&confirmed.token).await.expect("order");
    assert_eq!(order.subtotal, support::checkout::d("5"));
    assert_eq!(support::checkout::stock(&vase).await.0, support::checkout::d("10"));
}

/// What was confirmed is who orders, where it goes and the comment too: changing one in another tab asks again.
#[laravel::test(app = support::checkout::create)]
async fn an_address_changed_in_another_tab_is_confirmed_again(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let confirmed = guest.confirm(CASH).await;
    guest
        .address(&[("address1", "9 Other St"), ("comment", "Leave it outside")])
        .await
        .assert_status(303);
    guest.delivery().await;
    guest.payment(CASH).await;
    assert_eq!(goes_to(&guest.place(&confirmed).await), "/checkout-confirm");
    assert!(all_orders().await.is_empty());
    let again = guest.confirmation().await;
    assert!(again.html.contains("9 Other St"));
    guest.place(&again).await.assert_status(303);
    assert_eq!(all_orders().await[0].address1, "9 Other St");
}

/// A script whose cart cannot be ordered any more is told where to go, not handed another page.
#[laravel::test(app = support::checkout::create)]
async fn a_script_is_told_that_the_cart_is_empty(app: Application) {
    checkout_ready().await;
    let answer = app
        .post("/checkout-process")
        .json(serde_json::json!({ "step": "address" }))
        .await;
    answer.assert_status(409);
    let body: serde_json::Value = serde_json::from_str(&answer.text()).expect("json");
    assert_eq!(body["ok"], false);
    assert!(
        body["redirect"].as_str().unwrap_or_default().contains("/cart"),
        "{body}"
    );
    let part = app
        .post("/checkout-process")
        .header("hx-request", "true")
        .form(vec![("step", "address")])
        .await;
    assert!(part.header("hx-redirect").unwrap_or_default().contains("/cart"));
}

/// The zero character in a form is dropped, and an id that cannot be one is simply not there.
#[laravel::test(app = support::checkout::create)]
async fn characters_the_database_refuses_do_no_harm(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest
        .address(&[("last_name", "Le\0e"), ("comment", "Ring\0 twice")])
        .await
        .assert_status(303);
    guest.delivery().await;
    guest.payment(CASH).await;
    let confirmed = guest.confirmation().await;
    guest.place(&confirmed).await.assert_status(303);
    assert_eq!(all_orders().await[0].comment, "Ring twice");
    guest.get("/order-success?order=OD%00X").await.assert_status(404);
    guest
        .post("/order-pay", &[("order", "OD'; --")])
        .await
        .assert_status(404);
}
