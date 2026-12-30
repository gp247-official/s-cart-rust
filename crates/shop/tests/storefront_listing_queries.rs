//! Feature-Test: the home page and the listings stay quick in a large shop, because they read their products through the
//! indexes made for them and count products only when the number is shown and not known yet.
// @aidlc-unit storefront
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-CMP-product-category-lookup-index
// @aidlc-adr ADR-storefront-catalog-read-model

mod support;

use gp247_shop::shop_admin::application::events::catalog_changed;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::queries::{Heard, plan};
use support::storefront::{ROOT, brand, category, in_category, product, setting, shop_ready, with_brand};

/// The home page reads the newest products from the index made for that and never counts the products of the shop.
#[laravel::test(app = support::storefront::create)]
async fn the_home_page_reads_only_the_newest_products(app: Application) {
    shop_ready().await;
    product(ROOT, "tee", "Tee", "9").await;
    let listings = Heard::on("gp247_shop_product");
    app.get("/").await.assert_ok().assert_see("Tee");
    let (counts, lists) = listings.take();
    assert!(counts.is_empty(), "nothing on the page shows a total: {counts:?}");
    let plan = plan(lists.first().expect("the page lists products")).await;
    assert!(plan.contains("gp247_shop_product_listing_new_index"), "{plan}");
}

/// A listing in the order of the shop reads its page from the index made for that order.
#[laravel::test(app = support::storefront::create)]
async fn a_listing_reads_its_page_in_the_order_of_the_shop(app: Application) {
    shop_ready().await;
    product(ROOT, "tee", "Tee", "9").await;
    let listings = Heard::on("gp247_shop_product");
    app.get("/product").await.assert_ok().assert_see("Tee");
    let (_, lists) = listings.take();
    let plan = plan(lists.first().expect("the page lists products")).await;
    assert!(plan.contains("gp247_shop_product_listing_sort_index"), "{plan}");
    assert!(
        plan.contains("Presorted Key: gp247_shop_product.sort, gp247_shop_product.created_at"),
        "only products with the same place and date are left to sort: {plan}"
    );
}

/// The products of a category are looked up in an index, not by reading every link between products and categories.
#[laravel::test(app = support::storefront::create)]
async fn a_category_looks_its_products_up(app: Application) {
    shop_ready().await;
    let shirts = category(ROOT, "shirts", "Shirts", "0").await;
    let shirt = product(ROOT, "tee", "Tee", "9").await;
    in_category(&shirt, &shirts).await;
    let listings = Heard::on("gp247_shop_product");
    app.get("/category/shirts").await.assert_ok().assert_see("Tee");
    let (_, lists) = listings.take();
    let plan = plan(lists.first().expect("the page lists products")).await;
    let lookup = plan
        .lines()
        .find(|line| line.contains("on gp247_shop_product_category"))
        .unwrap_or_else(|| panic!("{plan}"));
    assert!(lookup.contains("Index") && !lookup.contains("Seq Scan"), "{lookup}");
}

/// A product without a creation date is the oldest one, not the newest.
#[laravel::test(app = support::storefront::create)]
async fn a_product_without_a_date_is_listed_last(app: Application) {
    shop_ready().await;
    let undated = product(ROOT, "undated", "Undated", "9").await;
    product(ROOT, "dated", "Dated", "9").await;
    db::query!("UPDATE gp247_shop_product SET created_at = NULL WHERE id = {undated}")
        .update()
        .await
        .expect("no date");
    for page in ["/", "/product"] {
        let body = app.get(page).await.assert_ok().text();
        let at = |name: &str| body.find(name).unwrap_or_else(|| panic!("{name} missing on {page}"));
        assert!(at(">Dated<") < at(">Undated<"), "{page}");
    }
}

/// The number of products of a category is counted once, and again after the catalog changed.
#[laravel::test(app = support::storefront::create)]
async fn the_total_of_a_listing_is_counted_again_only_after_the_catalog_changed(app: Application) {
    shop_ready().await;
    let shirts = category(ROOT, "shirts", "Shirts", "0").await;
    for number in 1..=9 {
        let shirt = product(ROOT, &format!("shirt-{number}"), &format!("Shirt {number}"), "9").await;
        in_category(&shirt, &shirts).await;
    }
    let listings = Heard::on("gp247_shop_product");
    app.get("/category/shirts").await.assert_ok().assert_see("page=3");
    assert_eq!(listings.take().0.len(), 1, "counted for the first visitor");
    app.get("/category/shirts?page=2")
        .await
        .assert_ok()
        .assert_see("page=3");
    assert_eq!(listings.take().0.len(), 0, "known for the next one");

    db::query!("UPDATE gp247_shop_product SET status = 0 WHERE alias IN ('shirt-1', 'shirt-2')")
        .update()
        .await
        .expect("two shirts less");
    catalog_changed().await;
    app.get("/category/shirts")
        .await
        .assert_ok()
        .assert_see("page=2")
        .assert_dont_see("page=3");
    assert_eq!(listings.take().0.len(), 1, "counted again");
}

/// Nobody waits for a number that is only a minute old: it is shown as it is and counted again behind the page, so products
/// another program wrote show up for the next visitor. After ten minutes without a visit it is too old to show.
#[laravel::test(app = support::storefront::create)]
async fn an_older_total_is_shown_at_once_and_counted_behind_the_page(app: Application) {
    shop_ready().await;
    let shirts = category(ROOT, "shirts", "Shirts", "0").await;
    let shirt = async |number: i32| {
        let shirt = product(ROOT, &format!("shirt-{number}"), &format!("Shirt {number}"), "9").await;
        in_category(&shirt, &shirts).await;
    };
    for number in 1..=8 {
        shirt(number).await;
    }
    let page = async || app.get("/category/shirts").await.assert_ok().text();
    assert!(!page().await.contains("page=3"));
    shirt(9).await;
    assert!(!page().await.contains("page=3"), "known for a minute");

    app.travel(61.seconds());
    assert!(!page().await.contains("page=3"), "shown at once");
    assert!(page().await.contains("page=3"), "counted behind the page before");

    for number in 10..=13 {
        shirt(number).await;
    }
    app.travel(601.seconds());
    assert!(page().await.contains("page=4"), "too old to be shown");
}

/// A listing that fits on its page needs no count: what it shows is its total, even when products came without telling.
#[laravel::test(app = support::storefront::create)]
async fn a_listing_on_one_page_is_never_counted(app: Application) {
    shop_ready().await;
    let shirts = category(ROOT, "shirts", "Shirts", "0").await;
    let listings = Heard::on("gp247_shop_product");
    app.get("/category/shirts").await.assert_ok();
    let shirt = product(ROOT, "late-shirt", "Late shirt", "9").await;
    in_category(&shirt, &shirts).await;
    app.get("/category/shirts").await.assert_ok().assert_see("Late shirt");
    assert_eq!(listings.take().0.len(), 0);
}

/// Hiding what is sold out depends on every order, so that total is never an old one.
#[laravel::test(app = support::storefront::create)]
async fn the_total_without_sold_out_products_is_always_new(app: Application) {
    shop_ready().await;
    setting("product_display_out_of_stock", "0").await;
    for number in 1..=9 {
        product(ROOT, &format!("mug-{number}"), &format!("Mug {number}"), "9").await;
    }
    app.get("/product").await.assert_ok().assert_see("page=3");
    db::query!("UPDATE gp247_shop_product SET stock = 0 WHERE alias = 'mug-1'")
        .update()
        .await
        .expect("sold out");
    app.get("/product")
        .await
        .assert_ok()
        .assert_see("page=2")
        .assert_dont_see("page=3");
}

/// The number of products is kept for one brand, however often an address names it, and for no mix of brands: a visitor could
/// name more mixes than any cache holds.
#[laravel::test(app = support::storefront::create)]
async fn the_total_of_a_mix_of_brands_is_not_kept(app: Application) {
    shop_ready().await;
    for alias in ["acme", "zenith"] {
        let made_by = brand(ROOT, alias, alias).await;
        for number in 1..=9 {
            let tee = product(ROOT, &format!("{alias}-{number}"), "Tee", "9").await;
            with_brand(&tee, &made_by).await;
        }
    }
    let listings = Heard::on("gp247_shop_product");
    let counts = async |brands: &str| {
        app.get(format!("/product?brand={brands}")).await.assert_ok();
        listings.take().0.len()
    };
    assert_eq!((counts("acme").await, counts("acme,acme").await), (1, 0));
    assert_eq!((counts("acme,zenith").await, counts("zenith,acme").await), (1, 1));
}
