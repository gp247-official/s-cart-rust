//! Feature-Test: the newsletter screen — an administrator adds, edits and deletes subscribers of their store, an
//! address subscribes once per store, and another store neither sees nor changes them.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customer-write-service

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::subscribe::{self, SubscriberInput};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create_with_front, owner};

const SUBSCRIBERS: &str = "/gp247_admin/subscribe";
const OTHER_STORE: &str = "STO-01JZB8C0000000000000000002";

/// `(id, status, store_id)` of the subscribers with address `email`.
async fn stored(email: &str) -> Vec<(String, i16, String)> {
    db::query!("SELECT id, status, store_id FROM gp247_front_subscribe WHERE email = {email} ORDER BY store_id")
        .select_as()
        .await
        .expect("read subscribers")
}

/// A subscriber is added, switched off and deleted; a malformed or missing address is refused.
#[laravel::test(app = create_with_front)]
async fn an_administrator_adds_edits_and_deletes_a_subscriber(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(SUBSCRIBERS)
        .acting_as(&owner)
        .json(json!({ "email": "not-an-email", "status": "1" }))
        .await
        .assert_invalid(&["email"]);
    app.post(SUBSCRIBERS)
        .acting_as(&owner)
        .json(json!({ "email": "", "status": "1" }))
        .await
        .assert_invalid(&["email"]);
    app.post(SUBSCRIBERS)
        .acting_as(&owner)
        .json(json!({ "email": "reader@example.test", "status": "1" }))
        .await
        .assert_redirect();
    let (id, status, store) = stored("reader@example.test").await.remove(0);
    assert_eq!((status, store.as_str()), (1, "1"));

    let page = app
        .get(format!("{SUBSCRIBERS}?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::customer/Subscribers");
    page.has_count("rows.data", 1)
        .equals("editing.email", "reader@example.test");

    app.post(format!("{SUBSCRIBERS}/{id}"))
        .acting_as(&owner)
        .json(json!({ "email": "reader@example.test", "status": "0" }))
        .await
        .assert_redirect();
    assert_eq!(stored("reader@example.test").await[0].1, 0);

    app.post(format!("{SUBSCRIBERS}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [id] }))
        .await
        .assert_redirect();
    assert!(stored("reader@example.test").await.is_empty());
}

/// The same address subscribes once per store, whatever its letter case.
#[laravel::test(app = create_with_front)]
async fn an_address_subscribes_once_per_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(SUBSCRIBERS)
        .acting_as(&owner)
        .json(json!({ "email": "reader@example.test", "status": "1" }))
        .await
        .assert_redirect();
    app.post(SUBSCRIBERS)
        .acting_as(&owner)
        .json(json!({ "email": "Reader@Example.test", "status": "1" }))
        .await
        .assert_invalid(&["email"]);

    let other = StoreId::parse(OTHER_STORE).expect("store");
    let input = SubscriberInput {
        email: "reader@example.test".into(),
        status: "1".into(),
    };
    subscribe::save(&WriteContext::import(other), None, &input)
        .await
        .expect("save")
        .expect("another store may have the same reader");
    assert_eq!(stored("reader@example.test").await.len(), 2);
}

/// A subscriber belongs to one store: another store neither sees, changes nor deletes it.
#[laravel::test(app = create_with_front)]
async fn a_subscriber_is_only_seen_and_changed_by_its_store(_app: Application) {
    assert_test_database().await;
    let other = StoreId::parse(OTHER_STORE).expect("store");
    let input = SubscriberInput {
        email: "reader@example.test".into(),
        status: "1".into(),
    };
    let id = subscribe::save(&WriteContext::import(StoreId::root()), None, &input)
        .await
        .expect("save")
        .expect("accepted");

    assert!(
        subscribe::find(&id, &Some(other.clone()))
            .await
            .expect("find")
            .is_none()
    );
    let refused = subscribe::save(&WriteContext::import(other.clone()), Some(&id), &input)
        .await
        .expect("save")
        .expect_err("another store cannot change it");
    assert_eq!(refused[0].field, "store_id");
    assert_eq!(subscribe::delete(&[id], &Some(other)).await.expect("delete"), 0);
    assert_eq!(stored("reader@example.test").await.len(), 1);
}
