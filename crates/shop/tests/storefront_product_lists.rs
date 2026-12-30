//! Feature-Test: shoppers keep a wish list and a comparison list with plain forms (no JavaScript needed) or through the
//! same endpoints from scripts; a product is in a list at most once, the comparison holds four products, and the shop
//! can switch either list off.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-product-lists
// @aidlc-adr ADR-storefront-product-list-screens

mod support;

use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use support::storefront::{ROOT, VENDOR, product, setting, shop_ready, vendor_store};

/// Sends `product` to `path` with a plain form on the browser of `visit`.
async fn post(app: &Application, visit: Option<&TestResponse>, path: &str, product: &str) -> TestResponse {
    let request = app.post(path).form([("product_id", product)]);
    match visit {
        Some(visit) => request.with_cookies_from(visit).await,
        None => request.await,
    }
}

/// A guest adds products to the wish list with plain forms and finds them on the list page in the order added; adding
/// one again changes nothing.
#[laravel::test(app = support::storefront::create)]
async fn a_guest_keeps_a_wish_list_in_the_order_added(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let first = post(&app, None, "/wishlist_add", &cup).await;
    first.assert_status(303);
    let second = post(&app, Some(&first), "/wishlist_add", &mug).await;
    let again = post(&app, Some(&second), "/wishlist_add", &cup).await;
    again.assert_status(303);

    let page = app.get("/wishlist").with_cookies_from(&again).await;

    page.assert_ok()
        .assert_see(r#"data-testid="storefront-wishlist""#)
        .assert_see_in_order(&["Cup", "Mug"])
        .assert_see(r#"data-gp247-wishlist-count>2<"#)
        .assert_see(r#"data-testid="storefront-product-wishlist-remove-form""#);
    assert_eq!(
        page.text().matches(r#"data-testid="storefront-product-card""#).count(),
        2
    );
}

/// The comparison holds four products: a fifth is refused with a message, a product already compared is still fine.
#[laravel::test(app = support::storefront::create)]
async fn the_comparison_holds_four_products(app: Application) {
    shop_ready().await;
    let mut visit: Option<TestResponse> = None;
    let mut ids = Vec::new();
    for name in ["a", "b", "c", "d", "e"] {
        ids.push(product(ROOT, name, &format!("Product {name}"), "5").await);
    }
    for id in &ids[..4] {
        visit = Some(post(&app, visit.as_ref(), "/compare_add", id).await);
    }
    let visit = visit.expect("a browser");

    let fifth = app
        .post("/compare_add")
        .with_cookies_from(&visit)
        .header("accept", "application/json")
        .json(json!({ "product_id": ids[4] }))
        .await;
    let known = app
        .post("/compare_add")
        .with_cookies_from(&visit)
        .header("accept", "application/json")
        .json(json!({ "product_id": ids[0] }))
        .await;

    fifth
        .assert_status(422)
        .assert_json(json!({ "ok": false, "message": "cart.compare_full", "in_list": false, "count": 4 }));
    known
        .assert_ok()
        .assert_json(json!({ "ok": true, "in_list": true, "count": 4 }));
    app.get("/compare")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see_in_order(&["Product a", "Product b", "Product c", "Product d"])
        .assert_dont_see("Product e");
}

/// Products of another store, switched off or not approved cannot be added to a list.
#[laravel::test(app = support::storefront::create)]
async fn only_products_shown_in_this_store_can_be_added(app: Application) {
    shop_ready().await;
    vendor_store().await;
    let other = product(VENDOR, "hat", "Hat", "7").await;
    let hidden = product(ROOT, "hidden", "Hidden", "7").await;
    let pending = product(ROOT, "pending", "Pending", "7").await;
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {hidden}")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_product SET approve = 0 WHERE id = {pending}")
        .update()
        .await
        .unwrap();

    for id in [&other, &hidden, &pending, &"PRD-nothing".to_string()] {
        app.post("/wishlist_add")
            .header("accept", "application/json")
            .json(json!({ "product_id": id }))
            .await
            .assert_status(422)
            .assert_json(json!({ "ok": false, "message": "cart.item_not_found" }));
    }
}

/// Removing takes one product out; emptying a list leaves the other list as it is.
#[laravel::test(app = support::storefront::create)]
async fn removing_and_emptying_change_only_what_was_asked(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let visit = post(&app, None, "/wishlist_add", &mug).await;
    let visit = post(&app, Some(&visit), "/wishlist_add", &cup).await;
    let visit = post(&app, Some(&visit), "/compare_add", &mug).await;

    let removed = post(&app, Some(&visit), "/wishlist_remove", &mug).await;
    removed.assert_status(303);
    app.get("/wishlist")
        .with_cookies_from(&removed)
        .await
        .assert_see("Cup")
        .assert_dont_see(">Mug<");
    let emptied = app.post("/wishlist_clear").with_cookies_from(&removed).await;
    emptied.assert_status(303);

    app.get("/wishlist")
        .with_cookies_from(&emptied)
        .await
        .assert_see(r#"data-testid="storefront-wishlist-empty""#);
    app.get("/compare")
        .with_cookies_from(&emptied)
        .await
        .assert_see(r#"data-testid="storefront-compare-product""#);
}

/// A plain form goes back to the page it came from with a message; a script gets an event with the new state and,
/// only when it came from the list page, that page; JSON gets the outcome. Counts are those after the change.
#[laravel::test(app = support::storefront::create)]
async fn forms_scripts_and_json_get_the_state_after_the_change(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let form = app
        .post("/wishlist_add")
        .header("referer", "http://localhost/product/mug")
        .form([("product_id", mug.as_str())])
        .await;
    form.assert_status(303).assert_header("location", "/product/mug");
    app.get("/product/mug")
        .with_cookies_from(&form)
        .await
        .assert_see("cart.add_to_cart_success")
        .assert_see(r#"data-gp247-wishlist-count>1<"#);

    let from_listing = app
        .post("/compare_add")
        .with_cookies_from(&form)
        .header("hx-request", "true")
        .form([("product_id", mug.as_str())])
        .await;
    from_listing.assert_ok();
    assert_eq!(
        from_listing.text(),
        "",
        "a page other than the list gets the event only"
    );
    let trigger = from_listing.header("hx-trigger").unwrap_or_default().to_string();
    assert!(
        trigger.contains("gp247:list-updated")
            && trigger.contains(r#""list":"compare""#)
            && trigger.contains(r#""in_list":true"#)
            && trigger.contains(r#""count":1"#),
        "{trigger}"
    );

    let from_page = app
        .post("/compare_remove")
        .with_cookies_from(&from_listing)
        .header("hx-request", "true")
        .form([("product_id", mug.as_str()), ("region", "compare")])
        .await;
    from_page
        .assert_ok()
        .assert_see(r#"data-gp247-region="compare""#)
        .assert_see(r#"data-testid="storefront-compare-empty""#);
    assert!(
        from_page
            .header("hx-trigger")
            .unwrap_or_default()
            .contains(r#""in_list":false"#)
    );

    app.post("/wishlist_remove")
        .with_cookies_from(&from_page)
        .header("accept", "application/json")
        .json(json!({ "product_id": mug }))
        .await
        .assert_ok()
        .assert_json(json!({ "ok": true, "list": "wishlist", "product_id": mug, "in_list": false, "count": 0 }));
}

/// A refused change sent by a script still answers 200, so the script does not send the form again.
#[laravel::test(app = support::storefront::create)]
async fn a_refusal_to_a_script_is_an_event_not_an_error(app: Application) {
    shop_ready().await;
    let refused = app
        .post("/wishlist_add")
        .header("hx-request", "true")
        .form([("product_id", "PRD-nothing")])
        .await;
    refused.assert_ok();
    let trigger = refused.header("hx-trigger").unwrap_or_default().to_string();
    assert!(
        trigger.contains(r#""ok":false"#) && trigger.contains("cart.item_not_found"),
        "{trigger}"
    );
}

/// A list the shop switches off has no buttons or links and takes no new product, but its page still shows and
/// empties what the shopper kept.
#[laravel::test(app = support::storefront::create)]
async fn a_list_switched_off_takes_nothing_new_but_can_be_emptied(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let kept = post(&app, None, "/compare_add", &mug).await;
    setting("product_use_button_compare", "0").await;

    app.get("/product/mug")
        .with_cookies_from(&kept)
        .await
        .assert_ok()
        .assert_dont_see("storefront-product-compare-add")
        .assert_dont_see("storefront-visitor-compare")
        .assert_see("storefront-product-wishlist-add");
    app.post("/compare_add")
        .with_cookies_from(&kept)
        .header("accept", "application/json")
        .json(json!({ "product_id": mug }))
        .await
        .assert_status(404)
        .assert_json(json!({ "ok": false, "message": "cart.list_disabled" }));
    app.get("/compare")
        .with_cookies_from(&kept)
        .await
        .assert_ok()
        .assert_see("Mug");
    let emptied = app.post("/compare_clear").with_cookies_from(&kept).await;
    app.get("/compare")
        .with_cookies_from(&emptied)
        .await
        .assert_see(r#"data-testid="storefront-compare-empty""#);
}

/// A product no longer sold leaves the list when the list is shown; one only missing a text in this language stays.
#[laravel::test(app = support::storefront::create)]
async fn a_product_no_longer_sold_leaves_the_list(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let visit = post(&app, None, "/wishlist_add", &mug).await;
    let visit = post(&app, Some(&visit), "/wishlist_add", &cup).await;
    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE id = {mug}")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_product_description SET lang = 'xx' WHERE product_id = {cup}")
        .update()
        .await
        .unwrap();

    let page = app.get("/wishlist").with_cookies_from(&visit).await;
    page.assert_see(r#"data-testid="storefront-wishlist-empty""#);
    db::query!("UPDATE gp247_shop_product_description SET lang = 'en' WHERE product_id = {cup}")
        .update()
        .await
        .unwrap();

    app.get("/wishlist")
        .with_cookies_from(&page)
        .await
        .assert_see("Cup")
        .assert_dont_see(">Mug<")
        .assert_see(r#"data-gp247-wishlist-count>1<"#);
}

/// A list change from another site is refused like every other form.
#[laravel::test(app = support::storefront::create)]
async fn a_list_change_from_another_site_is_refused(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    app.post("/wishlist_add")
        .header("sec-fetch-site", "cross-site")
        .form([("product_id", mug.as_str())])
        .await
        .assert_status(403);
}
