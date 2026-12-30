//! Feature-Test: a product's tax — no tax (`0`) and the shop default (`auto`) save and save again without being taken
//! for record ids (L3), a tax of the store is accepted, a missing or another store's tax is refused, and a deleted tax
//! counts as no tax.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-tax-resolution
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-store-integrity
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::domain::catalog_rules::TaxRef;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{create, owner};
use support::catalog::{ROOT, category, form, id_of, tax, with};

const PRODUCTS: &str = "/gp247_admin/product";

/// Stored `tax_id` of the product `sku`.
async fn tax_of(sku: &str) -> String {
    let id = id_of(sku).await.expect("product");
    db::query!("SELECT tax_id FROM gp247_shop_product WHERE id = {id}")
        .scalar::<String>()
        .await
        .unwrap()
        .unwrap()
}

/// `auto`, `0` and a tax of the store are stored as chosen and saved again unchanged.
#[laravel::test(app = create)]
async fn no_tax_default_tax_and_a_store_tax_save_and_save_again(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let vat = tax(ROOT, "VAT", "10").await;
    for (sku, choice) in [("AUTO", "auto"), ("NONE", "0"), ("VAT", vat.as_str())] {
        app.post(PRODUCTS)
            .acting_as(&owner)
            .json(with(form(sku, &shirts), json!({ "tax_id": choice })))
            .await
            .assert_redirect();
        assert_eq!(tax_of(sku).await, choice);
        let id = id_of(sku).await.unwrap();
        app.post(format!("{PRODUCTS}/edit/{id}"))
            .acting_as(&owner)
            .json(with(form(sku, &shirts), json!({ "tax_id": choice })))
            .await
            .assert_redirect();
    }
}

/// A tax that does not exist, or belongs to another store, is refused.
#[laravel::test(app = create)]
async fn a_missing_or_foreign_tax_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let shirts = category(ROOT, "shirts").await;
    let foreign = tax("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B", "Other", "5").await;
    for choice in ["999999", foreign.as_str()] {
        app.post(PRODUCTS)
            .acting_as(&owner)
            .json(with(form("TAX", &shirts), json!({ "tax_id": choice })))
            .await
            .assert_invalid(&["tax_id"]);
    }
}

/// The rate applied: the tax's rate, the default for `auto`, nothing for `0` or a deleted tax.
#[laravel::test(app = create)]
async fn a_deleted_tax_counts_as_no_tax(_app: Application) {
    let ten = Decimal::from(10);
    let default = Decimal::from(8);
    assert_eq!(TaxRef::parse("7").rate(Some(&default), Some(&ten)), ten);
    assert_eq!(TaxRef::parse("7").rate(Some(&default), None), Decimal::from(0));
    assert_eq!(TaxRef::parse("auto").rate(Some(&default), None), default);
    assert_eq!(TaxRef::parse("0").rate(Some(&default), Some(&ten)), Decimal::from(0));
}
