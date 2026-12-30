//! Feature-Test: an administrator creates an order — lines keep the price set and the options rebuilt from the
//! product, the stock is taken once (nothing for an order created canceled), the discount is shared before tax and
//! never above the goods, money already received reaches the ledger, and every bad line, an unknown status, a missing
//! name or a product of another store is refused without writing anything.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-create-line-normalization
// @aidlc-story US-SADM-order-line-integrity
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-SADM-order-create-stock-feedback
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-order-discount-pre-tax
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-php-deviations

mod support;

use std::collections::BTreeMap;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::customer::delete as delete_customers;
use gp247_shop::shop_admin::application::order::create::{NewLine, NewOrder, Reason, create_order};
use gp247_shop::shop_admin::domain::order::status::{CANCELED, NEW};
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use laravel::db;
use laravel::numeric::Decimal;
use support::order::{ROOT, admin_context, history, product, set_config, statuses, stock, stock_returned};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn line(product: &str, qty: &str, price: &str, tax: &str) -> NewLine {
    NewLine {
        product_id: product.into(),
        qty: d(qty),
        price: d(price),
        tax_rate: d(tax),
        name: None,
        options: BTreeMap::new(),
    }
}

fn input(lines: Vec<NewLine>) -> NewOrder {
    NewOrder {
        contact: BTreeMap::from([
            ("first_name".to_string(), "Ann".to_string()),
            ("email".to_string(), "ann@example.test".to_string()),
            ("address1".to_string(), "1 Main St".to_string()),
            ("country".to_string(), "VN".to_string()),
        ]),
        status: NEW,
        currency: "USD".into(),
        exchange_rate: d("1"),
        shipping: d("5"),
        discount: d("0"),
        received: d("0"),
        lines,
        ..NewOrder::default()
    }
}

async fn ready() {
    assert_test_database().await;
    statuses().await;
    support::payment::currencies().await;
}

/// `(subtotal, discount, tax, total, received, payment_status)` of order `id`.
async fn figures(id: &str) -> (Decimal, Decimal, Decimal, Decimal, Decimal, i32) {
    db::query!("SELECT subtotal, discount, tax, total, received, payment_status FROM gp247_shop_order WHERE id = {id}")
        .select_as::<(Decimal, Decimal, Decimal, Decimal, Decimal, i32)>()
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

#[laravel::test(app = support::create)]
async fn an_order_is_created_with_its_lines_money_stock_and_history() {
    ready().await;
    let shirt = product(ROOT, "CSHIRT", "5").await;
    let hat = product(ROOT, "CHAT", "5").await;
    let group = support::catalog::attribute_group(ROOT, "Size").await;
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, slug, sort, status) VALUES ('XL', {group}::int, {shirt}, 2, 'xl', 0, 1)"
    )
    .insert()
    .await
    .unwrap();
    let mut with_size = line(&shirt, "2", "30", "10");
    with_size.options = BTreeMap::from([(group.clone(), "XL".to_string())]);
    let mut order = input(vec![with_size, line(&hat, "1", "40", "0")]);
    order.discount = d("10");
    order.received = d("20");

    let created = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();

    assert_eq!(
        figures(&created.id).await,
        (d("100"), d("10"), d("5.40"), d("100.40"), d("20"), 2)
    );
    assert_eq!(stock(&shirt).await.0, d("3"));
    assert_eq!(stock(&hat).await.0, d("4"));
    let created_id = created.id.clone();
    let attribute: String = db::query!(
        "SELECT attribute FROM gp247_shop_order_detail WHERE order_id = {created_id} AND product_id = {shirt}"
    )
    .scalar()
    .await
    .unwrap()
    .unwrap();
    assert_eq!(attribute, format!(r#"{{"{group}":"XL__2.00__xl"}}"#));
    let rows: i64 = db::query!("SELECT count(*) FROM gp247_shop_order_total WHERE order_id = {created_id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rows, 6);
    let lines = history(&created.id).await;
    assert_eq!(lines[0], "New order");
    assert!(
        lines[1].starts_with("Payment recorded: 20 (20") && lines.len() == 2,
        "the time of the payment is written: {lines:?}"
    );
}

#[laravel::test(app = support::create)]
async fn an_order_created_canceled_takes_no_stock() {
    ready().await;
    let shirt = product(ROOT, "CCANCEL", "5").await;
    let mut order = input(vec![line(&shirt, "2", "10", "0")]);
    order.status = CANCELED;

    let created = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();

    assert_eq!(stock(&shirt).await.0, d("5"));
    assert!(stock_returned(&created.id).await);
}

#[laravel::test(app = support::create)]
async fn an_order_beyond_the_stock_is_refused_when_the_shop_tracks_stock() {
    ready().await;
    // WHY GLOBAL: the shop seeds these switches there, never on the store itself.
    set_config("0", "product_stock", "1").await;
    set_config("0", "product_buy_out_of_stock", "0").await;
    let shirt = product(ROOT, "COVER", "1").await;
    let hat = product(ROOT, "COVER2", "5").await;

    let refused = create_order(
        &admin_context(ROOT),
        &input(vec![line(&hat, "1", "10", "0"), line(&shirt, "2", "10", "0")]),
    )
    .await
    .unwrap()
    .unwrap_err();

    assert_eq!(refused[0].field, "lines.1.qty");
    assert_eq!(
        refused[0].reason,
        Reason::OverStock {
            sku: "COVER".into(),
            qty: "2".into()
        }
    );
    assert_eq!(stock(&hat).await.0, d("5"), "the whole order rolled back");
    let orders: i64 = db::query!("SELECT count(*) FROM gp247_shop_order")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(orders, 0);
}

#[laravel::test(app = support::create)]
async fn bad_input_is_refused_field_by_field() {
    ready().await;
    let shirt = product(ROOT, "CBAD", "5").await;
    let other = product("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B", "COTHER", "5").await;
    let group = support::catalog::attribute_group(ROOT, "Color").await;
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, sort, status) VALUES ('Red', {group}::int, {shirt}, 0, 0, 1)"
    )
    .insert()
    .await
    .unwrap();
    let mut order = input(vec![
        line(&shirt, "1", "10", "0"),
        line(&other, "1", "10", "0"),
        line(&shirt, "0", "10", "0"),
    ]);
    order.status = 99;
    order.contact.remove("first_name");
    order.discount = d("1000");

    let refused = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap_err();
    let fields: Vec<&str> = refused.iter().map(|p| p.field.as_str()).collect();

    for field in [
        "status",
        "first_name",
        "lines.0.options",
        "lines.1.product_id",
        "lines.2.options",
    ] {
        assert!(fields.contains(&field), "{field} in {fields:?}");
    }
    let empty = create_order(&admin_context(ROOT), &input(vec![]))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(empty[0].field, "lines");
    let mut no_options = input(vec![line(&product(ROOT, "CPLAIN", "5").await, "1", "10", "0")]);
    no_options.discount = d("10.01");
    let over = create_order(&admin_context(ROOT), &no_options)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(over[0].field, "discount");
}

#[laravel::test(app = support::create)]
async fn the_shop_settings_decide_what_the_form_requires() {
    ready().await;
    for key in [
        "customer_lastname",
        "customer_lastname_required",
        "customer_phone",
        "use_payment",
        "use_shipping",
    ] {
        set_config("0", key, "1").await;
    }
    let shirt = product(ROOT, "CREQ", "5").await;
    db::query!("INSERT INTO gp247_shop_customer (id, first_name, store_id, status) VALUES ('CUS-OTHER', 'Eve', 'STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B', 1)")
        .insert()
        .await
        .unwrap();
    let mut order = input(vec![line(&shirt, "1", "10", "0")]);
    order.contact.insert("phone".into(), "12345".into());
    order.contact.insert("email".into(), "not-an-email".into());
    order.customer_id = Some("CUS-OTHER".into());

    let refused = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap_err();
    let reason = |field: &str| refused.iter().find(|p| p.field == field).map(|p| p.reason.clone());

    for field in ["last_name", "payment_method", "shipping_method"] {
        assert_eq!(reason(field), Some(Reason::Rule(CatalogRule::Required)), "{field}");
    }
    assert_eq!(reason("phone"), Some(Reason::Key("customer.phone_regex")));
    assert_eq!(reason("email"), Some(Reason::Rule(CatalogRule::NotEmail)));
    assert_eq!(
        reason("customer_id"),
        Some(Reason::Rule(CatalogRule::Unknown)),
        "a customer of another store"
    );

    order.contact.insert("last_name".into(), "Lee".into());
    order.contact.insert("phone".into(), "0912345678".into());
    order.contact.insert("email".into(), "ann@example.test".into());
    order.customer_id = None;
    order.payment_method = Some("cash".into());
    order.shipping_method = Some("standard".into());
    create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();
}

#[laravel::test(app = support::address::create)]
async fn the_address_is_named_and_coded_by_the_address_rules_of_the_store() {
    ready().await;
    support::address::countries().await;
    support::address::show_fields(&[("country", true), ("city", true), ("ward", true)]).await;
    let shirt = product(ROOT, "CADDR", "5").await;
    let mut order = input(vec![line(&shirt, "1", "10", "0")]);
    let missing = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap_err();
    assert!(missing.iter().any(|p| p.field == "city"), "{missing:?}");

    for (field, value) in [
        ("city", "Thành phố Hà Nội"),
        ("city_code", "01"),
        ("ward", "Phường Ba Đình"),
        ("ward_code", "00004"),
    ] {
        order.contact.insert(field.into(), value.into());
    }
    let id = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap().id;

    let (city, ward, meta): (Option<String>, Option<String>, Option<String>) =
        db::query!("SELECT city, ward, address_meta FROM gp247_shop_order WHERE id = {id}")
            .select_as()
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
    assert_eq!(city.as_deref(), Some("Thành phố Hà Nội"));
    assert_eq!(ward.as_deref(), Some("Phường Ba Đình"));
    let meta = meta.expect("codes are kept");
    assert!(meta.contains("00004"), "{meta}");
}

#[laravel::test(app = support::create)]
async fn a_form_posted_twice_creates_one_order() {
    ready().await;
    let shirt = product(ROOT, "CTWICE", "5").await;
    let mut order = input(vec![line(&shirt, "2", "10", "0")]);
    order.received = d("5");
    order.token = Some("token-1".into());

    let first = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();
    let again = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();

    assert_eq!(again.id, first.id);
    assert_eq!(stock(&shirt).await.0, d("3"), "the stock is taken once");
    assert_eq!(history(&first.id).await.len(), 2, "the money is recorded once");
    order.token = Some("token-2".into());
    let other = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();
    assert_ne!(other.id, first.id);
}

#[laravel::test(app = support::create)]
async fn orders_naming_the_same_products_in_opposite_order_do_not_block_each_other() {
    ready().await;
    let shirt = product(ROOT, "CDEADA", "100").await;
    let hat = product(ROOT, "CDEADB", "100").await;
    let owner = admin_context(ROOT);
    let one = input(vec![line(&shirt, "1", "10", "0"), line(&hat, "1", "10", "0")]);
    let two = input(vec![line(&hat, "1", "10", "0"), line(&shirt, "1", "10", "0")]);

    for _ in 0..8 {
        let (a, b) = laravel::task::join!(create_order(&owner, &one), create_order(&owner, &two));
        a.unwrap().unwrap();
        b.unwrap().unwrap();
    }

    assert_eq!((stock(&shirt).await.0, stock(&hat).await.0), (d("84"), d("84")));
}

#[laravel::test(app = support::create)]
async fn figures_and_texts_no_column_holds_are_refused_not_failed() {
    ready().await;
    let shirt = product(ROOT, "CBIG", "5").await;
    let mut order = input(vec![line(&shirt, "1", "10", "0")]);
    order.contact.insert("postcode".into(), "1".repeat(300));
    order.contact.insert("address3".into(), "x".repeat(300));
    order.currency = "VND".into();
    order.exchange_rate = d("2");
    let refused = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap_err();
    let fields: Vec<&str> = refused.iter().map(|p| p.field.as_str()).collect();
    for field in ["postcode", "address3", "exchange_rate"] {
        assert!(fields.contains(&field), "{field} in {fields:?}");
    }

    let tiny = NewOrder {
        exchange_rate: d("0.0000001"),
        ..input(vec![line(&shirt, "1", "10", "0")])
    };
    let refused = create_order(&admin_context(ROOT), &tiny).await.unwrap().unwrap_err();
    assert_eq!(refused[0].field, "exchange_rate");

    let huge = input(vec![line(&shirt, "100000", "100000000", "0")]);
    let refused = create_order(&admin_context(ROOT), &huge).await.unwrap().unwrap_err();
    assert_eq!(refused[0].field, "lines.0.price");
    let sum = input(vec![
        line(&shirt, "1", "300000000000", "0"),
        line(&shirt, "1", "300000000000", "0"),
    ]);
    let refused = create_order(&admin_context(ROOT), &sum).await.unwrap().unwrap_err();
    assert_eq!(refused[0].reason, Reason::Key("admin.order.amount_too_large"));
}

#[laravel::test(app = support::create)]
async fn a_customer_deleted_while_ordering_never_leaves_an_order_without_its_customer() {
    ready().await;
    let shirt = product(ROOT, "CCUST", "100").await;
    let owner = admin_context(ROOT);
    for n in 0..8 {
        let id = format!("CUS-RACE{n}");
        db::query!("INSERT INTO gp247_shop_customer (id, first_name, store_id, status) VALUES ({id}, 'Rae', '1', 1)")
            .insert()
            .await
            .unwrap();
        let mut order = input(vec![line(&shirt, "1", "10", "0")]);
        order.customer_id = Some(id.clone());
        let ids = [id.clone()];

        let (created, deleted) = laravel::task::join!(create_order(&owner, &order), delete_customers(&ids, &None));

        let (created, deleted) = (created.unwrap(), deleted.unwrap());
        assert_ne!(created.is_ok(), deleted.is_ok(), "one of the two is refused");
        if let Err(problems) = created {
            assert_eq!(problems[0].field, "customer_id");
        }
    }
    let orphans: i64 = db::query!(
        "SELECT count(*) FROM gp247_shop_order o WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_customer c WHERE c.id = o.customer_id)"
    )
    .scalar()
    .await
    .unwrap()
    .unwrap();
    assert_eq!(orphans, 0);
}

/// An order in a currency without decimals has none anywhere, and its figures add up: the same rounding as the
/// storefront, so an order costs the same whoever makes it.
#[laravel::test(app = support::create)]
async fn an_order_in_a_currency_without_decimals_has_none_anywhere() {
    ready().await;
    let shirt = product(ROOT, "CDONG", "50").await;
    let mut order = input(vec![line(&shirt, "3", "28851", "8")]);
    order.currency = "VND".into();
    order.exchange_rate = d("1");
    order.shipping = d("70370");
    let created = create_order(&admin_context(ROOT), &order).await.unwrap().unwrap();
    let id = created.id.as_str();
    let (subtotal, discount, tax, total, _, _) = figures(id).await;
    assert_eq!(
        (subtotal.clone(), tax.clone()),
        (d("86553"), d("6924")),
        "8 % is 6924.24"
    );
    assert_eq!(subtotal - &discount + &tax + &d("70370"), total);
    let rows: Vec<Decimal> = db::query!("SELECT value FROM gp247_shop_order_total WHERE order_id = {id}")
        .select_as()
        .await
        .unwrap();
    assert!(rows.iter().all(|value| value.round(0) == *value), "{rows:?}");
}
