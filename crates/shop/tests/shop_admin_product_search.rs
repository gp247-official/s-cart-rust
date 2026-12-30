//! Feature-Test: administrators find products through the search index (without accents, by SKU) within their
//! stores; the list opens without counting and the total follows; the root administrator rebuilds the index from
//! the "Product search" screen.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-list-find
// @aidlc-story US-SADM-product-search-settings
// @aidlc-adr ADR-shop-admin-product-list-search-and-deferred-count
// @aidlc-adr ADR-storefront-product-search-index

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::storefront::application::search_state::{IndexState, KEY_CURSOR, KEY_STATE, put, status};
use gp247_shop::storefront::infrastructure::jobs::REBUILD_LOCK;
use laravel::testing::prelude::*;
use support::admin::{admin, assert_shop_page, create, owner};
use support::storefront::{ROOT, index_ready, product, product_with};

const PRODUCTS: &str = "/gp247_admin/product";
const SEARCH: &str = "/gp247_admin/shop_search";

/// Names of the listed products.
fn names(page: &laravel::inertia::AssertablePage) -> Vec<String> {
    page.page().props["rows"]["data"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// With the index ready, typing without accents or a SKU finds the product; the total is not counted on the
/// first response but sent as a deferred prop.
#[laravel::test(app = create)]
async fn the_admin_list_searches_the_index_and_defers_the_total(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    product(ROOT, "ao-so-mi", "Áo sơ mi nữ", "20").await;
    product(ROOT, "quan-tay", "Quần tây", "30").await;
    index_ready().await;
    let page = app
        .get(format!("{PRODUCTS}?q=ao+so+mi"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::catalog/Products");
    assert_eq!(names(&page), ["Áo sơ mi nữ"]);
    assert!(page.page().props.get("total").is_none(), "the total is deferred");
    let page = app
        .get(format!("{PRODUCTS}?q=QUAN-TAY"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(names(&page), ["Quần tây"]);
    let total = app
        .get(format!("{PRODUCTS}?q=ao+so+mi"))
        .acting_as(&owner)
        .header("x-inertia", "true")
        .header("x-inertia-partial-component", "shop::catalog/Products")
        .header("x-inertia-partial-data", "total")
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(total.page().props["total"], 1);
}

/// The root administrator sees the index state, rebuilds it and finds it ready; while another rebuild holds the
/// lock, a second one does not start.
#[laravel::test(app = create)]
async fn the_root_administrator_rebuilds_the_index(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    product(ROOT, "lamp", "Lamp", "10").await;
    let page = app.get(SEARCH).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_shop_page(&page, "shop::search/Settings");
    assert_eq!(page.page().props["state"], "empty");
    app.post(format!("{SEARCH}/rebuild"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(status().await.expect("status").state, IndexState::Ready);
    laravel::cache::put(REBUILD_LOCK, "someone-else", std::time::Duration::from_secs(60))
        .await
        .expect("lock");
    app.post(format!("{SEARCH}/rebuild"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let held: Option<String> = laravel::cache::get(REBUILD_LOCK).await.expect("lock");
    assert_eq!(
        held.as_deref(),
        Some("someone-else"),
        "the running rebuild keeps its lock"
    );
}

/// A rebuild that was given up does not lock the button: it can be started again, and then covers every product.
#[laravel::test(app = create)]
async fn a_rebuild_that_was_given_up_can_be_started_again(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let first = product(ROOT, "lamp", "Lamp", "10").await;
    let second = product(ROOT, "mug", "Mug", "5").await;
    put(KEY_STATE, Some("building")).await.expect("state");
    put(KEY_CURSOR, Some(&first)).await.expect("cursor");
    laravel::cache::put(REBUILD_LOCK, "worker", std::time::Duration::from_secs(60))
        .await
        .expect("lock");
    let page = app.get(SEARCH).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_eq!(page.page().props["rebuilding"], true, "a worker is on it");
    assert_eq!(page.page().props["percent"], 50, "it passed one of two products");
    assert_eq!(
        (&page.page().props["products"], &page.page().props["waiting"]),
        (&2.into(), &2.into()),
        "searches show none of them yet"
    );

    laravel::cache::forget(REBUILD_LOCK).await.expect("lock ran out");
    let page = app.get(SEARCH).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_eq!(page.page().props["rebuilding"], false, "nobody is on it");
    assert!(page.page().props["percent"].is_null());
    app.post(format!("{SEARCH}/rebuild"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(status().await.expect("status").state, IndexState::Ready);
    let indexed = laravel::db::query!("SELECT DISTINCT product_id FROM gp247_shop_search_doc ORDER BY product_id")
        .select_as::<String>()
        .await
        .expect("documents");
    assert_eq!(
        indexed,
        [first, second],
        "also the products before the place where it stopped"
    );
}

/// An administrator who is not the root administrator cannot open the screen.
#[laravel::test(app = create)]
async fn other_administrators_cannot_open_the_search_index_screen(app: Application) {
    assert_test_database().await;
    let staff = admin("staff", Some("view.all")).await;
    let response = app.get(SEARCH).acting_as(&staff).await;
    assert!(
        response.status().as_u16() == 403 || response.status().is_redirection(),
        "{}",
        response.status()
    );
}

/// Before the index is built, the admin list still finds a product by part of its name (plain match).
#[laravel::test(app = create)]
async fn before_the_index_is_built_the_admin_list_matches_names_literally(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    product(ROOT, "desk-lamp", "Desk lamp", "20").await;
    product(ROOT, "chair", "Chair", "30").await;
    let page = app
        .get(format!("{PRODUCTS}?q=lamp"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(names(&page), ["Desk lamp"]);
}

/// With a keyword and no chosen column, products whose name matches come before those whose description matches.
#[laravel::test(app = create)]
async fn the_admin_list_puts_the_most_relevant_products_first(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    product_with(ROOT, "a-bag", "Canvas bag", "10", "made of cotton", 5).await;
    product(ROOT, "b-tee", "Cotton tee", "10").await;
    index_ready().await;
    let page = app
        .get(format!("{PRODUCTS}?q=cotton"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(names(&page), ["Cotton tee", "Canvas bag"]);
}
