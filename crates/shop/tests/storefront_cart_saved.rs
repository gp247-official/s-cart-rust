//! Feature-Test: the cart of a signed-in customer is kept for their next visit and joined with what they put in the cart
//! before signing in, whichever way they sign in.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-adr ADR-storefront-customer-cart-mirror

mod support;

use gp247_shop::storefront::application::cart_store;
use gp247_shop::storefront::application::mail::AccountMailKind;
use gp247_shop::storefront::domain::cart::{Cart, CartLine};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::customer::{PASSWORD, customer, customers_ready, letter_link, signed_in};
use support::storefront::{ROOT, VENDOR, VENDOR_DOMAIN, product, vendor_store};

/// Puts `qty` of `product` in the cart of the browser of `visit`.
async fn add(app: &Application, visit: &TestResponse, product: &str, qty: &str) -> TestResponse {
    let added = app
        .post("/cart_add")
        .with_cookies_from(visit)
        .form([("product_id", product), ("qty", qty)])
        .await;
    added.assert_status(303);
    added
}

/// Quantities of the saved cart of `customer` in `store`, as JSON text.
async fn saved(customer: &str, store: &str) -> Option<String> {
    db::query!(
        "SELECT content FROM gp247_shop_shoppingcart
         WHERE identifier = {customer} AND instance = 'default' AND store_id = {store}"
    )
    .scalar::<String>()
    .await
    .unwrap()
}

/// The cart survives signing out and is there again on another browser.
#[laravel::test(app = support::customer::create)]
async fn the_cart_is_there_again_at_the_next_sign_in(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let full = add(&app, &visit, &mug, "2").await;
    assert!(
        saved(&id, ROOT).await.is_some_and(|cart| !cart.contains("Mug")),
        "only ids and quantities are kept"
    );
    app.post("/customer/logout").with_cookies_from(&full).await;

    let again = signed_in(&app, "ana@example.com").await;

    app.get("/cart")
        .with_cookies_from(&again)
        .await
        .assert_see(r#"data-testid="storefront-cart-total">$10.00"#);

    let key = mug.clone();
    let emptied = app
        .post("/cart_remove")
        .with_cookies_from(&again)
        .form([("key", key.as_str())])
        .await;
    emptied.assert_status(303);
    assert_eq!(saved(&id, ROOT).await, None, "an emptied cart leaves nothing behind");
}

/// What a guest put in the cart adds up with the saved cart when they sign in; a product no longer sold is left out
/// and reported.
#[laravel::test(app = support::customer::create)]
async fn signing_in_joins_the_two_carts(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let gone = product(ROOT, "gone", "Gone", "1").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let visit = add(&app, &visit, &mug, "1").await;
    let visit = add(&app, &visit, &gone, "1").await;
    app.post("/customer/logout").with_cookies_from(&visit).await;
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {gone}")
        .update()
        .await
        .unwrap();

    let guest = app.get("/").await;
    let guest = add(&app, &guest, &mug, "2").await;
    let guest = add(&app, &guest, &cup, "1").await;
    let joined = app
        .post("/customer/login")
        .with_cookies_from(&guest)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;

    let cart = app.get("/cart").with_cookies_from(&joined).await;
    cart.assert_see(r#"data-testid="storefront-cart-total">$18.00"#)
        .assert_see("no longer");
    let kept = saved(&id, ROOT).await.unwrap_or_default();
    assert!(
        kept.contains(&mug) && kept.contains(&cup) && !kept.contains(&gone),
        "{kept}"
    );
}

/// A customer signed out by a lock or a new password does not find their cart doubled after signing in again.
#[laravel::test(app = support::customer::create)]
async fn being_signed_out_never_doubles_the_cart(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let full = add(&app, &visit, &mug, "2").await;
    db::query!("UPDATE gp247_shop_customer SET status = 0 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    let out = app.get("/cart").with_cookies_from(&full).await;
    out.assert_see(r#"data-testid="storefront-cart-empty""#);
    db::query!("UPDATE gp247_shop_customer SET status = 1 WHERE id = {id}")
        .update()
        .await
        .unwrap();

    let again = app
        .post("/customer/login")
        .with_cookies_from(&out)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;

    app.get("/cart")
        .with_cookies_from(&again)
        .await
        .assert_see(r#"data-testid="storefront-cart-total">$10.00"#);
}

/// Each store of the site keeps its own cart of the customer.
#[laravel::test(app = support::customer::create)]
async fn each_store_keeps_its_own_cart(app: Application) {
    customers_ready().await;
    vendor_store().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let hat = product(VENDOR, "hat", "Hat", "7").await;
    let visit = signed_in(&app, "ana@example.com").await;
    add(&app, &visit, &mug, "1").await;
    let (from, to) = (r#""store_id":"1""#, format!(r#""store_id":"{VENDOR}""#));
    db::query!(
        "INSERT INTO gp247_shop_shoppingcart (identifier, instance, content, store_id)
         SELECT identifier, instance, replace(replace(content, {mug}, {hat}), {from}, {to}), {VENDOR}
         FROM gp247_shop_shoppingcart WHERE identifier = {id} AND instance = 'default'"
    )
    .insert()
    .await
    .unwrap();

    let again = signed_in(&app, "ana@example.com").await;

    app.get("/cart")
        .with_cookies_from(&again)
        .await
        .assert_see("Mug")
        .assert_dont_see("Hat");
    assert!(saved(&id, VENDOR).await.is_some_and(|cart| cart.contains(&hat)));
}

/// Emptying the cart empties what the page shows: the cart kept for another store of the site stays.
#[laravel::test(app = support::customer::create)]
async fn emptying_the_cart_of_one_store_keeps_the_others(app: Application) {
    customers_ready().await;
    vendor_store().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let hat = product(VENDOR, "hat", "Hat", "7").await;
    let there = app
        .post(format!("http://{VENDOR_DOMAIN}/customer/login"))
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;
    app.post(format!("http://{VENDOR_DOMAIN}/cart_add"))
        .with_cookies_from(&there)
        .form([("product_id", hat.as_str())])
        .await
        .assert_status(303);
    let here = signed_in(&app, "ana@example.com").await;
    add(&app, &here, &mug, "1").await;

    app.post("/cart_clear")
        .with_cookies_from(&here)
        .await
        .assert_status(303);

    app.get("/cart")
        .with_cookies_from(&here)
        .await
        .assert_see(r#"data-testid="storefront-cart-empty""#);
    assert!(saved(&id, ROOT).await.is_none());
    assert!(saved(&id, VENDOR).await.is_some_and(|cart| cart.contains(&hat)));
}

/// Deleting a customer removes their saved cart.
#[laravel::test(app = support::customer::create)]
async fn deleting_a_customer_removes_their_saved_cart(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    add(&app, &visit, &mug, "1").await;

    gp247_shop::shop_admin::application::customer::delete(std::slice::from_ref(&id), &None)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(saved(&id, ROOT).await, None);
}

/// Opening a reset link in a browser that is already signed in neither doubles the customer's cart nor gives one
/// customer's cart to another.
#[laravel::test(app = support::customer::create)]
async fn a_reset_link_opened_while_signed_in_mixes_no_carts(app: Application) {
    customers_ready().await;
    let ana = customer("ana@example.com").await;
    let bob = customer("bob@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    for (signed_in_as, resets, expected) in [
        ("ana@example.com", "ana@example.com", Some("$10.00")),
        ("ana@example.com", "bob@example.com", None),
    ] {
        db::query!("DELETE FROM gp247_shop_shoppingcart")
            .delete()
            .await
            .unwrap();
        let password = if expected.is_none() {
            "Another-horse-7"
        } else {
            PASSWORD
        };
        let visit = app
            .post("/customer/login")
            .form([("email", signed_in_as), ("password", password)])
            .await;
        visit.assert_session_present("_auth.customer.id");
        let full = add(&app, &visit, &mug, "2").await;
        let mail = laravel::mail::fake();
        app.post("/customer/password/email").form([("email", resets)]).await;
        let link = letter_link(&mail, AccountMailKind::Reset).expect("a link");
        let token = link.rsplit('/').next().unwrap_or_default().to_string();

        let done = app
            .post("/customer/password/reset")
            .with_cookies_from(&full)
            .form([
                ("token", token.as_str()),
                ("email", resets),
                ("password", "Another-horse-7"),
                ("password_confirmation", "Another-horse-7"),
            ])
            .await;

        done.assert_session_present("_auth.customer.id");
        let cart = app.get("/cart").with_cookies_from(&done).await;
        match expected {
            Some(total) => {
                cart.assert_see(&format!(r#"data-testid="storefront-cart-total">{total}"#));
            }
            None => {
                cart.assert_see(r#"data-testid="storefront-cart-empty""#);
            }
        }
    }
    assert_eq!(saved(&bob, ROOT).await, None);
    assert!(
        saved(&ana, ROOT).await.is_some(),
        "the other customer's cart stays theirs"
    );
}

/// Changing the cart on one store's domain leaves the cart saved for another store alone.
#[laravel::test(app = support::customer::create)]
async fn changing_one_stores_cart_keeps_the_others(app: Application) {
    customers_ready().await;
    vendor_store().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let hat = product(VENDOR, "hat", "Hat", "7").await;
    let here = signed_in(&app, "ana@example.com").await;
    let there = app
        .post(format!("http://{VENDOR_DOMAIN}/customer/login"))
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;
    app.post(format!("http://{VENDOR_DOMAIN}/cart_add"))
        .with_cookies_from(&there)
        .form([("product_id", hat.as_str())])
        .await
        .assert_status(303);

    add(&app, &here, &mug, "1").await;

    assert!(saved(&id, ROOT).await.is_some_and(|cart| cart.contains(&mug)));
    assert!(saved(&id, VENDOR).await.is_some_and(|cart| cart.contains(&hat)));
}

/// The message after a change names the cart.
#[laravel::test(app = support::customer::create)]
async fn the_message_names_the_cart(app: Application) {
    customers_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let guest = app.get("/").await;

    let added = add(&app, &guest, &mug, "1").await;

    app.get("/cart")
        .with_cookies_from(&added)
        .await
        .assert_see("Add to Cart success")
        .assert_dont_see(":instance");
}

/// A sign-in that fails after the carts were joined is not remembered as done: the guest's cart is joined at the next
/// attempt instead of being dropped.
#[laravel::test(app = support::customer::create)]
async fn a_failed_sign_in_joins_the_guest_cart_at_the_next_attempt(_app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Cart::default();
    guest
        .add(CartLine {
            product_id: mug.clone(),
            options: Default::default(),
            qty: "2".parse().unwrap(),
            store_id: ROOT.to_string(),
        })
        .unwrap();
    let failed: laravel::Result<()> = db::transaction(async |_| {
        cart_store::join(&guest, "browser-of-ana", &id).await?;
        Err(laravel::Error::msg("the sign-in failed after the join"))
    })
    .await;
    assert!(failed.is_err());
    // WHY a short wait: the mark is taken away by a background task once the rollback is seen.
    for _ in 0..30 {
        if !cart_store::joined_before("browser-of-ana", &id).await.unwrap() {
            break;
        }
        laravel::task::sleep(100.milliseconds()).await;
    }

    let joined = cart_store::join(&guest, "browser-of-ana", &id).await.unwrap();

    assert_eq!(joined.cart.lines.len(), 1, "the guest's cart is joined again");
    assert_eq!(joined.cart.count(), "2".parse().unwrap());
}
