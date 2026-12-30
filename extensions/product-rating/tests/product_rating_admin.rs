//! Feature-Test: the shop moderates reviews — approves them so they show, rejects them only with a listed reason
//! (logged with who did it), answers publicly, sees only its own store's reviews, keeps deleting for system
//! administrators — and sets the review rules per store over the shared ones.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-moderate-review
// @aidlc-story US-product-rating-moderation-accountability
// @aidlc-story US-product-rating-shop-reply
// @aidlc-story US-product-rating-delete-admin-only
// @aidlc-story US-product-rating-admin-config
// @aidlc-story US-product-rating-store-scope
// @aidlc-story US-product-rating-store-setup
// @aidlc-adr ADR-plugin-manager-bundled-product-rating

mod support;

use gp247_core::admin_shell::domain::list_query::ListParams;
use gp247_core::kernel::StoreId;
use gp247_core::testing::bundled::administrator;
use gp247_product_rating::application::queries::{LIST as LIST_SPEC, admin_list};
use gp247_product_rating::application::service::{self, ReviewError};
use gp247_product_rating::application::settings::{REQUIRE_PURCHASED, settings};
use laravel::testing::prelude::*;
use serde_json::json;
use support::{OTHER_STORE, create, customer, log_of, page, product, product_of, ready, review, reviews, setting};

const LIST: &str = "/gp247_admin/product-rating/review";

/// The list shows the reviews waiting; approving one publishes it on the product page and logs who did it.
#[laravel::test(app = create)]
async fn approving_a_review_publishes_it_and_logs_who_did_it(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let id = review(&shirt, &ana, "Ana Lee", 4, 0, "").await;
    let owner = administrator("owner").await;
    let screen = app
        .get(format!("{LIST}?status=pending"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(screen.page().component, "product-rating::Reviews");
    let rows = &screen.page().props["rows"]["data"];
    assert_eq!(rows[0]["customerName"], "Ana Lee");
    assert_eq!(rows[0]["productName"], "Shirt");
    app.post("/gp247_admin/product-rating/review/approve")
        .acting_as(&owner)
        .json(json!({ "id": id }))
        .await
        .assert_redirect();
    assert_eq!(reviews(&shirt).await[0].2, 1);
    assert_eq!(
        log_of(id).await,
        [("approve".to_string(), None, Some(owner.id.clone()), None)]
    );
    app.get(page("shirt")).await.assert_ok().assert_see("Ana Lee");
}

/// A rejection needs a reason from the list; the reason and the note are kept and logged.
#[laravel::test(app = create)]
async fn a_rejection_needs_a_listed_reason_and_is_logged(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let id = review(&shirt, &ana, "Ana Lee", 1, 1, "").await;
    let owner = administrator("owner").await;
    app.post("/gp247_admin/product-rating/review/reject")
        .acting_as(&owner)
        .json(json!({ "id": id, "reason": "bad_score" }))
        .await
        .assert_invalid(&["reason"]);
    assert_eq!(reviews(&shirt).await[0].2, 1, "still published");
    app.post("/gp247_admin/product-rating/review/reject")
        .acting_as(&owner)
        .json(json!({ "id": id, "reason": "spam", "text": "Link to another shop" }))
        .await
        .assert_redirect();
    assert_eq!(reviews(&shirt).await[0].2, 2);
    assert_eq!(
        log_of(id).await,
        [(
            "reject".to_string(),
            Some("spam".to_string()),
            Some(owner.id.clone()),
            None
        )]
    );
    assert!(!app.get(page("shirt")).await.text().contains("Ana Lee"));
}

/// The shop answers a review publicly, and withdraws the answer by saving it empty; each answer is logged.
#[laravel::test(app = create)]
async fn the_shop_answers_a_review_publicly(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let id = review(&shirt, &ana, "Ana Lee", 3, 1, "").await;
    let owner = administrator("owner").await;
    app.post("/gp247_admin/product-rating/review/reply")
        .acting_as(&owner)
        .json(json!({ "id": id, "text": "We are sorry, a new size chart is online." }))
        .await
        .assert_redirect();
    app.get(page("shirt"))
        .await
        .assert_see("Reply from the shop")
        .assert_see("We are sorry, a new size chart is online.");
    app.post("/gp247_admin/product-rating/review/reply")
        .acting_as(&owner)
        .json(json!({ "id": id, "text": "   " }))
        .await
        .assert_redirect();
    assert!(!app.get(page("shirt")).await.text().contains("Reply from the shop"));
    let log = log_of(id).await;
    assert_eq!(log.len(), 2);
    assert!(log.iter().all(|line| line.0 == "reply"));
}

/// Only a system administrator deletes reviews for good, with their log.
#[laravel::test(app = create)]
async fn only_a_system_administrator_deletes_reviews(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let id = review(&shirt, &ana, "Ana Lee", 3, 0, "").await;
    let owner = administrator("owner").await;
    let staff = laravel::model::create!(gp247_core::admin_shell::AdminUser {
        id: "AU-staff",
        username: "staff",
        password: "Correct-Horse-9",
        name: "Staff",
        email: "staff@example.test",
    })
    .await
    .expect("staff");
    gp247_core::rbac::application::seed::assign_role(&staff.username, "view.all")
        .await
        .expect("assign")
        .expect("known role");
    app.post("/gp247_admin/product-rating/review/delete")
        .acting_as(&staff)
        .json(json!({ "ids": [id] }))
        .await
        .assert_forbidden();
    assert_eq!(reviews(&shirt).await.len(), 1);
    app.post("/gp247_admin/product-rating/review/approve")
        .acting_as(&owner)
        .json(json!({ "id": id }))
        .await
        .assert_redirect();
    app.post("/gp247_admin/product-rating/review/delete")
        .acting_as(&owner)
        .json(json!({ "ids": [id] }))
        .await
        .assert_redirect();
    assert!(reviews(&shirt).await.is_empty());
    assert!(log_of(id).await.is_empty());
}

/// An administrator of one store neither sees nor touches the reviews of another store (the admin request binds
/// the root store until multi-store; the scope is checked where the service reads and writes).
#[laravel::test(app = create)]
async fn a_store_sees_and_moderates_only_its_own_reviews(_app: Application) {
    ready().await;
    laravel::db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ({OTHER_STORE}, 'other', 'other.example.test', 'en', 'USD', 1, '') ON CONFLICT (id) DO NOTHING"
    )
    .insert()
    .await
    .expect("other store");
    let mine = product("shirt", "Shirt").await;
    let theirs = product_of(OTHER_STORE, "mug", "Mug").await;
    let ana = customer("ana@example.test", "Ana").await;
    review(&mine, &ana, "Ana Mine", 5, 0, "").await;
    let other = laravel::db::query!(
        "INSERT INTO gp247_product_review (store_id, seller_store_id, product_id, customer_id, order_id, customer_name, rating, status, created_at)
         VALUES ({OTHER_STORE}, {OTHER_STORE}, {theirs}, {ana}, '', 'Ana Theirs', 2, 0, now()) RETURNING id"
    )
    .insert_returning_id()
    .await
    .expect("review")
    .expect("id");
    let other = i32::try_from(other).expect("id");
    let root_only = vec!["1".to_string()];
    let query = LIST_SPEC.resolve(&ListParams::default());
    let names: Vec<String> = admin_list(&query, Some(&root_only), None)
        .await
        .expect("list")
        .items()
        .iter()
        .map(|row| row.customer_name.clone())
        .collect();
    assert_eq!(names, ["Ana Mine"]);
    for outcome in [
        service::approve(other, "AU-owner", Some(&root_only))
            .await
            .expect("approve"),
        service::reject(other, "AU-owner", "spam", "", Some(&root_only))
            .await
            .expect("reject"),
        service::reply(other, "AU-owner", "hello", Some(&root_only))
            .await
            .expect("reply"),
    ] {
        assert_eq!(outcome, Err(ReviewError::NotFound));
    }
    assert_eq!(
        service::delete(&[other], "AU-owner", Some(&root_only))
            .await
            .expect("delete"),
        0
    );
    assert_eq!(reviews(&theirs).await.len(), 1);
}

/// A store without settings follows the shared rules; its own setting wins once saved.
#[laravel::test(app = create)]
async fn a_store_follows_the_shared_rules_until_it_sets_its_own(_app: Application) {
    ready().await;
    assert!(settings(&StoreId::root()).await.expect("settings").require_purchased);
    gp247_core::testing::bundled::set_config(&StoreId::global(), "ProductRating", REQUIRE_PURCHASED, "0", false).await;
    assert!(!settings(&StoreId::root()).await.expect("settings").require_purchased);
    setting(REQUIRE_PURCHASED, "1").await;
    assert!(settings(&StoreId::root()).await.expect("settings").require_purchased);
}

/// The settings screen shows the review rules of the store.
#[laravel::test(app = create)]
async fn the_settings_screen_shows_the_review_rules(app: Application) {
    ready().await;
    let owner = administrator("owner").await;
    let screen = app
        .get("/gp247_admin/product-rating/config")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(screen.page().component, "core::config/Form");
    let props = serde_json::to_string(&screen.page().props).expect("props");
    assert!(props.contains(REQUIRE_PURCHASED));
    assert!(props.contains("productrating_rating_max"));
}

/// The status filter keeps the reviews in that status only.
#[laravel::test(app = create)]
async fn the_list_filters_reviews_by_status(app: Application) {
    ready().await;
    let shirt = product("shirt", "Shirt").await;
    let ana = customer("ana@example.test", "Ana").await;
    let binh = customer("binh@example.test", "Binh").await;
    review(&shirt, &ana, "Ana Lee", 4, 0, "").await;
    review(&shirt, &binh, "Binh Tran", 5, 1, "").await;
    let owner = administrator("owner").await;
    for (status, name) in [("pending", "Ana Lee"), ("approved", "Binh Tran")] {
        let screen = app
            .get(format!("{LIST}?status={status}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia();
        let rows = &screen.page().props["rows"];
        assert_eq!(rows["total"], 1, "{status}");
        assert_eq!(rows["data"][0]["customerName"], name, "{status}");
    }
}
