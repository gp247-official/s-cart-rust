//! Feature-Test: shoppers browse the catalog — home, all products, categories, brands, the product page — rendered
//! from the platform base screens, for the store of the visited domain only.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-story US-LW-product-vendor-label
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-adr ADR-storefront-rich-content-output

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::{
    ROOT, VENDOR, VENDOR_DOMAIN, brand, category, in_category, product, product_with, promotion, shop_ready,
    vendor_store, with_brand,
};

/// Every product of the store shows on the product list, with its price, paged by the shop setting.
#[laravel::test(app = support::storefront::create)]
async fn the_product_list_shows_the_store_products_with_prices_page_by_page(app: Application) {
    shop_ready().await;
    for index in 0..5 {
        product(ROOT, &format!("shirt-{index}"), &format!("Shirt {index}"), "12.50").await;
    }
    let first = app.get("/product").await;
    first
        .assert_ok()
        .assert_see("$12.50")
        .assert_see(r#"data-testid="storefront-product-card""#)
        .assert_see(r#"rel="next""#);
    let body = first.text();
    assert_eq!(
        body.matches(r#"data-testid="storefront-product-card""#).count(),
        4,
        "four per page"
    );
    let second = app.get("/product?page=2").await;
    assert_eq!(
        second
            .text()
            .matches(r#"data-testid="storefront-product-card""#)
            .count(),
        1
    );
    app.get("/product?page=999")
        .await
        .assert_ok()
        .assert_see("storefront-product-list-empty");
}

/// A category page lists the products of the category and of its sub-categories, each product once.
#[laravel::test(app = support::storefront::create)]
async fn a_category_page_lists_its_sub_categories_products_once(app: Application) {
    shop_ready().await;
    let clothes = category(ROOT, "clothes", "Clothes", "0").await;
    let shirts = category(ROOT, "shirts", "Shirts", &clothes).await;
    let both = product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    in_category(&both, &clothes).await;
    in_category(&both, &shirts).await;
    let other = product(ROOT, "mug", "Mug", "5").await;
    let _ = other;
    let page = app.get("/category/clothes").await;
    page.assert_ok().assert_see("Linen shirt").assert_dont_see(">Mug<");
    assert_eq!(
        page.text().matches(r#"data-testid="storefront-product-card""#).count(),
        1
    );
    app.get("/category/no-such-category").await.assert_not_found();
}

/// A brand page lists the brand's products; the category and brand indexes list the store's entries.
#[laravel::test(app = support::storefront::create)]
async fn brand_pages_and_indexes_list_the_store_entries(app: Application) {
    shop_ready().await;
    let acme = brand(ROOT, "acme", "Acme").await;
    let tee = product(ROOT, "acme-tee", "Acme tee", "9").await;
    with_brand(&tee, &acme).await;
    product(ROOT, "plain-tee", "Plain tee", "9").await;
    category(ROOT, "tops", "Tops", "0").await;
    app.get("/brand/acme")
        .await
        .assert_ok()
        .assert_see("Acme tee")
        .assert_dont_see("Plain tee");
    app.get("/brand")
        .await
        .assert_ok()
        .assert_see("storefront-item-list")
        .assert_see("Acme");
    app.get("/category").await.assert_ok().assert_see("Tops");
    app.get("/brand/nobody").await.assert_not_found();
}

/// The product page shows the running promotion price with the struck-through list price, the cleaned content and
/// related products of the same category; scripts in the content never reach the shopper.
#[laravel::test(app = support::storefront::create)]
async fn the_product_page_shows_the_promotion_and_clean_content(app: Application) {
    shop_ready().await;
    let shoes = category(ROOT, "shoes", "Shoes", "0").await;
    let runner = product_with(ROOT, "runner", "Runner", "100", "Light shoe", 3).await;
    in_category(&runner, &shoes).await;
    promotion(&runner, "80").await;
    db::query!("UPDATE gp247_shop_product_description SET content = '<p>Soft <b>sole</b></p><script>alert(1)</script><img src=x onerror=alert(2)>' WHERE product_id = {runner}")
        .update()
        .await
        .expect("content");
    let walker = product(ROOT, "walker", "Walker", "50").await;
    in_category(&walker, &shoes).await;
    let page = app.get("/product/runner").await;
    page.assert_ok()
        .assert_see(r#"data-testid="storefront-product-detail-price">$80.00"#)
        .assert_see("<del class=\"gp247-price__old\">$100.00</del>")
        .assert_see("<p>Soft <b>sole</b></p>")
        .assert_dont_see("<script>alert(1)")
        .assert_dont_see("onerror")
        .assert_see(r#"data-testid="storefront-product-detail-related""#)
        .assert_see("Walker");
    app.get("/product/no-such-product").await.assert_not_found();
}

/// The home page shows the store's newest products.
#[laravel::test(app = support::storefront::create)]
async fn the_home_page_shows_the_newest_products(app: Application) {
    shop_ready().await;
    product(ROOT, "new-arrival", "New arrival", "15").await;
    app.get("/")
        .await
        .assert_ok()
        .assert_see("storefront-home-new-products")
        .assert_see("New arrival");
}

/// A store on its own domain shows only its own products; another store's product page is not found there.
#[laravel::test(app = support::storefront::create)]
async fn each_store_shows_only_its_own_products(app: Application) {
    shop_ready().await;
    vendor_store().await;
    product(ROOT, "root-only", "Root only", "10").await;
    product(VENDOR, "vendor-only", "Vendor only", "10").await;
    app.get(format!("http://{VENDOR_DOMAIN}/product"))
        .await
        .assert_ok()
        .assert_see("Vendor only")
        .assert_dont_see("Root only");
    app.get(format!("http://{VENDOR_DOMAIN}/product/root-only"))
        .await
        .assert_not_found();
    app.get("/product")
        .await
        .assert_ok()
        .assert_see("Root only")
        .assert_dont_see("Vendor only");
}

/// On a single-store site product cards carry no vendor label.
#[laravel::test(app = support::storefront::create)]
async fn single_store_cards_have_no_vendor_label(app: Application) {
    shop_ready().await;
    product(ROOT, "solo", "Solo", "10").await;
    app.get("/product")
        .await
        .assert_ok()
        .assert_dont_see("storefront-product-vendor-link");
}
