//! Feature-Test: on a site running several stores, an administrator of one store neither sees, changes nor deletes
//! another store's brands, suppliers, attribute groups or categories, a category's parent must come from its own
//! store, and the root administrator files a new record only under a store that exists.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-store-single-owner
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

mod support;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::attribute_group::{self, AttributeGroupInput};
use gp247_shop::shop_admin::application::brand::{self, BrandInput};
use gp247_shop::shop_admin::application::category::{self, CategoryInput, CategoryText};
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::supplier::{self, SupplierInput};
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use gp247_shop::shop_admin::infrastructure::handlers::common::create_context;
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::{create, owner};

const STORE_A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0A";
const STORE_B: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B";

/// Adds stores A and B (rolled back with the test).
async fn two_stores() {
    for (id, code) in [(STORE_A, "a"), (STORE_B, "b")] {
        db::query!(
            "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status) VALUES ({id}, {code}, {code}, 'en', 'USD', 1)"
        )
        .insert()
        .await
        .expect("insert store");
    }
}

/// Context of an import into `store`.
fn into(store: &str) -> WriteContext {
    WriteContext::import(StoreId::parse(store).unwrap())
}

/// Only-store filter of `store`.
fn only(store: &str) -> Option<StoreId> {
    Some(StoreId::parse(store).unwrap())
}

/// Texts of a category in every default language.
fn texts(name: &str) -> std::collections::BTreeMap<String, CategoryText> {
    ["en", "vi", "ja"]
        .map(|lang| {
            (
                lang.to_string(),
                CategoryText {
                    lang: lang.into(),
                    name: format!("{name} {lang}"),
                    ..CategoryText::default()
                },
            )
        })
        .into()
}

/// A store administrator cannot see, change or delete another store's brands and suppliers.
#[laravel::test(app = create)]
async fn a_store_administrator_never_touches_another_stores_brands_or_suppliers(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    two_stores().await;
    let brand_input = BrandInput {
        name: "B brand".into(),
        image: "/b.png".into(),
        sort: "0".into(),
        ..BrandInput::default()
    };
    let brand_b = brand::save(&into(STORE_B), None, &brand_input).await.unwrap().unwrap();
    let supplier_input = SupplierInput {
        name: "B supplier".into(),
        image: "/b.png".into(),
        sort: "0".into(),
        ..SupplierInput::default()
    };
    let supplier_b = supplier::save(&into(STORE_B), None, &supplier_input)
        .await
        .unwrap()
        .unwrap();

    assert!(brand::find(&brand_b, &only(STORE_A)).await.unwrap().is_none());
    let refused = brand::save(
        &into(STORE_A),
        Some(&brand_b),
        &BrandInput {
            name: "Taken over".into(),
            ..brand_input.clone()
        },
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(
        (refused[0].field.as_str(), &refused[0].rule),
        ("store_id", &CatalogRule::Unknown)
    );
    assert_eq!(
        brand::delete(std::slice::from_ref(&brand_b), &only(STORE_A))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        brand::find(&brand_b, &only(STORE_B)).await.unwrap().unwrap().name,
        "B brand"
    );

    assert!(supplier::find(&supplier_b, &only(STORE_A)).await.unwrap().is_none());
    assert!(
        supplier::save(&into(STORE_A), Some(&supplier_b), &supplier_input)
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(
        supplier::delete(std::slice::from_ref(&supplier_b), &only(STORE_A))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        supplier::delete(std::slice::from_ref(&supplier_b), &only(STORE_B))
            .await
            .unwrap(),
        1
    );
}

/// A store administrator cannot change or delete another store's attribute groups or categories, and a category's
/// parent must belong to the category's store.
#[laravel::test(app = create)]
async fn categories_and_attribute_groups_stay_inside_their_store(_app: Application) {
    assert_test_database().await;
    let _ = owner().await;
    two_stores().await;
    let group = AttributeGroupInput {
        name: "Size".into(),
        kind: "select".into(),
    };
    let group_b = attribute_group::save(&into(STORE_B), None, &group)
        .await
        .unwrap()
        .unwrap();
    assert!(
        attribute_group::save(&into(STORE_A), Some(&group_b), &group)
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(
        attribute_group::delete(std::slice::from_ref(&group_b), &only(STORE_A))
            .await
            .unwrap(),
        0
    );

    let input = |name: &str, parent: &str| CategoryInput {
        parent: parent.into(),
        sort: "0".into(),
        status: "1".into(),
        descriptions: texts(name),
        ..CategoryInput::default()
    };
    let category_b = category::save(&into(STORE_B), None, &input("Shoes", ""))
        .await
        .unwrap()
        .unwrap();
    let refused = category::save(&into(STORE_A), None, &input("Boots", &category_b))
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused[0].field.as_str(), &refused[0].rule),
        ("parent", &CatalogRule::Unknown)
    );
    assert!(
        category::save(&into(STORE_A), Some(&category_b), &input("Taken", ""))
            .await
            .unwrap()
            .is_err()
    );
    assert_eq!(
        category::delete(std::slice::from_ref(&category_b), &only(STORE_A))
            .await
            .unwrap(),
        0
    );
    assert!(
        category::save(&into(STORE_B), None, &input("Sneakers", &category_b))
            .await
            .unwrap()
            .is_ok()
    );
}

/// The root administrator of a multi-store site must choose an existing store for a new record.
#[laravel::test(app = create)]
async fn the_root_administrator_files_a_new_record_under_an_existing_store_only(_app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_stores().await;
    let labels = translator().await.unwrap();
    let root = AdminStore::of_many(StoreId::root());

    let chosen = create_context(&owner, &root, Some(STORE_B), &labels).await.unwrap();
    assert_eq!(chosen.store.as_str(), STORE_B);
    assert!(create_context(&owner, &root, None, &labels).await.is_err());
    assert!(
        create_context(&owner, &root, Some("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0Z"), &labels)
            .await
            .is_err()
    );
    let store_admin = AdminStore::of_many(StoreId::parse(STORE_A).unwrap());
    let forced = create_context(&owner, &store_admin, Some(STORE_B), &labels)
        .await
        .unwrap();
    assert_eq!(
        forced.store.as_str(),
        STORE_A,
        "a store administrator always writes to its own store"
    );
}
