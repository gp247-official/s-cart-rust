//! Feature-Test: shoppers find products by keyword — without accents, word beginnings, several words at once,
//! Japanese — with names ranked above descriptions; before the index is built the search still works.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-story US-LW-005
// @aidlc-adr ADR-storefront-product-search-index

mod support;

use gp247_shop::shop_admin::application::events::ProductSaved;
use laravel::db;
use laravel::testing::prelude::*;
use support::storefront::{ROOT, brand, index_ready, product, product_with, shop_ready, with_brand};

/// Before the index is built, a keyword still finds products by name (plain match), and `%` is a literal.
#[laravel::test(app = support::storefront::create)]
async fn before_the_index_is_built_the_search_matches_names_literally(app: Application) {
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    product(ROOT, "mug", "Mug 100%", "5").await;
    app.get("/search?keyword=linen")
        .await
        .assert_ok()
        .assert_see("Linen shirt")
        .assert_dont_see(">Mug");
    app.get("/search?keyword=100%25")
        .await
        .assert_ok()
        .assert_see("Mug 100%")
        .assert_dont_see("Linen shirt");
    app.get("/search?keyword=%25")
        .await
        .assert_ok()
        .assert_see("storefront-search-empty");
}

/// With the index ready, typing without accents finds Vietnamese names, word beginnings match, and every word must
/// match.
#[laravel::test(app = support::storefront::create)]
async fn the_index_finds_names_without_accents_by_word_beginnings(app: Application) {
    shop_ready().await;
    product(ROOT, "ao-so-mi", "Áo sơ mi nữ", "20").await;
    product(ROOT, "quan-tay", "Quần tây nam", "30").await;
    index_ready().await;
    app.get("/search?keyword=ao+so+mi")
        .await
        .assert_ok()
        .assert_see("Áo sơ mi nữ")
        .assert_dont_see("Quần tây");
    app.get("/search?keyword=qua")
        .await
        .assert_ok()
        .assert_see("Quần tây nam");
    app.get("/search?keyword=ao+nam")
        .await
        .assert_ok()
        .assert_see("storefront-search-empty");
}

/// Japanese names are found by part of a word.
#[laravel::test(app = support::storefront::create)]
async fn japanese_names_are_found_by_part_of_a_word(app: Application) {
    shop_ready().await;
    product(ROOT, "tokyo-tower", "東京タワー模型", "40").await;
    index_ready().await;
    app.get("/search?keyword=%E3%82%BF%E3%83%AF%E3%83%BC")
        .await
        .assert_ok()
        .assert_see("東京タワー模型");
}

/// A product whose name matches ranks above one whose description matches.
#[laravel::test(app = support::storefront::create)]
async fn a_name_match_ranks_above_a_description_match(app: Application) {
    shop_ready().await;
    product_with(ROOT, "tote", "Canvas bag", "10", "Great for cotton lovers", 5).await;
    product(ROOT, "cotton-tee", "Cotton tee", "10").await;
    index_ready().await;
    let body = app.get("/search?keyword=cotton").await.assert_ok().text();
    let tee = body.find("Cotton tee").expect("tee");
    let bag = body.find("Canvas bag").expect("bag");
    assert!(tee < bag, "name match first");
}

/// Saving a product re-indexes it, so its new name is found at once.
#[laravel::test(app = support::storefront::create)]
async fn a_saved_product_is_found_by_its_new_name(app: Application) {
    shop_ready().await;
    let id = product(ROOT, "lamp", "Desk lamp", "25").await;
    index_ready().await;
    db::query!("UPDATE gp247_shop_product_description SET name = 'Reading light' WHERE product_id = {id}")
        .update()
        .await
        .expect("rename");
    ProductSaved { id, created: false }.dispatch().await.expect("event");
    app.get("/search?keyword=reading")
        .await
        .assert_ok()
        .assert_see("Reading light");
}

/// Search result pages tell search engines not to index them.
#[laravel::test(app = support::storefront::create)]
async fn search_pages_are_not_indexed(app: Application) {
    shop_ready().await;
    app.get("/search?keyword=anything")
        .await
        .assert_ok()
        .assert_see(r#"<meta name="robots" content="noindex, follow">"#);
}

/// With a filter and no chosen order, equally relevant products follow the shop order (sort, then newest).
#[laravel::test(app = support::storefront::create)]
async fn with_a_filter_equally_relevant_products_follow_the_shop_order(app: Application) {
    shop_ready().await;
    let acme = brand(ROOT, "acme", "Acme").await;
    let late = product(ROOT, "zz-lamp", "Lamp B", "10").await;
    let early = product(ROOT, "aa-lamp", "Lamp A", "10").await;
    db::query!("UPDATE gp247_shop_product SET sort = 9 WHERE id = {early}")
        .update()
        .await
        .expect("sort");
    db::query!("UPDATE gp247_shop_product SET sort = 1 WHERE id = {late}")
        .update()
        .await
        .expect("sort");
    with_brand(&late, &acme).await;
    with_brand(&early, &acme).await;
    index_ready().await;
    let body = app.get("/search?keyword=lamp&brand=acme").await.assert_ok().text();
    let b = body.find("Lamp B").expect("B");
    let a = body.find("Lamp A").expect("A");
    assert!(b < a, "shop sort 1 before shop sort 9");
}

/// A keyword longer than 100 characters is cut, never ignored (it never lists the whole catalog).
#[laravel::test(app = support::storefront::create)]
async fn a_very_long_keyword_is_cut_not_ignored(app: Application) {
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    let long = format!("mug{}", "+zz".repeat(120));
    app.get(format!("/search?keyword={long}"))
        .await
        .assert_ok()
        .assert_dont_see("Linen shirt");
}

/// One Japanese character finds the products containing it.
#[laravel::test(app = support::storefront::create)]
async fn one_japanese_character_finds_its_products(app: Application) {
    shop_ready().await;
    product(ROOT, "tokyo", "東京タワー", "40").await;
    product(ROOT, "osaka", "大阪城", "40").await;
    index_ready().await;
    app.get("/search?keyword=%E4%BA%AC")
        .await
        .assert_ok()
        .assert_see("東京タワー")
        .assert_dont_see("大阪城");
}
