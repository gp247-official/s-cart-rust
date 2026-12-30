//! Feature-Test: shoppers sort and filter listings with plain URLs (works without JavaScript); tag pages list the
//! tag's products.
// @aidlc-unit storefront
// @aidlc-story US-LW-005
// @aidlc-story US-LW-product-tag-filter
// @aidlc-story US-TPL-product-tag-display
// @aidlc-adr ADR-storefront-catalog-read-model

mod support;

use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use laravel::testing::prelude::*;
use support::storefront::{ROOT, brand, product, promotion, setting, shop_ready, tag, with_brand};

/// Position of `needle` in `body` (panics when missing).
fn at(body: &str, needle: &str) -> usize {
    body.find(needle).unwrap_or_else(|| panic!("{needle} missing"))
}

/// Sorting by price uses the running promotion price; an unknown sort keeps the shop order.
#[laravel::test(app = support::storefront::create)]
async fn sorting_by_price_uses_the_promotion_price_and_unknown_sorts_are_ignored(app: Application) {
    shop_ready().await;
    product(ROOT, "pricey", "Pricey", "50").await;
    let deal = product(ROOT, "deal", "Deal", "90").await;
    promotion(&deal, "10").await;
    product(ROOT, "middle", "Middle", "30").await;
    let body = app.get("/product?filter_sort=price_asc").await.assert_ok().text();
    assert!(at(&body, ">Deal<") < at(&body, ">Middle<") && at(&body, ">Middle<") < at(&body, ">Pricey<"));
    let body = app.get("/product?filter_sort=price_desc").await.assert_ok().text();
    assert!(at(&body, ">Pricey<") < at(&body, ">Middle<"));
    app.get("/product?filter_sort=price%3B+drop")
        .await
        .assert_ok()
        .assert_see(">Deal<");
}

/// Shoppers may see the oldest, the best sold or the products by name first.
#[laravel::test(app = support::storefront::create)]
async fn products_are_sorted_by_age_sales_and_name(app: Application) {
    shop_ready().await;
    for (alias, name, days, sold) in [("a", "Cup", 3, 5), ("b", "Apron", 2, 9), ("c", "Bowl", 1, 1)] {
        let id = product(ROOT, alias, name, "9").await;
        laravel::db::query!(
            "UPDATE gp247_shop_product SET sold = {sold}, created_at = CURRENT_TIMESTAMP - make_interval(days => {days}) WHERE id = {id}"
        )
        .update()
        .await
        .expect("age and sales");
    }
    for (sort, names) in [
        ("id_asc", ["Cup", "Apron", "Bowl"]),
        ("id_desc", ["Bowl", "Apron", "Cup"]),
        ("sold_desc", ["Apron", "Cup", "Bowl"]),
        ("name_asc", ["Apron", "Bowl", "Cup"]),
    ] {
        let body = app.get(format!("/product?filter_sort={sort}")).await.assert_ok().text();
        let places = names.map(|name| at(&body, &format!(">{name}<")));
        assert!(places.is_sorted(), "{sort}: {names:?} at {places:?}");
    }
}

/// The sort box and its unsorted choice carry a readable label, never the name of a translation key.
#[laravel::test(app = support::storefront::create)]
async fn the_sort_box_has_a_readable_label(app: Application) {
    seed_languages().await.expect("translations");
    shop_ready().await;
    product(ROOT, "tee", "Tee", "9").await;
    app.get("/product")
        .await
        .assert_ok()
        .assert_see_html("<option value=\"\">Sort</option>")
        .assert_dont_see_html(">filter_sort");
}

/// A price range keeps only list prices inside it; a reversed range is swapped and a lone minimum filters too.
#[laravel::test(app = support::storefront::create)]
async fn a_price_range_filters_by_list_price(app: Application) {
    shop_ready().await;
    product(ROOT, "cheap", "Cheap", "5").await;
    product(ROOT, "fair", "Fair", "25").await;
    product(ROOT, "dear", "Dear", "80").await;
    app.get("/product?price=10__50")
        .await
        .assert_ok()
        .assert_see(">Fair<")
        .assert_dont_see(">Cheap<")
        .assert_dont_see(">Dear<");
    app.get("/product?price=50__10")
        .await
        .assert_ok()
        .assert_see(">Fair<")
        .assert_dont_see(">Dear<");
    app.get("/product?price=60__")
        .await
        .assert_ok()
        .assert_see(">Dear<")
        .assert_dont_see(">Fair<");
}

/// Filtering by brand keeps the brand's products; an unknown brand matches nothing instead of everything.
#[laravel::test(app = support::storefront::create)]
async fn a_brand_filter_keeps_its_products_and_an_unknown_brand_matches_nothing(app: Application) {
    shop_ready().await;
    let acme = brand(ROOT, "acme", "Acme").await;
    let tee = product(ROOT, "acme-tee", "Acme tee", "9").await;
    with_brand(&tee, &acme).await;
    product(ROOT, "plain-tee", "Plain tee", "9").await;
    app.get("/product?brand=acme")
        .await
        .assert_ok()
        .assert_see("Acme tee")
        .assert_dont_see("Plain tee");
    app.get("/product?brand=ghost")
        .await
        .assert_ok()
        .assert_see("storefront-product-list-empty");
}

/// The product page shows the tags of the product, each leading to the products that carry it; none of it is there for a
/// product without tags, for a tag that is switched off, or in a shop that shows no tags.
#[laravel::test(app = support::storefront::create)]
async fn the_product_page_shows_its_tags(app: Application) {
    shop_ready().await;
    let sandals = product(ROOT, "sandals", "Sandals", "20").await;
    product(ROOT, "boots", "Boots", "60").await;
    for alias in ["summer", "beach", "old"] {
        tag(ROOT, alias, &[&sandals]).await;
    }
    laravel::db::query!("UPDATE gp247_shop_product_tag SET status = 0 WHERE alias = 'old'")
        .update()
        .await
        .expect("switched off");
    let shown = "storefront-product-tags";
    let page = app.get("/product/sandals").await.assert_ok().text();
    assert!(page.contains(shown) && page.contains("/tag/summer") && page.contains("/tag/beach"));
    assert!(!page.contains("/tag/old"));
    app.get("/product/boots").await.assert_ok().assert_dont_see(shown);
    setting("product_tags", "0").await;
    app.get("/product/sandals").await.assert_ok().assert_dont_see(shown);
}

/// Two tag pages list their own products; with product tags switched off, tag pages are closed.
#[laravel::test(app = support::storefront::create)]
async fn each_tag_page_lists_its_own_products(app: Application) {
    shop_ready().await;
    let summer = product(ROOT, "sandals", "Sandals", "20").await;
    let winter = product(ROOT, "boots", "Boots", "60").await;
    tag(ROOT, "summer", &[&summer]).await;
    tag(ROOT, "winter", &[&winter]).await;
    app.get("/tag/summer")
        .await
        .assert_ok()
        .assert_see("Sandals")
        .assert_dont_see("Boots");
    app.get("/tag/winter")
        .await
        .assert_ok()
        .assert_see("Boots")
        .assert_dont_see("Sandals");
    app.get("/tag/autumn").await.assert_not_found();
    setting("product_tags", "0").await;
    app.get("/tag/summer").await.assert_not_found();
}

/// A shop that hides its prices gives none away: not on a card or the page of the product, not to search engines, and not
/// through the order or the range of a list.
#[laravel::test(app = support::storefront::create)]
async fn hidden_prices_are_nowhere_on_the_pages(app: Application) {
    shop_ready().await;
    let deal = product(ROOT, "deal", "Deal", "77.31").await;
    promotion(&deal, "63.17").await;
    product(ROOT, "zebra", "Zebra", "5").await;
    for path in ["/product", "/product/deal"] {
        app.get(path).await.assert_ok().assert_see("63.17");
    }
    support::storefront::setting("product_price", "0").await;
    let listed = app.get("/product").await.assert_ok().text();
    for path in [
        "/product",
        "/product/deal",
        "/search?keyword=deal",
        "/product?filter_sort=price_asc",
        "/product?price=60__70",
    ] {
        let page = app.get(path).await;
        page.assert_ok()
            .assert_see("Deal")
            .assert_dont_see("63.17")
            .assert_dont_see("77.31");
        assert!(!page.text().contains("\"offers\""), "{path}");
    }
    let sorted = app.get("/product?filter_sort=price_asc").await.assert_ok().text();
    let ranged = app.get("/product?price=60__70").await.assert_ok().text();
    assert_eq!(
        at(&listed, ">Deal<") < at(&listed, ">Zebra<"),
        at(&sorted, ">Deal<") < at(&sorted, ">Zebra<")
    );
    assert!(ranged.contains(">Zebra<"), "the range is not used");
    assert!(!listed.contains("price_asc"), "no order by price is offered");
}

/// The links of a listing carry what the shop knows and nothing else a visitor put into the address: with many brands, a long
/// address would otherwise make a page many times its size.
#[laravel::test(app = support::storefront::create)]
async fn the_links_of_a_listing_repeat_only_what_the_shop_knows(app: Application) {
    shop_ready().await;
    for alias in ["acme", "zenith"] {
        let made_by = brand(ROOT, alias, alias).await;
        for number in 1..=9 {
            let tee = product(ROOT, &format!("{alias}-{number}"), "Tee", "9").await;
            with_brand(&tee, &made_by).await;
        }
    }
    let body = app
        .get("/product?junk=UNWANTED&brand=acme&filter_sort=price_asc&price=1__20&keyword=")
        .await
        .assert_ok()
        .text();
    assert!(!body.contains("UNWANTED"));
    let next = body
        .split('"')
        .find(|link| link.contains("page=2"))
        .expect("a link to the next page");
    for kept in ["brand=acme", "filter_sort=price_asc", "price=1__20"] {
        assert!(next.contains(kept), "{kept} missing in {next}");
    }
}
