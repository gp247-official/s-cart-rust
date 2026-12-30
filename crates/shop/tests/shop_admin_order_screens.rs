//! Feature-Test: the order screens — the list shows totals in each order's currency, the detail shows lines with
//! their options and variant slug, money, history and the lock of a finalized order; status, shipping status and delete
//! are posted under the detail path, refusals come back as a message; another store's order cannot be read; an
//! administrator without the permission cannot open the screens.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-currency-display
// @aidlc-story US-SADM-order-attribute-display
// @aidlc-story US-SADM-order-attribute-slug
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-story US-SADM-007
// @aidlc-adr ADR-shop-admin-order-screen-composition

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::order::queries::detail;
use gp247_shop::shop_admin::domain::order::status::{DONE, NEW};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{admin, assert_shop_page, create, owner};
use support::order::{ROOT, history, order, product};
use support::queries::{Heard, plan};

const ORDERS: &str = "/gp247_admin/order";

fn detail_url(id: &str) -> String {
    format!("{ORDERS}/detail/{id}")
}

#[laravel::test(app = create)]
async fn the_list_shows_each_total_in_the_order_currency(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::shipping::currencies().await;
    let shirt = product(ROOT, "LIST", "5").await;
    order(ROOT, "OD-USD", NEW, &[(&shirt, "2", "1234.5")]).await;

    let page = app.get(ORDERS).acting_as(&owner).await.assert_ok().assert_inertia();

    assert_shop_page(&page, "shop::order/Orders");
    let paged = &page.page().props["rows"];
    assert_eq!(
        (&paged["total"], &paged["last_page"]),
        (&serde_json::json!(1), &serde_json::json!(1)),
        "the list says how many orders there are"
    );
    let rows = &page.page().props["rows"]["data"];
    assert_eq!(rows[0]["id"], "OD-USD");
    assert_eq!(
        rows[0]["total"], "2,469.00USD",
        "the test USD row writes its code after the amount"
    );
    app.get(format!("{ORDERS}?status={DONE}"))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("rows.data", 0);
    app.get(format!("{ORDERS}?q=OD-USD&from=2000-01-01"))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("rows.data", 1);
}

#[laravel::test(app = create)]
async fn the_detail_shows_options_slug_money_history_and_the_lock(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::shipping::currencies().await;
    let shirt = product(ROOT, "DETAIL", "5").await;
    let id = order(ROOT, "OD-DETAIL", DONE, &[(&shirt, "1", "10")]).await;
    let group = support::catalog::attribute_group(ROOT, "Color").await;
    let attribute = format!(r#"{{"{group}":"Red__2.00__red"}}"#);
    db::query!("UPDATE gp247_shop_order_detail SET attribute = {attribute} WHERE order_id = {id}")
        .update()
        .await
        .unwrap();

    let page = app
        .get(detail_url(&id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();

    assert_shop_page(&page, "shop::order/OrderDetail");
    let props = &page.page().props;
    assert_eq!(props["detail"]["locked"], true);
    let option = &props["detail"]["lines"][0]["attributes"][0];
    assert_eq!(
        (option["group"].as_str(), option["value"].as_str()),
        (Some("Color"), Some("Red"))
    );
    assert_eq!(
        (option["addPrice"].as_str(), option["slug"].as_str()),
        (Some("2.00"), Some("red"))
    );
    let total = props["detail"]["totals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["code"] == "total")
        .unwrap()
        .clone();
    assert_eq!(total["amount"], "10.00");
    app.get(detail_url("OD-NOPE"))
        .acting_as(&owner)
        .await
        .assert_not_found();
}

#[laravel::test(app = create)]
async fn status_shipping_status_and_delete_are_posted_on_the_detail(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirt = product(ROOT, "POST", "5").await;
    let id = order(ROOT, "OD-POST", NEW, &[(&shirt, "1", "10")]).await;

    app.post(format!("{}/status", detail_url(&id)))
        .acting_as(&owner)
        .json(json!({ "status": 3 }))
        .await
        .assert_redirect();
    app.post(format!("{}/status", detail_url(&id)))
        .acting_as(&owner)
        .json(json!({ "status": 999 }))
        .await
        .assert_invalid(&["order"]);
    app.post(format!("{}/shipping_status", detail_url(&id)))
        .acting_as(&owner)
        .json(json!({ "status": 2 }))
        .await
        .assert_redirect();
    assert_eq!(support::order::status(&id).await, Some(3));

    app.post(format!("{}/delete", detail_url(&id)))
        .acting_as(&owner)
        .await
        .assert_invalid(&["order"]);
    db::query!("UPDATE gp247_shop_order SET shipping_status = 1 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    app.post(format!("{}/delete", detail_url(&id)))
        .acting_as(&owner)
        .await
        .assert_redirect_to(ORDERS);
    assert_eq!(support::order::status(&id).await, None);
    assert_eq!(history(&id).await.last().map(String::as_str), Some("Order deleted"));
}

#[laravel::test(app = create)]
async fn another_stores_order_is_not_read_and_a_clerk_without_permission_is_refused(app: Application) {
    assert_test_database().await;
    let shirt = product(ROOT, "SCOPE", "5").await;
    let id = order(ROOT, "OD-SCOPE", NEW, &[(&shirt, "1", "10")]).await;
    let other = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B").unwrap();

    assert!(detail(&id, &Some(other)).await.unwrap().is_none());
    assert!(detail(&id, &Some(StoreId::root())).await.unwrap().is_some());

    let clerk = admin("clerk", None).await;
    app.get(ORDERS).acting_as(&clerk).await.assert_forbidden();
    app.post(format!("{}/status", detail_url(&id)))
        .acting_as(&clerk)
        .json(json!({ "status": 4 }))
        .await
        .assert_forbidden();
    assert_eq!(support::order::status(&id).await, Some(NEW));
}

#[laravel::test(app = create)]
async fn the_administrator_runs_failed_side_effects_again_from_the_detail(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirt = product(ROOT, "RETRY", "5").await;
    let id = order(ROOT, "OD-RETRY", NEW, &[(&shirt, "1", "10")]).await;
    let effect: i64 = db::query!(
        "INSERT INTO gp247_shop_order_effect (order_id, store_id, kind, old_status, new_status, status, hooks, failed_hooks, error, attempt, created_at, updated_at)
         VALUES ({id}, '1', 'status', 1, 2, 'failed', '[\"crm\"]', '[\"crm\"]', 'hook crm: down', 1, LOCALTIMESTAMP(0), LOCALTIMESTAMP(0)) RETURNING id"
    )
    .scalar()
    .await
    .unwrap()
    .unwrap();

    let page = app.get(detail_url(&id)).acting_as(&owner).await.assert_inertia();
    assert_eq!(page.page().props["effects"][0]["status"], "failed");
    app.post(format!("{}/effects/{effect}/retry", detail_url(&id)))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert_eq!(
        support::order::effects(&id).await[0].0,
        "done",
        "no hook is registered here, so the new run completes"
    );
    app.post(format!("{}/effects/{effect}/retry", detail_url(&id)))
        .acting_as(&owner)
        .await
        .assert_not_found();
}

/// The search box finds an order by its number and by the email, first name or last name of the buyer; the status
/// filter narrows the result.
#[laravel::test(app = create)]
async fn the_list_finds_orders_by_number_and_buyer(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::shipping::currencies().await;
    let shirt = product(ROOT, "FIND", "5").await;
    for (id, status) in [("OD-FIND-1", NEW), ("OD-FIND-2", DONE)] {
        order(ROOT, id, status, &[(&shirt, "1", "10")]).await;
    }
    db::query!("UPDATE gp247_shop_order SET email = 'lan@find.example', first_name = 'Lan', last_name = 'Nguyen' WHERE id = 'OD-FIND-1'")
        .update()
        .await
        .unwrap();
    for (filter, count) in [
        ("q=FIND-1".to_string(), 1),
        ("q=lan@find".to_string(), 1),
        ("q=Lan".to_string(), 1),
        ("q=nguyen".to_string(), 1),
        ("q=OD-FIND".to_string(), 2),
        (format!("q=OD-FIND&status={DONE}"), 1),
        ("q=nothing-like-it".to_string(), 0),
    ] {
        let page = app
            .get(format!("{ORDERS}?{filter}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia();
        assert_eq!(page.page().props["rows"]["total"], count, "{filter}");
    }
}

/// The newest orders come from an index: the list opens as fast in a shop with a million orders as in a new one.
#[laravel::test(app = create)]
async fn the_list_does_not_read_every_order(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::shipping::currencies().await;
    let shirt = product(ROOT, "MANY", "5").await;
    order(ROOT, "OD-MANY", NEW, &[(&shirt, "1", "5")]).await;
    let orders = Heard::on("gp247_shop_order");
    app.get(ORDERS).acting_as(&owner).await.assert_ok();
    let (_, lists) = orders.take();
    let plan = plan(lists.first().expect("the page lists orders")).await;
    assert!(plan.contains("gp247_shop_order_created_at_index"), "{plan}");
}
