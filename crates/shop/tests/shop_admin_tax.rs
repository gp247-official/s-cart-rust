//! Feature-Test: the Tax screen — a rate with up to four decimals, bounded and never negative, owned by one store,
//! and a tax products or the shop's default tax still use cannot be deleted.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-customers-config-php-deviations

mod support;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::context::WriteContext;
use gp247_shop::shop_admin::application::tax;
use gp247_shop::shop_admin::domain::problems::CatalogRule;
use gp247_shop::shop_admin::domain::tax_rules::TaxInput;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const TAXES: &str = "/gp247_admin/tax";
const OTHER_STORE: &str = "STO-01JZB8C0000000000000000002";

/// `(id, value, store_id)` of the tax named `name`.
async fn stored(name: &str) -> Option<(i32, Decimal, String)> {
    db::query!("SELECT id, value, store_id FROM gp247_shop_tax WHERE name = {name}")
        .select_one_as()
        .await
        .expect("read tax")
}

/// A rate such as 8.375 % is kept exactly, and the tax opens on the list.
#[laravel::test(app = create)]
async fn an_administrator_adds_a_tax_with_a_fractional_rate(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAXES)
        .acting_as(&owner)
        .json(json!({ "name": "Sales tax", "value": "8.375" }))
        .await
        .assert_redirect();
    let (id, value, store) = stored("Sales tax").await.expect("tax saved");
    assert_eq!(value, "8.375".parse::<Decimal>().expect("decimal"));
    assert_eq!(store, "1");

    let page = app
        .get(format!("{TAXES}?edit={id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::setting/Taxes");
    page.has_count("rows.data", 1).equals("editing.name", "Sales tax");

    app.post(format!("{TAXES}/{id}"))
        .acting_as(&owner)
        .json(json!({ "name": "Sales tax", "value": "9" }))
        .await
        .assert_redirect();
    assert_eq!(stored("Sales tax").await.map(|row| row.1), Some(Decimal::from(9)));
}

/// A negative rate, a rate beyond the column and a missing name are refused.
#[laravel::test(app = create)]
async fn a_rate_out_of_range_and_a_missing_name_are_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAXES)
        .acting_as(&owner)
        .json(json!({ "name": "", "value": "-1" }))
        .await
        .assert_invalid(&["name", "value"]);
    app.post(TAXES)
        .acting_as(&owner)
        .json(json!({ "name": "Huge", "value": "10000" }))
        .await
        .assert_invalid(&["value"]);
    assert!(stored("Huge").await.is_none());
}

/// A tax belongs to one store: another store neither sees nor changes it.
#[laravel::test(app = create)]
async fn a_tax_is_only_seen_and_changed_by_its_store(_app: Application) {
    assert_test_database().await;
    let root = WriteContext::admin(StoreId::root(), "AU-root", true);
    let other = StoreId::parse(OTHER_STORE).expect("store");
    let input = TaxInput {
        name: "VAT".into(),
        value: "10".into(),
    };
    let id = tax::save(&root, None, &input).await.expect("save").expect("accepted");

    assert!(tax::find(id, &Some(other.clone())).await.expect("find").is_none());
    let foreign = WriteContext::admin(other.clone(), "AU-other", false);
    let refused = tax::save(&foreign, Some(id), &input)
        .await
        .expect("save")
        .expect_err("refused");
    assert_eq!(refused[0].field, "store_id");
    assert_eq!(tax::delete(&[id], &Some(other)).await.expect("delete"), Ok(0));
    assert!(stored("VAT").await.is_some());
}

/// A tax products use, or the shop's default tax, cannot be deleted; an unused tax can.
#[laravel::test(app = create)]
async fn a_tax_still_in_use_cannot_be_deleted(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let root = WriteContext::admin(StoreId::root(), "AU-root", true);
    let save = async |name: &str| {
        tax::save(
            &root,
            None,
            &TaxInput {
                name: name.into(),
                value: "5".into(),
            },
        )
        .await
        .expect("save")
        .expect("accepted")
    };
    let (used, default, free) = (save("Used").await, save("Default").await, save("Free").await);
    let (used_key, default_key) = (used.to_string(), default.to_string());
    db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, price, status, tax_id)
         VALUES ('P-TAX-1', 'P-TAX-1', 'p-tax-1', 10, 1, {used_key})"
    )
    .insert()
    .await
    .expect("insert product");
    db::query!("UPDATE gp247_admin_config SET value = {default_key} WHERE key = 'product_tax' AND store_id = '0'")
        .update()
        .await
        .expect("set default tax");

    app.post(format!("{TAXES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [used, free] }))
        .await
        .assert_invalid(&["ids"]);
    assert!(
        stored("Free").await.is_some(),
        "nothing is deleted when one tax is in use"
    );

    let refused = tax::delete(&[default], &None)
        .await
        .expect("delete")
        .expect_err("default tax");
    assert_eq!(
        refused[0].rule,
        CatalogRule::Explained {
            key: "admin.tax.delete_blocked_default",
            count: Some(0)
        }
    );

    app.post(format!("{TAXES}/delete"))
        .acting_as(&owner)
        .json(json!({ "ids": [free] }))
        .await
        .assert_redirect();
    assert!(stored("Free").await.is_none());
}
