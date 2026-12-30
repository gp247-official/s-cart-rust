//! Feature-Test: the wish list (S08) and comparison (S09) pages render with the base screens, every product card says
//! whether the product is in the shopper's lists, the header counts them, and the two pages are private addresses of
//! the shop.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-product-list-screens

mod support;

use gp247_front::front_admin::application::layout_pages::LayoutPages;
use gp247_front::seo::application::registry::registry;
use laravel::testing::prelude::*;
use support::storefront::{ROOT, brand, product, product_with, setting, shop_ready, with_brand};

/// Empty lists render their empty message; the comparison shows each product's SKU, brand, price, availability and
/// summary side by side.
#[laravel::test(app = support::storefront::create)]
async fn the_list_pages_render_empty_and_full(app: Application) {
    shop_ready().await;
    app.get("/wishlist")
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-wishlist-empty""#);
    app.get("/compare")
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-compare-empty""#);
    let shirt = product_with(ROOT, "shirt", "Shirt", "20", "Soft cotton", 5).await;
    let maker = brand(ROOT, "acme", "Acme").await;
    with_brand(&shirt, &maker).await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = app.post("/compare_add").form([("product_id", shirt.as_str())]).await;
    let visit = app
        .post("/compare_add")
        .with_cookies_from(&visit)
        .form([("product_id", mug.as_str())])
        .await;

    app.get("/compare")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see_in_order(&["Shirt", "Mug"])
        .assert_see(r#"data-testid="storefront-compare-sku""#)
        .assert_see("Acme")
        .assert_see(r#"data-testid="storefront-compare-price">$20.00"#)
        .assert_see("Soft cotton")
        .assert_see(r#"data-testid="storefront-compare-add-to-cart""#)
        .assert_see(r#"data-gp247-compare-count>2<"#);
}

/// Cards of the listing and the product page show "remove" for a product in a list and "add" for the others; the
/// other form is there but hidden, for scripts to swap.
#[laravel::test(app = support::storefront::create)]
async fn cards_show_whether_a_product_is_in_a_list(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let visit = app.post("/wishlist_add").form([("product_id", mug.as_str())]).await;

    let listing = app.get("/product").with_cookies_from(&visit).await;
    listing.assert_ok().assert_see_html(&format!(
        r#"data-gp247-list="wishlist:{mug}" data-gp247-list-action="remove" data-testid"#
    ));
    listing.assert_see_html(&format!(
        r#"data-gp247-list="wishlist:{mug}" data-gp247-list-action="add" hidden"#
    ));
    listing.assert_see_html(&format!(
        r#"data-gp247-list="wishlist:{cup}" data-gp247-list-action="remove" hidden"#
    ));
    app.get("/product/mug")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see_html(&format!(
            r#"data-gp247-list="compare:{mug}" data-gp247-list-action="add" data-testid"#
        ))
        .assert_see(r#"data-testid="storefront-visitor-wishlist""#)
        .assert_see(r#"data-gp247-wishlist-count>1<"#);
}

/// The list pages answer at their `.html` address, are kept out of search engines, their paths cannot be taken by a
/// content page, and administrators can place layout blocks on them.
#[laravel::test(app = support::storefront::create)]
async fn the_list_pages_are_private_addresses_of_the_shop(app: Application) {
    shop_ready().await;
    let noindex = r#"<meta name="robots" content="noindex, follow">"#;
    app.get("/wishlist.html").await.assert_ok().assert_see(noindex);
    app.get("/compare.html").await.assert_ok().assert_see(noindex);
    let seo = registry().await;
    assert!(seo.is_reserved_path("/wishlist") && seo.is_reserved_path("/compare"));
    let pages = laravel::resolve::<LayoutPages>().await.expect("layout pages");
    let tokens: Vec<&str> = pages.pages().iter().map(|page| page.token.as_str()).collect();
    assert!(
        tokens.contains(&"shop_wishlist") && tokens.contains(&"shop_compare"),
        "{tokens:?}"
    );
}

/// On the wish list page, a card's forms name the page, so a script removing a product gets the page back without it.
#[laravel::test(app = support::storefront::create)]
async fn removing_from_the_wish_list_page_gives_the_page_back(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = app.post("/wishlist_add").form([("product_id", mug.as_str())]).await;
    let page = app.get("/wishlist").with_cookies_from(&visit).await;
    assert_eq!(
        page.text().matches(r#"name="region" value="wishlist""#).count(),
        5,
        "the four forms of the card and emptying"
    );

    let removed = app
        .post("/wishlist_remove")
        .with_cookies_from(&page)
        .header("hx-request", "true")
        .form([("product_id", mug.as_str()), ("region", "wishlist")])
        .await;

    removed
        .assert_ok()
        .assert_see(r#"data-gp247-region="wishlist""#)
        .assert_see(r#"data-testid="storefront-wishlist-empty""#);
}

/// A wish list the shop switched off still lets the shopper remove its products one by one on its page.
#[laravel::test(app = support::storefront::create)]
async fn a_wish_list_switched_off_can_still_be_cleaned_up_one_by_one(app: Application) {
    shop_ready().await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = app.post("/wishlist_add").form([("product_id", mug.as_str())]).await;
    setting("product_use_button_wishlist", "0").await;

    app.get("/wishlist")
        .with_cookies_from(&visit)
        .await
        .assert_ok()
        .assert_see(r#"data-testid="storefront-product-wishlist-remove-form""#)
        .assert_dont_see(r#"data-testid="storefront-product-wishlist-add-form""#);
}
