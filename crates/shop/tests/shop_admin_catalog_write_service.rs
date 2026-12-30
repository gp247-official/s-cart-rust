//! Feature-Test: the catalog write service used without the admin screens (an import, the API) — a product is
//! written for an explicit store with the same rules as the screen, refused fields come back by name with nothing
//! written, and a product of another store cannot be changed through it.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-service-layer

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::product::write::save;
use gp247_shop::shop_admin::application::product::{ProductInput, ProductText};
use gp247_shop::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::{create, owner};
use support::catalog::{ROOT, brand, category, id_of};

const OTHER: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B";

/// An imported product named in every default language.
fn imported(sku: &str, category: &str) -> ProductInput {
    let mut input = ProductInput {
        sku: sku.into(),
        categories: vec![category.into()],
        price: "15".into(),
        status: "1".into(),
        ..ProductInput::default()
    };
    for lang in ["en", "vi", "ja"] {
        input.descriptions.insert(
            lang.into(),
            ProductText {
                name: format!("Imported {lang}"),
                ..ProductText::default()
            },
        );
    }
    input
}

/// An import writes a product of its store without any request or session.
#[laravel::test(app = create)]
async fn an_import_writes_a_product_for_an_explicit_store(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let id = save(
        &WriteContext::import(StoreId::root()),
        None,
        &imported("IMP-1", &shirts),
    )
    .await
    .unwrap()
    .expect("written");
    assert_eq!(id_of("IMP-1").await, Some(id));
}

/// Refused fields come back by name and nothing is written; references must come from the product's store.
#[laravel::test(app = create)]
async fn an_import_with_bad_fields_writes_nothing(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let foreign_brand = brand(OTHER, "elsewhere").await;
    let mut input = imported("IMP-2", &shirts);
    input.brand_id = foreign_brand;
    input.price = "-3".into();
    let refused = save(&WriteContext::import(StoreId::root()), None, &input)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].field, "price");
    input.price = "3".into();
    let refused = save(&WriteContext::import(StoreId::root()), None, &input)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused[0].field.as_str(), &refused[0].rule),
        ("brand_id", &CatalogRule::OtherStore)
    );
    assert!(id_of("IMP-2").await.is_none());
}

/// A product of another store cannot be changed through a store's context.
#[laravel::test(app = create)]
async fn a_product_of_another_store_cannot_be_changed(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let other = StoreId::parse(OTHER).unwrap();
    let other_category = category(OTHER, "other-shirts").await;
    let theirs = save(&WriteContext::import(other), None, &imported("THEIRS", &other_category))
        .await
        .unwrap()
        .unwrap();
    let refused = save(
        &WriteContext::import(StoreId::root()),
        Some(&theirs),
        &imported("MINE", &shirts),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(refused[0].rule, CatalogRule::Unknown);
    let sku = db::query!("SELECT sku FROM gp247_shop_product WHERE id = {theirs}")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(sku.as_deref(), Some("THEIRS"));
}

/// A form opened before an order came in never gives the goods of that order back: an untouched stock is left alone, and a
/// changed one is refused with the number of now.
#[laravel::test(app = create)]
async fn an_old_form_does_not_undo_what_was_sold(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let context = WriteContext::import(StoreId::root());
    let mut form = imported("OLD-1", &shirts);
    form.stock = "10".into();
    let id = save(&context, None, &form).await.unwrap().expect("written");
    let stock = async || {
        laravel::db::query!("SELECT stock FROM gp247_shop_product WHERE id = {id}")
            .scalar::<laravel::numeric::Decimal>()
            .await
            .unwrap()
            .unwrap()
            .normalized()
            .to_string()
    };
    laravel::db::query!("UPDATE gp247_shop_product SET stock = 7 WHERE id = {id}")
        .update()
        .await
        .unwrap();

    form.stock_seen = "10.00".into();
    form.price = "16".into();
    save(&context, Some(&id), &form)
        .await
        .unwrap()
        .expect("the price is saved");
    assert_eq!(stock().await, "7");

    form.stock = "12".into();
    let refused = save(&context, Some(&id), &form).await.unwrap().unwrap_err();
    assert_eq!(
        refused,
        [CatalogProblem::new(
            "stock",
            CatalogRule::StockMoved { now: "7".into() }
        )]
    );
    form.stock_seen = "7".into();
    save(&context, Some(&id), &form)
        .await
        .unwrap()
        .expect("the number of now was seen");
    assert_eq!(stock().await, "12");
    form.stock_seen = String::new();
    form.stock = "3".into();
    save(&context, Some(&id), &form)
        .await
        .unwrap()
        .expect("an import means its number");
    assert_eq!(stock().await, "3");
}
