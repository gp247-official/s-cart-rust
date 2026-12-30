//! Feature-Test: the wish list and comparison list of a signed-in customer are kept for their next visit and joined
//! as sets with the lists they made before signing in, whichever way they sign in.
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-adr ADR-storefront-product-lists

mod support;

use std::collections::BTreeMap;

use gp247_shop::shop_admin::application::customer::delete;
use gp247_shop::storefront::application::{cart_store, product_lists};
use gp247_shop::storefront::domain::product_list::{LIST_VERSION, ListItem, ListKind, ProductList};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::customer::{PASSWORD, customer, customers_ready, lock, signed_in};
use support::storefront::{ROOT, VENDOR, VENDOR_DOMAIN, product, vendor_store};

/// Adds `product` to list `list` on the browser of `visit`.
async fn add(app: &Application, visit: &TestResponse, list: &str, product: &str) -> TestResponse {
    let added = app
        .post(format!("/{list}_add"))
        .with_cookies_from(visit)
        .form([("product_id", product)])
        .await;
    added.assert_status(303);
    added
}

/// Saved row of list `list` of `customer` in `store`.
async fn saved(customer: &str, list: &str, store: &str) -> Option<String> {
    db::query!(
        "SELECT content FROM gp247_shop_shoppingcart WHERE identifier = {customer} AND instance = {list} AND store_id = {store}"
    )
    .scalar::<String>()
    .await
    .unwrap()
}

/// A list of products of the root store.
fn list_of(ids: &[&str]) -> ProductList {
    ProductList {
        version: LIST_VERSION,
        items: ids
            .iter()
            .map(|id| ListItem {
                product_id: (*id).to_string(),
                store_id: ROOT.to_string(),
            })
            .collect(),
    }
}

/// The lists survive signing out and are there again at the next sign-in; signing out leaves the saved lists alone.
#[laravel::test(app = support::customer::create)]
async fn the_lists_are_there_again_at_the_next_sign_in(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let visit = add(&app, &visit, "wishlist", &mug).await;
    let visit = add(&app, &visit, "compare", &mug).await;
    assert!(
        saved(&id, "wishlist", ROOT)
            .await
            .is_some_and(|row| row.contains(&mug) && !row.contains("Mug"))
    );
    assert!(
        saved(&id, "default", ROOT).await.is_none(),
        "the cart is a list of its own"
    );

    let out = app.post("/customer/logout").with_cookies_from(&visit).await;
    app.get("/wishlist")
        .with_cookies_from(&out)
        .await
        .assert_see(r#"data-testid="storefront-wishlist-empty""#);
    assert!(
        saved(&id, "wishlist", ROOT).await.is_some(),
        "signing out keeps the saved list"
    );

    let again = signed_in(&app, "ana@example.com").await;
    app.get("/compare")
        .with_cookies_from(&again)
        .await
        .assert_see("Mug")
        .assert_see(r#"data-gp247-wishlist-count>1<"#);
}

/// Signing in joins the saved list with the one made before as sets: saved products first, none twice.
#[laravel::test(app = support::customer::create)]
async fn signing_in_joins_the_lists_as_sets(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let visit = add(&app, &visit, "wishlist", &mug).await;
    let out = app.post("/customer/logout").with_cookies_from(&visit).await;
    let guest = add(&app, &out, "wishlist", &cup).await;
    let guest = add(&app, &guest, "wishlist", &mug).await;

    let again = app
        .post("/customer/login")
        .with_cookies_from(&guest)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;

    let page = app.get("/wishlist").with_cookies_from(&again).await;
    page.assert_see_in_order(&["Mug", "Cup"]);
    assert_eq!(
        page.text().matches(r#"data-testid="storefront-product-card""#).count(),
        2
    );
    let row = saved(&id, "wishlist", ROOT).await.expect("saved");
    assert_eq!(row.matches(&mug).count(), 1, "{row}");
}

/// A guest list joined once is not joined again: a sign-in sent again with the old session does not bring back a
/// product removed since.
#[laravel::test(app = support::customer::create)]
async fn a_list_joined_once_is_not_joined_again(_app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let guest = BTreeMap::from([(ListKind::Wishlist, list_of(&[&mug]))]);
    let first = product_lists::join(&guest, "browser-of-ana", &id).await.unwrap();
    product_lists::mirror(
        ListKind::Wishlist,
        &id,
        &first[&ListKind::Wishlist].list,
        &ProductList::default(),
    )
    .await
    .unwrap();

    let replay = product_lists::join(&guest, "browser-of-ana", &id).await.unwrap();

    assert!(replay[&ListKind::Wishlist].list.items.is_empty(), "{replay:?}");
}

/// Joining past the comparison's cap keeps the saved products and reports the others left out.
#[laravel::test(app = support::customer::create)]
async fn joining_past_the_cap_keeps_the_saved_products(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mut ids = Vec::new();
    for name in ["a", "b", "c", "d", "e"] {
        ids.push(product(ROOT, name, &format!("Product {name}"), "5").await);
    }
    let mut visit = signed_in(&app, "ana@example.com").await;
    for id in &ids[..4] {
        visit = add(&app, &visit, "compare", id).await;
    }
    let out = app.post("/customer/logout").with_cookies_from(&visit).await;
    let guest = add(&app, &out, "compare", &ids[4]).await;

    let again = app
        .post("/customer/login")
        .with_cookies_from(&guest)
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;

    let page = app.get("/compare").with_cookies_from(&again).await;
    page.assert_see("Some products of your saved Compare")
        .assert_see("Product a")
        .assert_dont_see("Product e");
    assert!(
        saved(&id, "compare", ROOT)
            .await
            .is_some_and(|row| !row.contains(&ids[4]))
    );
}

/// A browser remembered for the customer joins its guest lists when it signs the customer in again.
#[laravel::test(app = support::customer::create)]
async fn a_remembered_browser_joins_its_lists_too(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = app
        .post("/customer/login")
        .form([("email", "ana@example.com"), ("password", PASSWORD), ("remember", "1")])
        .await;
    let cookie = visit.cookie("gp247_customer_remember").expect("remember cookie");
    let guest = add(&app, &app.get("/").await, "wishlist", &mug).await;

    app.get("/wishlist")
        .with_cookies_from(&guest)
        .cookie("gp247_customer_remember", &cookie)
        .await
        .assert_session_present("_auth.customer.id")
        .assert_see("Mug");
    assert!(saved(&id, "wishlist", ROOT).await.is_some_and(|row| row.contains(&mug)));
}

/// Each store keeps its own lists of the customer: signing in on one store's domain leaves the other's row alone.
#[laravel::test(app = support::customer::create)]
async fn each_store_keeps_its_own_lists(app: Application) {
    customers_ready().await;
    vendor_store().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let hat = product(VENDOR, "hat", "Hat", "7").await;
    let here = signed_in(&app, "ana@example.com").await;
    add(&app, &here, "wishlist", &mug).await;
    let there = app
        .post(format!("http://{VENDOR_DOMAIN}/customer/login"))
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await;
    app.post(format!("http://{VENDOR_DOMAIN}/wishlist_add"))
        .with_cookies_from(&there)
        .form([("product_id", hat.as_str())])
        .await
        .assert_status(303);

    let again = signed_in(&app, "ana@example.com").await;

    app.get("/wishlist")
        .with_cookies_from(&again)
        .await
        .assert_see("Mug")
        .assert_dont_see("Hat");
    assert!(
        saved(&id, "wishlist", VENDOR)
            .await
            .is_some_and(|row| row.contains(&hat))
    );
    assert!(
        saved(&id, "wishlist", ROOT)
            .await
            .is_some_and(|row| !row.contains(&hat))
    );
}

/// A customer locked while browsing loses the lists of the session, not the saved ones; deleting the customer deletes
/// those too.
#[laravel::test(app = support::customer::create)]
async fn locking_forgets_the_session_lists_and_deleting_the_saved_ones(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let visit = signed_in(&app, "ana@example.com").await;
    let visit = add(&app, &visit, "wishlist", &mug).await;
    lock(&id).await;

    app.get("/wishlist")
        .with_cookies_from(&visit)
        .await
        .assert_see(r#"data-testid="storefront-wishlist-empty""#);
    assert!(saved(&id, "wishlist", ROOT).await.is_some());

    delete(std::slice::from_ref(&id), &None).await.unwrap().unwrap();
    assert!(saved(&id, "wishlist", ROOT).await.is_none());
}

/// A sign-in failing after the lists were joined is not remembered as done: the guest's list is joined at the next
/// attempt.
#[laravel::test(app = support::customer::create)]
async fn a_failed_sign_in_joins_the_guest_list_at_the_next_attempt(_app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let guest = BTreeMap::from([(ListKind::Compare, list_of(&[&mug]))]);
    let failed: laravel::Result<()> = db::transaction(async |_| {
        product_lists::join(&guest, "browser-of-ana", &id).await?;
        Err(laravel::Error::msg("the sign-in failed after the join"))
    })
    .await;
    assert!(failed.is_err());
    // WHY a short wait: the mark is taken away by a background task once the rollback is seen.
    for _ in 0..30 {
        if !cart_store::joined_before("browser-of-ana", &id).await.unwrap() {
            break;
        }
        laravel::task::sleep(100.milliseconds()).await;
    }

    let joined = product_lists::join(&guest, "browser-of-ana", &id).await.unwrap();

    assert_eq!(joined[&ListKind::Compare].list.ids(ROOT), vec![mug]);
}

/// Two browsers of one customer change the list in turn: neither undoes what the other saved.
#[laravel::test(app = support::customer::create)]
async fn two_browsers_do_not_undo_each_others_changes(app: Application) {
    customers_ready().await;
    let id = customer("ana@example.com").await;
    let mug = product(ROOT, "mug", "Mug", "5").await;
    let cup = product(ROOT, "cup", "Cup", "3").await;
    let phone = signed_in(&app, "ana@example.com").await;
    let desk = signed_in(&app, "ana@example.com").await;

    add(&app, &phone, "wishlist", &mug).await;
    add(&app, &desk, "wishlist", &cup).await;

    let row = saved(&id, "wishlist", ROOT).await.expect("saved");
    assert!(row.contains(&mug) && row.contains(&cup), "{row}");
}
