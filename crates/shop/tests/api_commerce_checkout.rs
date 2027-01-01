//! Feature-Test: an application walks a shopper through the checkout — address, delivery, payment, totals — one call each, under the
//! rules of the site's own checkout.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-checkout-address
// @aidlc-story US-api-commerce-checkout-shipping-methods
// @aidlc-story US-api-commerce-checkout-payment-methods
// @aidlc-story US-api-commerce-checkout-totals
// @aidlc-story US-api-commerce-multi-store-checkout

#[path = "../../core/tests/support/api.rs"]
mod api;
mod support;

use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use api::{assert_described, assert_refused, body};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::address::{TestAddressProviders, countries, show_fields};
use support::buyer::{Buyer, figure};
use support::checkout::{CARRIER, CASH, CASH_NOTE, DELIVERS, FEE_CENTS, ONLINE, checkout_ready, configure, create};
use support::customer::customer;
use support::storefront::{ROOT, VENDOR, product, setting};

/// A shop with a mug, and a guest who has one in the cart.
async fn guest_with_a_mug(app: &Application) -> Buyer {
    checkout_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut guest = Buyer::new(app);
    guest.add(&mug, 1).await;
    guest
}

/// The refusal of `method path`.
async fn refused(buyer: &Buyer, method: &str, path: &str, sent: Option<Value>, status: u16, code: &str) -> Value {
    let answer = buyer.send(method, path, sent, &[]).await;
    assert_refused(&answer, status, code);
    body(&answer)
}

/// Every step is kept between two calls, and the totals follow.
#[laravel::test(app = with_links)]
async fn the_steps_are_kept_between_calls(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let start = guest.get("/checkout").await;
    assert_described(&start, "CheckoutState");
    assert_eq!(
        (&start["address"], &start["shipping_method"], &start["payment_method"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
    assert_eq!(figure(&guest.get("/checkout/totals").await, "total"), 5);

    refused(
        &guest,
        "GET",
        "/checkout/shipping-methods",
        None,
        422,
        "address_required",
    )
    .await;
    let given = guest.address(json!({ "first_name": "<b>Ana</b>" })).await;
    assert_described(&given, "CheckoutState");
    assert_eq!(
        (&given["address"]["address1"], &given["address"]["comment"]),
        (&json!("1 Main St"), &json!("Ring twice"))
    );

    let offered = guest.get("/checkout/shipping-methods").await;
    assert_described(&offered, "FrontCheckoutShippingMethodsResult");
    let rate = &offered["rates"][0];
    assert_eq!(
        (&rate["plugin_key"], &rate["amount"], &rate["eta_max_days"]),
        (&json!(CARRIER), &json!(3), &json!(4))
    );
    assert_eq!(
        (&offered["required"], &offered["selected"], &offered["unquotable"]),
        (&json!(true), &Value::Null, &json!([]))
    );
    let chosen = guest
        .put(
            "/checkout/shipping-method",
            json!({ "rate_id": rate["id"], "amount": 0 }),
        )
        .await;
    assert_eq!(chosen["shipping_method"]["amount"], 3, "the price is the carrier's");
    assert_eq!(guest.get("/checkout/shipping-methods").await["selected"], rate["id"]);

    let methods = guest.get("/checkout/payment-methods").await;
    assert_described(&methods, "FrontCheckoutPaymentMethodsResult");
    let told: Vec<_> = methods["methods"]
        .as_array()
        .expect("methods")
        .iter()
        .map(|m| (m["key"].clone(), m["type"].clone(), m["note"].clone()))
        .collect();
    assert_eq!(
        told,
        [
            (json!(CASH), json!("none"), json!(CASH_NOTE)),
            (json!(ONLINE), json!("hosted"), json!(""))
        ]
    );
    assert_eq!(
        guest.put("/checkout/payment-method", json!({ "key": CASH })).await["payment_method"],
        CASH
    );

    let totals = guest.get("/checkout/totals").await;
    assert_described(&totals, "CheckoutTotals");
    assert_eq!(
        (
            figure(&totals, "subtotal"),
            figure(&totals, "shipping"),
            figure(&totals, "total")
        ),
        (json!(5), json!(3), json!(8))
    );
}

/// The address follows the form of the site: what is missing or wrong is named, and another address asks for the delivery again.
#[laravel::test(app = create)]
async fn the_address_follows_the_form_of_the_site(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let wrong = json!({ "first_name": "", "email": "nobody", "address1": "1 Main St", "country": "US", "comment": "x".repeat(301) });
    let told = refused(
        &guest,
        "PUT",
        "/checkout/address",
        Some(wrong),
        422,
        "validation_failed",
    )
    .await;
    for field in ["first_name", "email", "comment"] {
        assert!(told["errors"][field].is_array(), "{field}: {told}");
    }
    let nested = refused(
        &guest,
        "PUT",
        "/checkout/address",
        Some(json!({ "city": ["a"] })),
        422,
        "validation_failed",
    )
    .await;
    assert!(nested["errors"]["city"].is_array());
    assert_eq!(guest.get("/checkout").await["address"], Value::Null, "nothing was kept");

    guest.address(json!({})).await;
    guest.delivery().await;
    assert!(
        !guest.address(json!({})).await["shipping_method"].is_null(),
        "the same address keeps its delivery"
    );
    assert!(guest.address(json!({ "address1": "9 Far Away" })).await["shipping_method"].is_null());
}

/// A customer picks an address of their own book and may change it; the address of somebody else is not there.
#[laravel::test(app = create)]
async fn an_address_comes_from_the_customers_own_book(app: Application) {
    checkout_ready().await;
    customer("ana@example.com").await;
    customer("bo@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let (mut ana, mut bo) = (
        Buyer::of(&app, "ana@example.com").await,
        Buyer::of(&app, "bo@example.com").await,
    );
    let home = json!({ "first_name": "Ana", "last_name": "Home", "phone": "0901234567", "address1": "7 Oak Street", "country": "US" });
    let answer = ana.send("POST", "/member/address", Some(home), &[]).await;
    let id = ana.data(&answer, 201)["id"].clone();
    ana.add(&mug, 1).await;
    bo.add(&mug, 1).await;
    let taken = ana
        .put(
            "/checkout/address",
            json!({ "address_id": id, "address1": "8 Oak Street" }),
        )
        .await;
    let address = &taken["address"];
    assert_eq!(
        (&address["address1"], &address["first_name"], &address["email"]),
        (&json!("8 Oak Street"), &json!("Ana"), &json!("ana@example.com"))
    );
    refused(
        &bo,
        "PUT",
        "/checkout/address",
        Some(json!({ "address_id": id })),
        404,
        "not_found",
    )
    .await;
    let mut guest = Buyer::new(&app);
    guest.add(&mug, 1).await;
    refused(
        &guest,
        "PUT",
        "/checkout/address",
        Some(json!({ "address_id": id })),
        404,
        "not_found",
    )
    .await;
    assert_eq!(
        guest.address(json!({ "save_address": true })).await["save_address"],
        false,
        "a guest has no book"
    );
}

/// What is not offered is not taken: another delivery, another way to pay, a step the shop does not ask for.
#[laravel::test(app = create)]
async fn only_what_is_offered_is_taken(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let rate = |id: &str| Some(json!({ "rate_id": id }));
    refused(
        &guest,
        "PUT",
        "/checkout/shipping-method",
        rate("TestPost"),
        422,
        "method_unavailable",
    )
    .await;
    guest.address(json!({})).await;
    refused(
        &guest,
        "PUT",
        "/checkout/shipping-method",
        rate("free"),
        422,
        "method_unavailable",
    )
    .await;
    refused(
        &guest,
        "PUT",
        "/checkout/shipping-method",
        Some(json!({})),
        422,
        "validation_failed",
    )
    .await;
    refused(
        &guest,
        "PUT",
        "/checkout/payment-method",
        Some(json!({ "key": "Bitcoin" })),
        422,
        "method_unavailable",
    )
    .await;
    refused(
        &guest,
        "PUT",
        "/checkout/payment-method",
        Some(json!({})),
        422,
        "validation_failed",
    )
    .await;
    DELIVERS.store(false, Ordering::SeqCst);
    let mut other = guest_of_the_same_shop(&app).await;
    other.address(json!({ "address1": "1 Island" })).await;
    let none = other.get("/checkout/shipping-methods").await;
    assert_eq!((&none["rates"], &none["unquotable"]), (&json!([]), &json!([CARRIER])));

    setting("use_shipping", "0").await;
    setting("use_payment", "0").await;
    assert_eq!(guest.get("/checkout/shipping-methods").await["required"], false);
    let methods = guest.get("/checkout/payment-methods").await;
    assert_eq!((&methods["required"], &methods["methods"]), (&json!(false), &json!([])));
    refused(
        &guest,
        "PUT",
        "/checkout/shipping-method",
        rate("x"),
        422,
        "method_unavailable",
    )
    .await;
    refused(
        &guest,
        "PUT",
        "/checkout/payment-method",
        Some(json!({ "key": CASH })),
        422,
        "method_unavailable",
    )
    .await;
}

/// Another guest with the mug of [`guest_with_a_mug`].
async fn guest_of_the_same_shop(app: &Application) -> Buyer {
    let mug: String = db::query!("SELECT id FROM gp247_shop_product WHERE alias = 'mug'")
        .scalar()
        .await
        .expect("read")
        .expect("the mug");
    let mut guest = Buyer::new(app);
    guest.add(&mug, 1).await;
    guest
}

/// The price of a delivery holds for half an hour; after that the totals tell what the carrier asks now.
#[laravel::test(app = create)]
async fn the_totals_ask_the_carrier_again(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    guest.address(json!({})).await;
    guest.delivery().await;
    FEE_CENTS.store(450, Ordering::SeqCst);
    app.travel(31.minutes());
    assert_eq!(figure(&guest.get("/checkout/totals").await, "shipping"), 4.5);
}

/// There is nothing to check out without a cart, in another store, or with a quantity nobody may order.
#[laravel::test(app = create)]
async fn a_checkout_needs_a_cart_of_this_store(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    for path in [
        "/checkout",
        "/checkout/totals",
        "/checkout/shipping-methods",
        "/checkout/payment-methods",
    ] {
        refused(&Buyer::new(&app), "GET", path, None, 422, "cart_empty").await;
        refused(
            &guest,
            "GET",
            &format!("{path}?store_id={VENDOR}"),
            None,
            422,
            "cart_empty",
        )
        .await;
    }
    assert_eq!(guest.get(&format!("/checkout?store_id={ROOT}")).await["store_id"], ROOT);
    let elsewhere = Some(json!({ "key": CASH, "store_id": VENDOR }));
    refused(&guest, "PUT", "/checkout/payment-method", elsewhere, 422, "cart_empty").await;
    let half = r#"{"version":1,"lines":{"P":{"product_id":"P","options":{},"qty":"0.5","store_id":"1"}}}"#;
    let mug: String = db::query!("SELECT id FROM gp247_shop_product WHERE alias = 'mug'")
        .scalar()
        .await
        .expect("read")
        .expect("mug");
    let half = half.replace("\"P\"", &format!("\"{mug}\""));
    db::query!("UPDATE gp247_shop_shoppingcart SET content = {half} WHERE instance = 'default'")
        .update()
        .await
        .expect("change");
    refused(&guest, "GET", "/checkout", None, 422, "invalid_quantity").await;
}

/// Where the shop asks customers to confirm their address of e-mail, the application is no way around it.
#[laravel::test(app = create)]
async fn an_unconfirmed_customer_cannot_check_out(app: Application) {
    checkout_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    ana.add(&mug, 1).await;
    setting("customer_verify", "1").await;
    setting("email_action_mode", "1").await;
    db::query!("UPDATE gp247_shop_customer SET email_verified_at = NULL WHERE id = {id}")
        .update()
        .await
        .expect("unconfirm");
    refused(&ana, "GET", "/checkout", None, 403, "email_not_verified").await;
    assert_eq!(ana.get("/cart").await["line_count"], 1, "the cart is still theirs");
}

/// A site that can send payers back.
fn with_links() -> Application {
    static SECRET: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));
    configure().with_env("GP247_SECRET_KEY", SECRET.as_str()).create()
}

/// Without its secret key a site cannot give a payer a page to come back to, so an application is not offered what could never be
/// paid.
#[laravel::test(app = create)]
async fn online_payment_needs_payment_links(app: Application) {
    let mut guest = guest_with_a_mug(&app).await;
    let offered = guest.get("/checkout/payment-methods").await;
    assert_eq!(offered["methods"].as_array().map(Vec::len), Some(1));
    assert_eq!(offered["methods"][0]["key"], CASH);
    refused(
        &guest,
        "PUT",
        "/checkout/payment-method",
        Some(json!({ "key": ONLINE })),
        422,
        "method_unavailable",
    )
    .await;
}

/// Where the shop gives its prices on request, the totals do not tell them either.
#[laravel::test(app = create)]
async fn hidden_prices_are_not_told_by_the_totals(app: Application) {
    let guest = guest_with_a_mug(&app).await;
    setting("product_price", "0").await;
    refused(&guest, "GET", "/checkout/totals", None, 422, "product_unavailable").await;
}

fn with_places() -> Application {
    configure()
        .with_providers(|providers| {
            providers.add(TestAddressProviders);
        })
        .create()
}

/// An address of the book goes to the order with the codes its places were picked with, and is checked like one typed now.
#[laravel::test(app = with_places)]
async fn an_address_of_the_book_keeps_its_places(app: Application) {
    checkout_ready().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let mut ana = Buyer::of(&app, "ana@example.com").await;
    ana.add(&mug, 1).await;
    let home = json!({
        "first_name": "Ana", "last_name": "Lee", "phone": "0901234567", "address1": "7 Oak Street", "country": "VN",
        "city": "Thành phố Hà Nội", "city_code": "01", "ward": "Phường Ba Đình", "ward_code": "00004",
    });
    let answer = ana.send("POST", "/member/address", Some(home), &[]).await;
    let id = ana.data(&answer, 201)["id"].clone();
    let taken = ana.put("/checkout/address", json!({ "address_id": id })).await;
    let places = &taken["address"]["address_meta"]["components"];
    assert_eq!(
        (&places["province"]["code"], &places["ward"]["code"]),
        (&json!("01"), &json!("00004")),
        "{taken}"
    );

    // The list changed since the address was kept: it is refused as it would be on the form.
    let stale = json!({ "provider": "FakeVN", "country": "VN", "components": { "province": { "code": "01" }, "ward": { "code": "99999" } } });
    let (stale, id) = (stale.to_string(), id.as_str().expect("id").to_owned());
    db::query!("UPDATE gp247_shop_customer_address SET ward = 'Gone', address_meta = {stale} WHERE id = {id}")
        .update()
        .await
        .expect("an old address");
    let told = refused(
        &ana,
        "PUT",
        "/checkout/address",
        Some(json!({ "address_id": id })),
        422,
        "validation_failed",
    )
    .await;
    assert!(told["errors"]["ward"].is_array(), "{told}");
}
