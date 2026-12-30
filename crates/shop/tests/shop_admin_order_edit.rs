//! Feature-Test: changing an order that is not finalized — header fields write one history line each, a fee row
//! recomputes the money and a discount above the goods is refused, a line added or changed moves the stock by the
//! difference and a removed line gives it back; a finalized order refuses every change.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-finalized-lock
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-SADM-order-discount-pre-tax
// @aidlc-story US-SADM-order-item-attribute-select
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

mod support;

use std::collections::BTreeMap;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::order::create::{NewLine, NewOrder, Reason, create_order};
use gp247_shop::shop_admin::application::order::edit::{
    LineInput, LineTax, remove_line, save_line, set_fee, update_header,
};
use gp247_shop::shop_admin::domain::order::OrderRule;
use gp247_shop::shop_admin::domain::order::status::{DONE, NEW};
use laravel::db;
use laravel::numeric::Decimal;
use support::order::{ROOT, admin_context, history, product, statuses, stock};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

async fn new_order(product: &str, status: i32) -> String {
    statuses().await;
    support::payment::currencies().await;
    let input = NewOrder {
        contact: BTreeMap::from([
            ("first_name".to_string(), "Ann".to_string()),
            ("country".to_string(), "VN".to_string()),
            ("address1".to_string(), "1 St".to_string()),
        ]),
        status,
        currency: "USD".into(),
        exchange_rate: d("1"),
        lines: vec![NewLine {
            product_id: product.into(),
            qty: d("2"),
            price: d("50"),
            tax_rate: d("10"),
            name: None,
            options: BTreeMap::new(),
        }],
        ..NewOrder::default()
    };
    create_order(&admin_context(ROOT), &input).await.unwrap().unwrap().id
}

async fn total(id: &str) -> (Decimal, Decimal, Decimal) {
    db::query!("SELECT subtotal, discount, total FROM gp247_shop_order WHERE id = {id}")
        .select_as::<(Decimal, Decimal, Decimal)>()
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

#[laravel::test(app = support::create)]
async fn header_fields_and_fee_rows_change_with_one_history_line_each() {
    assert_test_database().await;
    let shirt = product(ROOT, "EHEAD", "9").await;
    let id = new_order(&shirt, NEW).await;
    let owner = admin_context(ROOT);

    let values = BTreeMap::from([
        ("phone".to_string(), "0900".to_string()),
        ("first_name".to_string(), "Ann".to_string()),
    ]);
    assert_eq!(update_header(&owner, &id, &values).await.unwrap(), Ok(Ok(1)));
    let blank = BTreeMap::from([("first_name".to_string(), " ".to_string())]);
    assert!(update_header(&owner, &id, &blank).await.unwrap().unwrap().is_err());

    assert_eq!(set_fee(&owner, &id, "discount", &d("10")).await.unwrap(), Ok(Ok(true)));
    assert_eq!(total(&id).await, (d("100"), d("10"), d("99")));
    let over = set_fee(&owner, &id, "discount", &d("100.01"))
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(over[0].reason, Reason::Key("admin.order.discount_over_subtotal"));
    assert!(set_fee(&owner, &id, "total", &d("1")).await.unwrap().unwrap().is_err());
    assert_eq!(
        history(&id).await[1..].to_vec(),
        vec![
            "Change <b>phone</b> from '' to '0900'",
            "Change <b>discount</b> from '0' to '10'"
        ]
    );
}

#[laravel::test(app = support::create)]
async fn lines_move_the_stock_by_the_difference_and_give_it_back_when_removed() {
    assert_test_database().await;
    let shirt = product(ROOT, "ELINE", "9").await;
    let hat = product(ROOT, "EHAT", "9").await;
    let id = new_order(&shirt, NEW).await;
    let owner = admin_context(ROOT);
    let detail: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();

    let change = LineInput {
        product_id: String::new(),
        qty: d("5"),
        price: d("50"),
        tax: LineTax::Keep,
        name: None,
        options: BTreeMap::new(),
    };
    save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(stock(&shirt).await.0, d("4"));
    let fewer = LineInput {
        qty: d("1"),
        ..change.clone()
    };
    save_line(&owner, &id, Some(&detail), &fewer)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(stock(&shirt).await.0, d("8"));

    let add = LineInput {
        product_id: hat.clone(),
        qty: d("3"),
        price: d("10"),
        tax: LineTax::Amount(d("3")),
        name: None,
        options: BTreeMap::new(),
    };
    let added = save_line(&owner, &id, None, &add).await.unwrap().unwrap().unwrap();
    assert_eq!(stock(&hat).await.0, d("6"));
    assert_eq!(total(&id).await.0, d("80"));
    remove_line(&owner, &id, &added).await.unwrap().unwrap().unwrap();
    assert_eq!(stock(&hat).await.0, d("9"));
    let lines = history(&id).await;
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(&format!("Edit product #{detail}: qty 2→5")))
    );
    assert!(
        lines
            .iter()
            .any(|l| l == &format!("Remove item pID#{hat} (qty 3 @ 10)"))
    );
    let bad = LineInput { qty: d("0"), ..change };
    assert!(
        save_line(&owner, &id, Some(&detail), &bad)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
}

#[laravel::test(app = support::create)]
async fn a_finalized_order_refuses_every_change() {
    assert_test_database().await;
    let shirt = product(ROOT, "ELOCK", "9").await;
    let id = new_order(&shirt, DONE).await;
    let owner = admin_context(ROOT);
    let detail: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();

    let header = BTreeMap::from([("phone".to_string(), "1".to_string())]);
    assert_eq!(
        update_header(&owner, &id, &header).await.unwrap(),
        Err(OrderRule::Locked)
    );
    assert_eq!(
        set_fee(&owner, &id, "shipping", &d("1")).await.unwrap(),
        Err(OrderRule::Locked)
    );
    assert_eq!(remove_line(&owner, &id, &detail).await.unwrap(), Err(OrderRule::Locked));
    assert_eq!(stock(&shirt).await.0, d("7"));
}

#[laravel::test(app = support::create)]
async fn the_tax_of_a_line_follows_its_rate_until_an_amount_is_typed() {
    assert_test_database().await;
    let shirt = product(ROOT, "ETAX", "9").await;
    let hat = product(ROOT, "ETAX2", "9").await;
    let id = new_order(&shirt, NEW).await;
    let owner = admin_context(ROOT);
    let detail: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    let tax = async |line: &str| -> Decimal {
        db::query!("SELECT tax FROM gp247_shop_order_detail WHERE id = {line}")
            .scalar()
            .await
            .unwrap()
            .unwrap()
    };
    let mut change = LineInput {
        product_id: String::new(),
        qty: d("4"),
        price: d("50"),
        tax: LineTax::Keep,
        name: None,
        options: BTreeMap::new(),
    };

    save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(tax(&detail).await, d("20"), "10% of 200");
    change.tax = LineTax::Amount(d("5"));
    save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(tax(&detail).await, d("5"));
    (change.qty, change.price, change.tax) = (d("1"), d("1000000"), LineTax::Amount(d("33333")));
    save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(tax(&detail).await, d("33333"), "the amount typed, not one near it");

    let add = LineInput {
        product_id: hat,
        qty: d("1"),
        price: d("30"),
        tax: LineTax::Rate(d("10")),
        name: None,
        options: BTreeMap::new(),
    };
    let added = save_line(&owner, &id, None, &add).await.unwrap().unwrap().unwrap();
    assert_eq!(tax(&added).await, d("3"));
    for bad in [LineTax::Amount(d("-1")), LineTax::Rate(d("-1"))] {
        let refused = LineInput {
            tax: bad,
            ..add.clone()
        };
        assert!(save_line(&owner, &id, None, &refused).await.unwrap().unwrap().is_err());
    }
}

#[laravel::test(app = support::address::create)]
async fn changing_the_address_names_it_again_and_leaving_it_alone_keeps_an_old_one() {
    assert_test_database().await;
    support::address::countries().await;
    support::address::show_fields(&[("country", true), ("city", true), ("ward", true), ("phone", false)]).await;
    statuses().await;
    let shirt = product(ROOT, "EADDR", "9").await;
    let id = support::order::order(ROOT, "OD-EADDR", NEW, &[(&shirt, "1", "10")]).await;
    db::query!("UPDATE gp247_shop_order SET country = 'VN', city = 'Old town', ward = 'Gone', address1 = '1 St' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    let owner = admin_context(ROOT);
    let stored = async || -> (Option<String>, Option<String>, Option<String>) {
        db::query!("SELECT city, ward, address_meta FROM gp247_shop_order WHERE id = {id}")
            .select_as()
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap()
    };
    let values = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    };

    let untouched = values(&[
        ("phone", "0900"),
        ("country", "VN"),
        ("city", "Old town"),
        ("ward", "Gone"),
    ]);
    assert_eq!(update_header(&owner, &id, &untouched).await.unwrap(), Ok(Ok(1)));
    assert_eq!(stored().await, (Some("Old town".into()), Some("Gone".into()), None));

    let moved = values(&[
        ("city", "Thành phố Hồ Chí Minh"),
        ("city_code", "79"),
        ("ward", "Phường Sài Gòn"),
        ("ward_code", "26734"),
    ]);
    assert_eq!(update_header(&owner, &id, &moved).await.unwrap(), Ok(Ok(2)));
    let (city, _, meta) = stored().await;
    assert_eq!(city.as_deref(), Some("Thành phố Hồ Chí Minh"));
    assert!(meta.is_some_and(|m| m.contains("26734")));

    // The form posts the codes it was given with every save: nothing is named again, the codes stay.
    let (_, _, coded) = stored().await;
    let comment = values(&[
        ("comment", "Call first"),
        ("city", "Thành phố Hồ Chí Minh"),
        ("city_code", "79"),
        ("ward", "Phường Sài Gòn"),
        ("ward_code", "26734"),
    ]);
    assert_eq!(update_header(&owner, &id, &comment).await.unwrap(), Ok(Ok(1)));
    assert_eq!(stored().await.2, coded);

    let wrong = values(&[("ward", "Phường Ba Đình"), ("ward_code", "00004")]);
    let refused = update_header(&owner, &id, &wrong).await.unwrap().unwrap().unwrap_err();
    assert_eq!(refused[0].field, "ward", "a ward of another city");
    let no_phone = values(&[("phone", "")]);
    assert!(
        update_header(&owner, &id, &no_phone).await.unwrap().unwrap().is_err(),
        "shown fields stay filled"
    );
}

#[laravel::test(app = support::create)]
async fn the_options_of_a_stored_line_change_and_a_line_without_them_is_completed_first() {
    assert_test_database().await;
    let shirt = product(ROOT, "EOPT", "9").await;
    let id = new_order(&shirt, NEW).await;
    let owner = admin_context(ROOT);
    let detail: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    let group = support::catalog::attribute_group(ROOT, "Size").await;
    for name in ["M", "XL"] {
        db::query!(
            "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, sort, status) VALUES ({name}, {group}::int, {shirt}, 0, 0, 1)"
        )
        .insert()
        .await
        .unwrap();
    }
    let mut change = LineInput {
        product_id: String::new(),
        qty: d("2"),
        price: d("50"),
        tax: LineTax::Keep,
        name: None,
        options: BTreeMap::new(),
    };

    let refused = save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(
        refused[0].field, "options",
        "the product has sizes now, the line has none"
    );
    for name in ["M", "XL"] {
        change.options = BTreeMap::from([(group.clone(), name.to_string())]);
        save_line(&owner, &id, Some(&detail), &change)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    change.options = BTreeMap::new();
    change.qty = d("3");
    save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    let attribute: String = db::query!("SELECT attribute FROM gp247_shop_order_detail WHERE id = {detail}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert!(attribute.contains("XL__"), "kept when none are sent: {attribute}");
    let lines = history(&id).await;
    assert!(lines.iter().any(|l| l.contains("options M→XL")), "{lines:?}");
}

#[laravel::test(app = support::create)]
async fn figures_no_column_holds_are_refused_on_an_edit() {
    assert_test_database().await;
    let shirt = product(ROOT, "EBIG", "9").await;
    let id = new_order(&shirt, NEW).await;
    let owner = admin_context(ROOT);
    let detail: String = db::query!("SELECT id FROM gp247_shop_order_detail WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    let change = LineInput {
        product_id: String::new(),
        qty: d("1"),
        price: d("1"),
        tax: LineTax::Amount(d("1000")),
        name: None,
        options: BTreeMap::new(),
    };
    let refused = save_line(&owner, &id, Some(&detail), &change)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].field, "tax", "a rate of 100000%");

    let big = LineInput {
        product_id: shirt,
        price: d("499999999999"),
        tax: LineTax::Keep,
        ..change
    };
    assert_eq!(
        save_line(&owner, &id, None, &big).await.unwrap(),
        Err(OrderRule::AmountTooLarge),
        "with the line already there"
    );
}
