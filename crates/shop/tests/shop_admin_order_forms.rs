//! Feature-Test: the create and edit screens of orders over HTTP — the create page, the product picker of the store
//! with options, stock and tax, the customer lookup, an order created from the form, and the header / fee / line
//! actions of the detail; a finalized order answers with a message.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-order-create-stock-feedback
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-adr ADR-shop-admin-order-screen-composition

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::domain::order::status::{DONE, NEW};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};
use support::order::{ROOT, history, order, product, set_config, statuses};

const ORDERS: &str = "/gp247_admin/order";

#[laravel::test(app = create)]
async fn the_create_page_and_the_picker_offer_the_stores_products(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::payment::currencies().await;
    let shirt = product(ROOT, "FPICK", "4").await;
    let group = support::catalog::attribute_group(ROOT, "Size").await;
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, sort, status) VALUES ('XL', {group}::int, {shirt}, 3, 0, 1)"
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        "INSERT INTO gp247_shop_customer (id, first_name, email, phone, store_id, status) VALUES ('CUS-1', 'Bea', 'bea@example.test', '0901', '1', 1)"
    )
    .insert()
    .await
    .unwrap();

    let page = app
        .get(format!("{ORDERS}/create"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::order/OrderCreate");
    let picked = app
        .get(format!("{ORDERS}/product_search?term=FPI"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .json();
    assert_eq!(picked[0]["id"], shirt);
    assert_eq!(picked[0]["stock"], "4");
    assert_eq!(picked[0]["attributes"][0]["options"][0]["name"], "XL");
    let customer = app
        .get(format!("{ORDERS}/user_info?id=CUS-1"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .json();
    assert_eq!(customer["first_name"], "Bea");
    app.get(format!("{ORDERS}/user_info?id=CUS-NONE"))
        .acting_as(&owner)
        .await
        .assert_not_found();
}

#[laravel::test(app = create)]
async fn an_order_is_created_from_the_form_and_bad_lines_come_back_as_errors(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    support::payment::currencies().await;
    let shirt = product(ROOT, "FCREATE", "4").await;
    let form = |qty: &str| {
        json!({
            "status": 1, "currency": "USD", "exchange_rate": "1", "payment_method": "manual",
            "contact": { "first_name": "Ann", "address1": "1 St", "country": "VN" },
            "shipping": "2", "discount": "0", "received": "0",
            "lines": [{ "product_id": shirt, "qty": qty, "price": "10", "tax": "0" }],
        })
    };

    app.post(format!("{ORDERS}/create"))
        .acting_as(&owner)
        .json(form("0"))
        .await
        .assert_invalid(&["lines.0.qty"]);
    app.post(format!("{ORDERS}/create"))
        .acting_as(&owner)
        .json(form("2"))
        .await
        .assert_redirect();

    let id: String = db::query!("SELECT id FROM gp247_shop_order")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    let total: laravel::numeric::Decimal = db::query!("SELECT total FROM gp247_shop_order WHERE id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(total, "22".parse().unwrap());
    assert_eq!(history(&id).await, vec!["New order"]);
}

#[laravel::test(app = create)]
async fn the_detail_changes_header_fees_and_lines_but_not_on_a_finalized_order(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    statuses().await;
    support::payment::currencies().await;
    let shirt = product(ROOT, "FEDIT", "9").await;
    let id = order(ROOT, "OD-FEDIT", NEW, &[(&shirt, "1", "10")]).await;
    let detail = format!("{ORDERS}/detail/{id}");
    let line: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();

    app.post(format!("{detail}/info"))
        .acting_as(&owner)
        .json(json!({ "values": { "phone": "0912" } }))
        .await
        .assert_redirect();
    app.post(format!("{detail}/total"))
        .acting_as(&owner)
        .json(json!({ "code": "shipping", "value": "3" }))
        .await
        .assert_redirect();
    app.post(format!("{detail}/total"))
        .acting_as(&owner)
        .json(json!({ "code": "discount", "value": "50" }))
        .await
        .assert_invalid(&["value"]);
    app.post(format!("{detail}/item"))
        .acting_as(&owner)
        .json(json!({ "detail_id": line, "qty": "2", "price": "10", "tax": "0" }))
        .await
        .assert_redirect();
    app.post(format!("{detail}/item"))
        .acting_as(&owner)
        .json(json!({ "product_id": shirt, "qty": "1", "price": "5" }))
        .await
        .assert_redirect();
    let added: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id} AND id <> {line}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    app.post(format!("{detail}/item/{added}/delete"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    let total: laravel::numeric::Decimal = db::query!("SELECT total FROM gp247_shop_order WHERE id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(total, "23".parse().unwrap());

    db::query!("UPDATE gp247_shop_order SET status = {DONE} WHERE id = {id}")
        .update()
        .await
        .unwrap();
    app.post(format!("{detail}/info"))
        .acting_as(&owner)
        .json(json!({ "values": { "phone": "1" } }))
        .await
        .assert_invalid(&["order"]);
}

#[laravel::test(app = create)]
async fn the_forms_search_customers_and_give_the_tax_and_fields_of_the_shop(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    statuses().await;
    support::payment::currencies().await;
    let shirt = product(ROOT, "FTAX%", "4").await;
    db::query!("UPDATE gp247_shop_product SET tax_id = 'auto' WHERE id = {shirt}")
        .update()
        .await
        .unwrap();
    db::query!("INSERT INTO gp247_shop_tax (id, name, value) VALUES (91, 'VAT', 8)")
        .insert()
        .await
        .unwrap();
    for (id, name, store) in [
        ("CUS-A", "Bea", "1"),
        ("CUS-B", "Beatrix", "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B"),
    ] {
        db::query!(
            "INSERT INTO gp247_shop_customer (id, first_name, store_id, status) VALUES ({id}, {name}, {store}, 1)"
        )
        .insert()
        .await
        .unwrap();
    }
    let get = async |path: &str| {
        app.get(format!("{ORDERS}/{path}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .json()
    };

    assert_eq!(get("product_search?term=FTAX").await[0]["taxRate"], "0", "no tax set");
    set_config("0", "product_tax", "91").await;
    let picked = get("product_search?term=FTAX%25").await;
    assert_eq!(picked[0]["taxRate"], "8");
    assert_eq!(
        get("product_search?term=X%25Z").await,
        json!([]),
        "% is searched as typed"
    );
    let found = get("customer_search?term=bea").await;
    assert_eq!(found, json!([{ "id": "CUS-A", "name": "Bea", "email": null }]));

    let id = order(ROOT, "OD-FFORM", NEW, &[(&shirt, "1", "10")]).await;
    for path in ["create".to_string(), format!("detail/{id}")] {
        let page = app
            .get(format!("{ORDERS}/{path}"))
            .acting_as(&owner)
            .await
            .assert_ok()
            .assert_inertia();
        let props = &page.page().props;
        assert_eq!(
            props["form"]["contact"][0],
            json!({ "name": "first_name", "required": true }),
            "{path}"
        );
        assert_eq!(props["form"]["paymentRequired"], true, "{path}");
        let methods = props["form"]["paymentMethods"].as_array().unwrap();
        assert!(
            methods.contains(&json!("manual")),
            "a fresh shop has one to choose, {path}"
        );
        assert!(props["address"]["schema"]["fields"].is_array(), "{path}");
        assert_eq!(props["address"]["endpoint"], "/address", "{path}");
    }
}

#[laravel::test(app = create)]
async fn an_order_shows_its_own_currency_its_requests_and_the_options_to_edit(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    statuses().await;
    support::payment::currencies().await;
    let shirt = product(ROOT, "FVIEW", "4").await;
    let group = support::catalog::attribute_group(ROOT, "Size").await;
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, sort, status) VALUES ('XL', {group}::int, {shirt}, 50000, 0, 1)"
    )
    .insert()
    .await
    .unwrap();
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, status, is_base, sort, thousands)
         VALUES ('Old dong', 'XVD', 'd', 25000, 0, 0, 0, 9, ',')"
    )
    .insert()
    .await
    .unwrap();
    let id = order(ROOT, "OD-FVIEW", NEW, &[(&shirt, "1", "150000")]).await;
    let attribute = format!(r#"{{"{group}":"XL__50000.00"}}"#);
    db::query!("UPDATE gp247_shop_order SET currency = 'XVD', exchange_rate = 25000 WHERE id = {id}")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_order_detail SET attribute = {attribute} WHERE order_id = {id}")
        .update()
        .await
        .unwrap();
    for n in 0..2 {
        let status = if n == 0 { "cancelled" } else { "open" };
        db::query!(
            "INSERT INTO gp247_payment_request (direction, amount, currency, settled_amount, status, purpose, subject_type, subject_id, store_id)
             VALUES ('in', 150000, 'XVD', 0, {status}, 'order.balance', 'shop_order', {id}, '1')"
        )
        .insert()
        .await
        .unwrap();
    }

    let page = app
        .get(format!("{ORDERS}/detail/{id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let props = &page.page().props;
    let line = &props["detail"]["lines"][0];
    assert_eq!(
        line["price"], "150,000",
        "no decimals in the order's currency, though it is switched off"
    );
    assert_eq!(line["attributes"][0]["addPrice"], "50,000");
    assert_eq!(line["options"][&group], "XL");
    assert_eq!(props["optionGroups"][&shirt][0]["options"][0]["name"], "XL");
    assert_eq!(props["paymentRequests"][0]["status"], "open", "newest first");
    assert_eq!(props["paymentRequests"][1]["status"], "cancelled");
    assert_eq!(props["paymentRequests"][0]["amount"], "150,000");

    let invoice = app
        .get(format!("{ORDERS}/invoice?order_id={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let printed = &invoice.page().props["detail"];
    assert!(
        printed["ledger"].is_null() && printed["history"].is_null(),
        "nothing internal on the invoice"
    );

    let keys = async || -> Vec<String> {
        let page = app.get(ORDERS).acting_as(&owner).await.assert_ok().assert_inertia();
        let columns = page.page().props["columns"].as_array().unwrap().clone();
        columns.iter().map(|c| c["key"].as_str().unwrap().to_string()).collect()
    };
    assert!(keys().await.contains(&"email".to_string()));
    set_config("0", "customer_email", "0").await;
    assert!(
        !keys().await.contains(&"email".to_string()),
        "the shop does not ask for an email"
    );
}

#[laravel::test(app = create)]
async fn a_refusal_names_the_product_and_the_limit(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    statuses().await;
    support::payment::currencies().await;
    set_config("0", "product_stock", "1").await;
    set_config("0", "product_buy_out_of_stock", "0").await;
    let shirt = product(ROOT, "FTEXT", "1").await;
    for (key, text) in [
        ("cart.item_over_qty", "SKU :sku: :qty"),
        ("admin.order.payment_request_over", "At most :max"),
    ] {
        db::query!(
            "INSERT INTO gp247_languages (code, text, position, location) VALUES ({key}, {text}, 'test', 'en')
             ON CONFLICT (code, location) DO UPDATE SET text = EXCLUDED.text"
        )
        .insert()
        .await
        .unwrap();
    }

    let refused = app
        .post(format!("{ORDERS}/create"))
        .acting_as(&owner)
        .json(json!({
            "status": 1, "currency": "USD", "exchange_rate": "1", "payment_method": "manual",
            "contact": { "first_name": "Ann", "address1": "1 St", "country": "VN" },
            "lines": [{ "product_id": shirt, "qty": "3", "price": "10" }],
        }))
        .await
        .assert_invalid(&["lines.0.qty"])
        .json();
    assert_eq!(refused["errors"]["lines.0.qty"][0], "SKU FTEXT: 3");
}
