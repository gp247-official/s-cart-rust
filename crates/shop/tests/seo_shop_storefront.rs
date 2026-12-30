//! Feature-Test: what search engines see on shop pages — the product's structured data, filtered and private pages
//! kept out of the index, catalog addresses ending in `.html`, and the catalog in the store's sitemap.
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-005
// @aidlc-story US-SEO-006
// @aidlc-story US-SEO-robots-meta
// @aidlc-story US-SEO-legacy-path-redirect
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-story US-SEO-content-type-registry
// @aidlc-adr ADR-seo-head-resolution
// @aidlc-adr ADR-seo-sitemap-build

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::{ROOT, VENDOR, brand, category, product, product_with, shop_ready, vendor_store, with_brand};

/// A product page carries Product structured data with its price, stock, brand and identifiers, and its canonical
/// address ends in `.html`.
#[laravel::test(app = support::storefront::create)]
async fn a_product_page_describes_the_product_to_search_engines(app: Application) {
    shop_ready().await;
    let id = product_with(ROOT, "zz-seo-shirt", "ZZ Seo Shirt", "20.00", "A soft shirt", 5).await;
    let maker = brand(ROOT, "zz-maker", "ZZ Maker").await;
    with_brand(&id, &maker).await;
    db::query!("UPDATE gp247_shop_product SET upc = '012345678905', ean = '', jan = '4901234567894', mpn = 'ZZ-MPN-7' WHERE id = {id}")
        .update()
        .await
        .expect("identifiers");
    app.get("/product/zz-seo-shirt.html")
        .await
        .assert_ok()
        .assert_see(r#"<link rel="canonical" href="http://localhost/product/zz-seo-shirt.html">"#)
        .assert_see(r#""@type":"Product""#)
        .assert_see(r#""availability":"https://schema.org/InStock""#)
        .assert_see(r#""brand":{"@type":"Brand","name":"ZZ Maker"}"#)
        .assert_see(r#""gtin12":"012345678905""#)
        .assert_see(r#""gtin13":"4901234567894""#)
        .assert_see(r#""priceCurrency":"USD""#);
}

/// Catalog links point at the `.html` addresses, and the address without the suffix still opens the page.
#[laravel::test(app = support::storefront::create)]
async fn catalog_links_use_the_html_addresses(app: Application) {
    shop_ready().await;
    product(ROOT, "zz-linked", "ZZ Linked", "9.00").await;
    app.get("/product")
        .await
        .assert_ok()
        .assert_see("/product/zz-linked.html");
    app.get("/product/zz-linked").await.assert_ok();
}

/// Search results, filtered listings and the cart stay out of search results; a plain listing does not.
#[laravel::test(app = support::storefront::create)]
async fn search_filtered_listings_and_the_cart_are_noindex(app: Application) {
    shop_ready().await;
    product(ROOT, "zz-noindex", "ZZ Noindex", "9.00").await;
    let noindex = r#"<meta name="robots" content="noindex, follow">"#;
    app.get("/search.html?keyword=zz").await.assert_ok().assert_see(noindex);
    app.get("/product?filter_sort=price_asc")
        .await
        .assert_ok()
        .assert_see(noindex);
    app.get("/cart.html")
        .await
        .assert_ok()
        .assert_see(noindex)
        .assert_dont_see(r#"content="noindex, nofollow""#);
    let plain = app.get("/product?page=1").await;
    plain.assert_ok().assert_dont_see(noindex);
}

/// An unknown product shows the store's not-found page with status 404.
#[laravel::test(app = support::storefront::create)]
async fn an_unknown_product_shows_the_not_found_page(app: Application) {
    shop_ready().await;
    app.get("/product/zz-missing.html")
        .await
        .assert_status(404)
        .assert_see(r#"<section class="gp247-notfound">"#);
}

/// The store's sitemap lists its products, categories and brands, never those of another store.
#[laravel::test(app = support::storefront::create)]
async fn the_sitemap_lists_the_catalog_of_the_store_only(app: Application) {
    shop_ready().await;
    vendor_store().await;
    product(ROOT, "zz-map-shirt", "ZZ Map Shirt", "9.00").await;
    category(ROOT, "zz-map-cat", "ZZ Map Cat", "0").await;
    brand(ROOT, "zz-map-brand", "ZZ Map Brand").await;
    product(VENDOR, "zz-foreign-shirt", "Foreign", "9.00").await;
    app.get("/sitemap.xml")
        .await
        .assert_ok()
        .assert_see("<loc>http://localhost/product/zz-map-shirt.html</loc>")
        .assert_see("<loc>http://localhost/category/zz-map-cat.html</loc>")
        .assert_see("<loc>http://localhost/brand/zz-map-brand.html</loc>")
        .assert_dont_see("zz-foreign-shirt");
}

/// The shop's own addresses (cart, search, payment link, currency and tag pages) can never become redirects of an
/// import, while an old product address can.
#[laravel::test(app = support::storefront::create)]
async fn addresses_of_the_shop_itself_are_never_redirected_by_an_import(_app: Application) {
    use gp247_core::kernel::StoreId;
    use gp247_front::seo::application::url_lifecycle::check_legacy_path;
    use gp247_front::seo::domain::legacy_path::Reason;

    shop_ready().await;
    product(ROOT, "zz-target", "ZZ Target", "9.00").await;
    for (path, expected) in [
        ("/cart", Reason::ReservedRoute),
        ("/cart.html", Reason::ReservedRoute),
        ("/search", Reason::ReservedRoute),
        ("/pay/some-token", Reason::ReservedRoute),
        ("/currency/USD", Reason::ReservedRoute),
        ("/tag/summer", Reason::ReservedRoute),
        ("/product.html", Reason::ReservedRoute),
        ("/product/an-old-shirt", Reason::Ok),
        ("/products/an-old-shirt", Reason::Ok),
    ] {
        let reason = check_legacy_path(&StoreId::root(), path, "product", "zz-target")
            .await
            .expect("check");
        assert_eq!(reason, expected, "{path}");
    }
}
