//! Feature-Test: the stars of a product reach search engines — the product page's structured data carries the
//! average and count of its approved reviews, and nothing while the plugin is off or no review is approved.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-seo-aggregate-rating
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

mod support;

use gp247_core::testing::bundled::switch_plugin;
use gp247_product_rating::CONFIG_KEY;
use laravel::testing::prelude::*;
use support::{create, customer, page, product, ready, review};

/// The approved reviews give the product page its aggregate rating; pending ones do not count.
#[laravel::test(app = create)]
async fn the_product_page_tells_search_engines_its_average_rating(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let bob = customer("bob@example.test", "Bob").await;
    let cid = customer("cid@example.test", "Cid").await;
    review(&shirt, &ana, "Ana", 5, 1, "").await;
    review(&shirt, &bob, "Bob", 4, 1, "").await;
    review(&shirt, &cid, "Cid", 1, 0, "").await;
    let text = app.get(page("shirt")).await.text();
    assert!(text.contains(r#""aggregateRating""#), "structured data without rating");
    assert!(
        text.contains(r#""ratingValue":4.5"#) || text.contains(r#""ratingValue":"4.5""#),
        "average"
    );
    assert!(
        text.contains(r#""reviewCount":2"#) || text.contains(r#""ratingCount":2"#),
        "count"
    );
}

/// Without approved reviews, or with the plugin off, there is no aggregate rating.
#[laravel::test(app = create)]
async fn no_rating_without_approved_reviews_or_with_the_plugin_off(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    review(&shirt, &ana, "Ana", 1, 0, "").await;
    assert!(!app.get(page("shirt")).await.text().contains("aggregateRating"));
    let bob = customer("bob@example.test", "Bob").await;
    review(&shirt, &bob, "Bob", 5, 1, "").await;
    switch_plugin(CONFIG_KEY, false).await;
    assert!(!app.get(page("shirt")).await.text().contains("aggregateRating"));
}
