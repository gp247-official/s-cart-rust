//! Feature-Test: what a seller sees on opening an order — each line with the picture of its product, a line whose product is
//! gone still listed without one, and what the three boxes at the top read: the status, the money still owed and whether the
//! goods were sent.
// @aidlc-unit shop-admin
// @aidlc-story US-shop-admin-order-next-steps
// @aidlc-adr ADR-shop-admin-order-screen-composition

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::domain::order::status::{DONE, NEW};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{create, owner};
use support::order::{ROOT, order, product};

/// The `detail` prop of order `id`, as the owner of the shop gets it.
async fn detail(app: &Application, id: &str) -> Value {
    support::shipping::currencies().await;
    detail_as(app, &owner().await, id).await
}

/// The `detail` prop of order `id`, as `admin` gets it.
async fn detail_as(app: &Application, admin: &AdminUser, id: &str) -> Value {
    let page = app
        .get(format!("/gp247_admin/order/detail/{id}"))
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia();
    page.page().props["detail"].clone()
}

#[laravel::test(app = create)]
async fn each_line_of_an_order_comes_with_the_picture_of_its_product(app: Application) {
    assert_test_database().await;
    let shirt = product(ROOT, "PICTURE", "5").await;
    let plain = product(ROOT, "PLAIN", "5").await;
    db::query!("UPDATE gp247_shop_product SET image = '/data/product/shirt.png' WHERE id = {shirt}")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_product SET image = '' WHERE id = {plain}")
        .update()
        .await
        .unwrap();
    let id = order(ROOT, "OD-PICTURE", NEW, &[(&shirt, "1", "10"), (&plain, "2", "5")]).await;

    let detail = detail(&app, &id).await;

    let pictures: Vec<&Value> = detail["lines"]
        .as_array()
        .expect("lines")
        .iter()
        .map(|line| &line["image"])
        .collect();
    assert_eq!(pictures, [&json!("/data/product/shirt.png"), &Value::Null]);
}

#[laravel::test(app = create)]
async fn a_line_whose_product_was_deleted_is_still_listed_without_a_picture(app: Application) {
    assert_test_database().await;
    let shirt = product(ROOT, "GONE", "5").await;
    let id = order(ROOT, "OD-GONE", NEW, &[(&shirt, "3", "10")]).await;
    db::query!("DELETE FROM gp247_shop_product WHERE id = {shirt}")
        .delete()
        .await
        .unwrap();

    let detail = detail(&app, &id).await;

    let line = &detail["lines"][0];
    assert_eq!(
        (&line["name"], &line["qty"], &line["image"]),
        (&json!("Shirt"), &json!("3"), &Value::Null)
    );
}

#[laravel::test(app = create)]
async fn an_order_says_what_is_owed_and_whether_the_goods_were_sent(app: Application) {
    assert_test_database().await;
    let shirt = product(ROOT, "STEPS", "5").await;
    let open = order(ROOT, "OD-OPEN", NEW, &[(&shirt, "2", "10")]).await;
    let done = order(ROOT, "OD-FINISHED", DONE, &[(&shirt, "1", "10")]).await;

    support::shipping::currencies().await;
    let owner = owner().await;
    let open = detail_as(&app, &owner, &open).await;
    let balance = open["totals"]
        .as_array()
        .expect("totals")
        .iter()
        .find(|row| row["code"] == "balance")
        .expect("balance")
        .clone();
    assert_eq!(balance["value"].as_str().unwrap().parse::<f64>().unwrap(), 20.0);
    assert_eq!(
        (&open["locked"], &open["order"]["shippingStatus"]),
        (&json!(false), &json!(1))
    );

    // A finished order asks for nothing more, whatever is owed.
    let done = detail_as(&app, &owner, &done).await;
    assert_eq!(done["locked"], json!(true));
}
