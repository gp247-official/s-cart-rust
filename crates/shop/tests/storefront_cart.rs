//! Feature-Test: shoppers fill the cart with plain forms (no JavaScript needed) or through the same endpoints from
//! scripts, with prices always read again from the catalog and quantities checked by one rule.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-attribute-slug-order
// @aidlc-story US-LW-commerce-tracking-events
// @aidlc-adr ADR-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-session-cart
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::storefront::{ROOT, attribute_group, option, product, product_with, promotion, setting, shop_ready};

/// A plain form adds a product and goes back with a message; the cart page then lists it with its total.
#[laravel::test(app = support::storefront::create)]
async fn a_plain_form_adds_to_the_cart_without_javascript(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let added = app
        .post("/cart_add")
        .header("referer", "http://localhost/product/mug")
        .form([("product_id", mug.as_str()), ("qty", "2")])
        .await;
    added.assert_status(303).assert_header("location", "/product/mug");
    let cart = app.get("/cart").with_cookies_from(&added).await;
    cart.assert_ok()
        .assert_see(r#"data-testid="storefront-cart-line""#)
        .assert_see(r#"data-testid="storefront-cart-total">$10.00"#)
        .assert_see("cart.add_to_cart_success");
}

/// The form, a script call and a JSON call give the same cart total for the same change.
#[laravel::test(app = support::storefront::create)]
async fn form_script_and_json_answers_give_the_same_total(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let form = app
        .post("/cart_add")
        .form([("product_id", mug.as_str()), ("qty", "3")])
        .await;
    let by_form = app.get("/cart").with_cookies_from(&form).await;
    by_form.assert_see(r#"data-testid="storefront-cart-total">$15.00"#);
    let partial = app
        .post("/cart_add")
        .header("hx-request", "true")
        .form([("product_id", mug.as_str()), ("qty", "3")])
        .await;
    partial
        .assert_ok()
        .assert_see(r#"data-testid="storefront-cart-total">$15.00"#);
    let trigger = partial.header("hx-trigger").unwrap_or_default().to_string();
    assert!(
        trigger.contains("gp247:cart-updated") && trigger.contains("\"count\":\"3\""),
        "{trigger}"
    );
    let by_json = app
        .post("/cart_add")
        .header("accept", "application/json")
        .json(json!({ "product_id": mug, "qty": "3" }))
        .await;
    by_json
        .assert_ok()
        .assert_json(json!({ "ok": true, "cart_summary": { "count": "3", "total": "15.00" } }));
}

/// A line's price is the running promotion price plus the add-on price of the chosen option, read from the
/// catalog; an option of another product or a missing choice is refused.
#[laravel::test(app = support::storefront::create)]
async fn the_line_price_adds_the_option_price_to_the_promotion_price(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "shirt", "Shirt", "100").await;
    promotion(&shirt, "80").await;
    let size = attribute_group(ROOT, "Size").await;
    let large = option(&shirt, &size, "L", "12.50").await;
    let other = product(ROOT, "cap", "Cap", "10").await;
    let foreign = option(&other, &size, "XL", "1").await;
    let group_field = format!("attr[{size}]");
    let added = app
        .post("/cart_add")
        .form([
            ("product_id", shirt.as_str()),
            ("qty", "1"),
            (group_field.as_str(), large.as_str()),
        ])
        .await;
    let cart = app.get("/cart").with_cookies_from(&added).await;
    cart.assert_see(r#"data-testid="storefront-cart-line-price">$92.50"#)
        .assert_see("Size: L");
    let foreign_add = app
        .post("/cart_add")
        .header("accept", "application/json")
        .json(json!({ "product_id": shirt, "attr": { size.clone(): foreign } }))
        .await;
    foreign_add
        .assert_status(422)
        .assert_json(json!({ "ok": false, "message": "cart.please_select_attribute" }));
    let missing = app
        .post("/cart_add")
        .header("accept", "application/json")
        .json(json!({ "product_id": shirt }))
        .await;
    missing.assert_status(422);
}

/// Quantities must be positive (and whole while decimal quantities are off); setting a line to 0 removes it.
#[laravel::test(app = support::storefront::create)]
async fn quantities_must_be_positive_and_zero_removes_the_line(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    for qty in ["0", "-1", "abc", "1.5"] {
        let refused = app
            .post("/cart_add")
            .header("accept", "application/json")
            .json(json!({ "product_id": mug, "qty": qty }))
            .await;
        refused.assert_status(422).assert_json(json!({ "ok": false }));
    }
    let added = app
        .post("/cart_add")
        .form([("product_id", mug.as_str()), ("qty", "2")])
        .await;
    let key = mug.clone();
    let updated = app
        .post("/update_to_cart")
        .with_cookies_from(&added)
        .form([("key", key.as_str()), ("qty", "0")])
        .await;
    app.get("/cart")
        .with_cookies_from(&updated)
        .await
        .assert_see("storefront-cart-empty");
}

/// More than the stock is refused while stock is managed; a product switched off leaves the cart with a notice.
#[laravel::test(app = support::storefront::create)]
async fn stock_limits_additions_and_unavailable_products_leave_the_cart(app: Application) {
    shop_ready().await;
    let lamp = product_with(ROOT, "lamp", "Lamp", "30", "", 2).await;
    let too_many = app
        .post("/cart_add")
        .header("accept", "application/json")
        .json(json!({ "product_id": lamp, "qty": "3" }))
        .await;
    too_many
        .assert_status(422)
        .assert_json(json!({ "message": "cart.item_over_qty" }));
    let added = app
        .post("/cart_add")
        .form([("product_id", lamp.as_str()), ("qty", "2")])
        .await;
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {lamp}")
        .update()
        .await
        .expect("off");
    let cart = app.get("/cart").with_cookies_from(&added).await;
    cart.assert_ok()
        .assert_see("storefront-cart-empty")
        .assert_see("cart.item_removed_unavailable");
}

/// Removing a line and emptying the cart are POST forms protected against cross-site requests.
#[laravel::test(app = support::storefront::create)]
async fn removing_and_clearing_need_a_same_site_post(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let added = app.post("/cart_add").form([("product_id", mug.as_str())]).await;
    // WHY 404: routes match by method (Laravel for Rust 0.4, as in Laravel), so a GET falls through to the CMS page
    // route `GET /{alias}`, which has no such page; what matters is that a GET never empties the cart.
    app.get("/cart_clear")
        .with_cookies_from(&added)
        .await
        .assert_not_found();
    app.get("/cart")
        .with_cookies_from(&added)
        .await
        .assert_ok()
        .assert_see("Mug")
        .assert_dont_see("storefront-cart-empty");
    app.post("/cart_clear")
        .with_cookies_from(&added)
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_status(403);
    let removed = app
        .post("/cart_remove")
        .with_cookies_from(&added)
        .form([("key", mug.as_str())])
        .await;
    app.get("/cart")
        .with_cookies_from(&removed)
        .await
        .assert_see("storefront-cart-empty");
}

/// The product page carries `view_item`; adding with a plain form carries `add_to_cart` (SKU, name, price, value) to the
/// next page, whichever it is, once; neither holds personal data.
#[laravel::test(app = support::storefront::create)]
async fn commerce_events_reach_the_page_without_personal_data(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let page = app.get("/product/mug").await;
    page.assert_ok()
        .assert_see(r#"id="gp247-commerce-events""#)
        .assert_see("view_item");
    let added = app
        .post("/cart_add")
        .header("referer", "http://localhost/product/mug")
        .form([("product_id", mug.as_str()), ("qty", "2")])
        .await;
    added.assert_status(303).assert_header("location", "/product/mug");
    // WHY the product page: the event must reach whatever page the plain form goes back to, not only the cart.
    let next = app.get("/product/mug").with_cookies_from(&added).await;
    next.assert_see("add_to_cart")
        .assert_see(r#""sku":"MUG""#)
        .assert_see(r#""value":"10.00""#)
        .assert_see(r#""name":"Mug""#)
        .assert_dont_see("email");
    let after = app.get("/cart").with_cookies_from(&next).await;
    after.assert_dont_see("add_to_cart");
}

/// A store that stops showing its prices lists what was in the cart already, without any amount, in every kind of answer.
#[laravel::test(app = support::storefront::create)]
async fn a_cart_from_before_tells_no_price_where_prices_are_hidden(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "7").await;
    let color = attribute_group(ROOT, "Color").await;
    let blue = option(&mug, &color, "Blue", "3").await;
    let field = format!("attr[{color}]");
    let added = app
        .post("/cart_add")
        .form([
            ("product_id", mug.as_str()),
            ("qty", "2"),
            (field.as_str(), blue.as_str()),
        ])
        .await;
    let amounts = ["$10.00", "$20.00", "$3.00", "10.00", "20.00", "30.00"];
    let cart = app.get("/cart").with_cookies_from(&added).await;
    cart.assert_ok().assert_see("$20.00").assert_see("$3.00");

    setting("product_price", "0").await;
    let cart = app.get("/cart").with_cookies_from(&added).await;
    cart.assert_ok()
        .assert_see(r#"data-testid="storefront-cart-line""#)
        .assert_see("Blue")
        .assert_dont_see("storefront-cart-total");
    let key = cart
        .text()
        .split(r#"name="key" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next().map(str::to_owned));
    let key = key.expect("the key of the line");
    let changed = app
        .post("/update_to_cart")
        .with_cookies_from(&added)
        .header("accept", "application/json")
        .form([("key", key.as_str()), ("qty", "3")])
        .await;
    changed
        .assert_ok()
        .assert_json_path("cart_summary.count", "3")
        .assert_json_path("cart_summary.total", "");
    for answer in [&cart, &changed] {
        for amount in amounts {
            assert!(!answer.text().contains(amount), "{amount}: {}", answer.text());
        }
    }
}
