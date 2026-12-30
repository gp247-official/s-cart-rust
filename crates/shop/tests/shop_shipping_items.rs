//! Feature-Test: every carrier receives the same shipping profile of a product — weight in grams and size in
//! centimetres already converted, digital goods left out of the parcel and of the declared value, a bundle weighed
//! from its parts, barcode, brand, category and the chosen options readable.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-story US-shop-shipping-checkout-rates
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

mod support;

use std::collections::BTreeMap;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shipping::Money;
use gp247_shop::shop_shipping::application::items::{ProductLine, from_product};
use gp247_shop::shop_shipping::application::rate_request::from_checkout;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::catalog::{ROOT, attribute_group, brand, category, product};
use support::shipping::{create, set_config, shipping_on};

fn line(product_id: &str, qty: u32, options: &str) -> ProductLine {
    ProductLine {
        product_id: product_id.into(),
        qty: Decimal::from(qty),
        options: options.into(),
        unit_value: Money::parse("150000", "VND"),
        name: String::new(),
    }
}

/// A product of `sku` with physical facts.
async fn physical(sku: &str, weight: &str, class: &str, product_type: &str) -> String {
    let id = product(ROOT, sku, 0).await;
    let weight: Decimal = weight.parse().expect("weight");
    db::query!(
        "UPDATE gp247_shop_product SET weight = {weight}, weight_class = {class}, length = 120, width = 4, height = 0.2, length_class = 'mm', product_type = {product_type}, ean = ' ', upc = '012345678905', mpn = 'MPN-1', image = 'data/product/a.jpg' WHERE id = {id}"
    )
    .update()
    .await
    .expect("update product");
    db::query!("INSERT INTO gp247_shop_product_description (product_id, lang, name) VALUES ({id}, 'vi', 'Áo thun')")
        .insert()
        .await
        .expect("insert name");
    id
}

#[laravel::test(app = create)]
async fn a_line_reaches_carriers_with_converted_units_and_identification(_app: Application) {
    assert_test_database().await;
    let id = physical("SHIP-A", "1.5", "kg", "physical").await;
    let brand_id = brand(ROOT, "acme").await;
    db::query!("UPDATE gp247_shop_product SET brand_id = {brand_id} WHERE id = {id}")
        .update()
        .await
        .expect("brand");
    let category_id = category(ROOT, "shirts").await;
    db::query!("INSERT INTO gp247_shop_product_category (product_id, category_id) VALUES ({id}, {category_id})")
        .insert()
        .await
        .expect("category");
    let color = attribute_group(ROOT, "Màu").await;
    let options = format!(r#"{{"{color}":"Xanh__0"}}"#);

    let item = from_product(&line(&id, 2, &options), "vi", 500)
        .await
        .expect("profile")
        .expect("shipped");
    assert_eq!(
        (item.weight_grams, item.length_cm, item.width_cm, item.height_cm),
        (1500, 12, 1, 1)
    );
    assert_eq!(item.name, "Áo thun");
    assert_eq!(item.barcode, "012345678905", "EAN is blank, UPC is next");
    assert_eq!((item.brand.as_str(), item.category.as_str()), ("acme", "shirts vi"));
    assert_eq!(item.variant, "Màu: Xanh");
    assert_eq!(item.image_url, "/data/product/a.jpg");
}

#[laravel::test(app = create)]
async fn digital_goods_stay_out_of_the_parcel_and_the_declared_value(_app: Application) {
    assert_test_database().await;
    shipping_on().await;
    let shirt = physical("SHIP-B", "300", "g", "physical").await;
    let ebook = physical("SHIP-C", "0", "g", "download").await;
    let address = BTreeMap::from([
        ("city".to_string(), "Hà Nội".to_string()),
        ("country".to_string(), "vn".to_string()),
    ]);
    let request = from_checkout(
        &StoreId::root(),
        &address,
        &[line(&shirt, 2, ""), line(&ebook, 1, "")],
        "CashPayment",
        "vi",
    )
    .await
    .expect("request");
    assert_eq!(request.items.len(), 1);
    assert_eq!(request.declared_value, Money::parse("300000", "VND"));
    assert_eq!(
        request.cod_amount,
        Some(Money::parse("300000", "VND")),
        "cash on delivery collects the goods value"
    );
    assert_eq!(request.origin.province, "TP. Hồ Chí Minh");
    assert_eq!(request.destination.country, "VN");
}

#[laravel::test(app = create)]
async fn a_bundle_without_weight_is_weighed_from_its_parts(_app: Application) {
    assert_test_database().await;
    set_config("0", "shipping_default_weight", "250").await;
    let part = physical("SHIP-D", "200", "g", "physical").await;
    let light = physical("SHIP-E", "0", "g", "physical").await;
    let bundle = product(ROOT, "SHIP-BUNDLE", 1).await;
    for (child, qty) in [(part, 2), (light, 1)] {
        let qty = Decimal::from(qty);
        db::query!(
            "INSERT INTO gp247_shop_product_build (build_id, product_id, quantity) VALUES ({bundle}, {child}, {qty})"
        )
        .insert()
        .await
        .expect("part");
    }
    let item = from_product(&line(&bundle, 1, ""), "vi", 250)
        .await
        .expect("profile")
        .expect("shipped");
    assert_eq!(
        item.weight_grams,
        200 * 2 + 250,
        "a part without weight counts the store default"
    );
    assert!(
        from_product(&line("PRD-NONE", 1, ""), "vi", 250)
            .await
            .expect("profile")
            .is_none()
    );
}
