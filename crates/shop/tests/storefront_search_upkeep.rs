//! Feature-Test: the product search index keeps up with the catalog. A renamed brand or category reaches the products,
//! a product whose own job was given up is indexed later, and the owner of the site can rebuild the index and ask how far
//! it is from the command line.
// @aidlc-unit storefront
// @aidlc-story US-CLI-product-search-index-rebuild
// @aidlc-story US-CMP-product-search-index-schema
// @aidlc-adr ADR-storefront-product-search-index

mod support;

use std::time::Duration;

use gp247_shop::shop_admin::application::events::CatalogChanged;
use gp247_shop::storefront::application::search_index::{index_products, mark_saved, progress, waiting_products};
use gp247_shop::storefront::application::search_state::{IndexState, status};
use gp247_shop::storefront::infrastructure::jobs::{REBUILD_LOCK, catch_up_later};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::storefront::{ROOT, brand, category, in_category, index_ready, product, shop_ready, with_brand};

/// Runs the command and returns its exit code and envelope.
async fn search_index(app: &Application, arguments: &[&str]) -> (bool, Value) {
    let all: Vec<&str> = ["gp247:shop-search-index", "--json"]
        .into_iter()
        .chain(arguments.iter().copied())
        .collect();
    let result = app.command_args(all).await;
    let answer: Value = serde_json::from_str(result.output().trim()).expect("one JSON line");
    (answer["ok"] == true, answer)
}

#[laravel::test(app = support::storefront::create)]
async fn the_index_is_rebuilt_and_looked_at_from_the_command_line(app: Application) {
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    product(ROOT, "wool-hat", "Wool hat", "15").await;
    let (_, before) = search_index(&app, &["--status"]).await;
    assert_eq!(before["data"]["state"], "empty");
    assert_eq!(before["data"]["waiting"], 2);
    assert_eq!(
        status().await.expect("status").state,
        IndexState::Empty,
        "only looked at"
    );

    let (done, after) = search_index(&app, &[]).await;
    assert!(done, "{after}");
    assert_eq!(after["data"]["state"], "ready");
    assert_eq!(
        (&after["data"]["indexed"], &after["data"]["waiting"]),
        (&2.into(), &0.into())
    );
    app.get("/search?keyword=wool").await.assert_ok().assert_see("Wool hat");
}

#[laravel::test(app = support::storefront::create)]
async fn two_rebuilds_do_not_run_at_once(app: Application) {
    shop_ready().await;
    laravel::cache::put(REBUILD_LOCK, "somebody", Duration::from_secs(60))
        .await
        .expect("lock");
    let (done, answer) = search_index(&app, &[]).await;
    assert!(!done);
    assert_eq!(answer["error"]["code"], "rebuild_running");
}

/// Products that were saved while their job was given up, or never got one, are found an hour later at the latest.
#[laravel::test(app = support::storefront::create)]
async fn a_product_whose_job_was_given_up_is_indexed_later(app: Application) {
    shop_ready().await;
    let old = product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    index_ready().await;
    db::query!("UPDATE gp247_shop_product_description SET name = 'Silk shirt' WHERE product_id = {old}")
        .update()
        .await
        .expect("renamed");
    mark_saved(std::slice::from_ref(&old)).await.expect("known to be old");
    let new = product(ROOT, "wool-hat", "Wool hat", "15").await;
    assert_eq!(waiting_products(10).await.expect("waiting"), [old, new]);

    catch_up_later().await.expect("caught up");

    assert_eq!(progress(None).await.expect("progress").waiting(), 0);
    for (keyword, name) in [("silk", "Silk shirt"), ("wool", "Wool hat")] {
        app.get(format!("/search?keyword={keyword}"))
            .await
            .assert_ok()
            .assert_see(name);
    }
}

/// A product whose worker died before the words were written is empty in the index, and known to be.
#[laravel::test(app = support::storefront::create)]
async fn a_product_left_half_indexed_is_indexed_later(app: Application) {
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    index_ready().await;
    let hat = product(ROOT, "wool-hat", "Wool hat", "15").await;
    db::query!("INSERT INTO gp247_shop_search_doc (product_id, stale) VALUES ({hat}, 4711)")
        .insert()
        .await
        .expect("claimed by a worker that is gone");
    assert_eq!(waiting_products(10).await.expect("waiting"), [hat]);

    catch_up_later().await.expect("caught up");

    assert_eq!(progress(None).await.expect("progress").waiting(), 0);
    app.get("/search?keyword=wool").await.assert_ok().assert_see("Wool hat");
}

/// A product that changes while a rebuild is on it is not put down as up to date with what the rebuild had read.
#[laravel::test(app = support::storefront::create)]
async fn a_change_during_indexing_is_not_lost(_app: Application) {
    shop_ready().await;
    let hat = product(ROOT, "wool-hat", "Wool hat", "15").await;
    index_ready().await;
    // Stands for a rename in another process: it comes after the product was read and before its words are written.
    db::query!(
        "CREATE FUNCTION gp247_test_rename() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN UPDATE gp247_shop_search_doc SET stale = 1; RETURN NULL; END $$"
    )
    .statement()
    .await
    .expect("function");
    db::query!(
        "CREATE TRIGGER gp247_test_rename AFTER INSERT ON gp247_shop_search_term
         FOR EACH STATEMENT EXECUTE FUNCTION gp247_test_rename()"
    )
    .statement()
    .await
    .expect("trigger");
    let ids = std::slice::from_ref(&hat);
    assert_eq!(index_products(ids).await.expect("indexed"), 0);
    assert_eq!(waiting_products(10).await.expect("waiting"), ids);

    db::query!("DROP TRIGGER gp247_test_rename ON gp247_shop_search_term")
        .statement()
        .await
        .expect("over");
    assert_eq!(index_products(ids).await.expect("indexed"), 1);
    assert!(waiting_products(10).await.expect("waiting").is_empty());
}

/// An index nobody built yet is not built behind the owner's back.
#[laravel::test(app = support::storefront::create)]
async fn a_shop_without_an_index_is_left_alone(_app: Application) {
    shop_ready().await;
    product(ROOT, "linen-shirt", "Linen shirt", "20").await;
    catch_up_later().await.expect("nothing to do");
    assert_eq!(progress(None).await.expect("progress").indexed, 0);
}

/// Products are found by the new name of their brand and of their category.
#[laravel::test(app = support::storefront::create)]
async fn renaming_a_brand_or_a_category_reaches_its_products(app: Application) {
    shop_ready().await;
    let shirt = product(ROOT, "shirt", "Plain shirt", "20").await;
    let (acme, tops) = (
        brand(ROOT, "acme", "Acme").await,
        category(ROOT, "tops", "Tops", "0").await,
    );
    with_brand(&shirt, &acme).await;
    in_category(&shirt, &tops).await;
    index_ready().await;
    db::query!("UPDATE gp247_shop_brand SET name = 'Zenith' WHERE id = {acme}")
        .update()
        .await
        .expect("brand");
    db::query!("UPDATE gp247_shop_category_description SET name = 'Knitwear' WHERE category_id = {tops}")
        .update()
        .await
        .expect("category");
    for (kind, id) in [("brand", acme), ("category", tops)] {
        CatalogChanged { kind, ids: vec![id] }.dispatch().await.expect("told");
    }
    for keyword in ["zenith", "knitwear"] {
        app.get(format!("/search?keyword={keyword}"))
            .await
            .assert_ok()
            .assert_see("Plain shirt");
    }
}
