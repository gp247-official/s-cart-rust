//! Feature-Test: the shop's tab of the configuration hub — seven sub-tabs, catalog settings shared by every store
//! and hidden outside the root store, customer and order settings as a shared base each store may override, and
//! seeded defaults that never overwrite what the owner chose.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-shop-config-into-hub
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-story US-SADM-product-tag-config
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

mod support;

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::compat_foundation::application::stock::sale_settings;
use gp247_shop::shop_admin::application::gates::product_gates;
use gp247_shop::shop_admin::application::settings::effective;
use gp247_shop::shop_admin::application::shop_config::{Choices, spec};
use gp247_shop::shop_admin::domain::field_gates::GatedField;
use gp247_shop::shop_admin::domain::shop_settings::SettingsTab;
use gp247_shop::shop_admin::infrastructure::seed::seed_shop_admin;
use gp247_shop::storefront::application::settings::storefront_settings;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{assert_shop_page, create, owner};

const SHOP_CONFIG: &str = "/gp247_admin/shop_config";
const OTHER_STORE: &str = "STO-01JZB8C0000000000000000002";

/// Stored value of `key` in `store`, if a row exists.
async fn stored(key: &str, store: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = {store}")
        .scalar::<String>()
        .await
        .expect("read setting")
}

/// Submitted values from pairs.
fn submit(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// The shop's tab sits in the hub after the core tabs and opens on the catalog settings for the root store.
#[laravel::test(app = create)]
async fn the_shop_settings_are_a_tab_of_the_configuration_hub(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(SHOP_CONFIG)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::config/ShopConfig");
    page.equals("active", "shop")
        .equals("activeSub", "product")
        .has_count("subTabs", 7)
        .equals("subTabs.1.key", "customer")
        .equals("form.sections.0.id", "product_basic")
        .equals("form.sections.1.id", "product_fields");
    let tabs = page.page().props["tabs"].as_array().expect("hub tabs").clone();
    let keys: Vec<&str> = tabs.iter().filter_map(|tab| tab["key"].as_str()).collect();
    let shop = keys.iter().position(|key| *key == "shop").expect("shop tab in the hub");
    assert!(shop > keys.iter().position(|key| *key == "custom").expect("custom tab"));

    let customer = app
        .get(format!("{SHOP_CONFIG}?tab=customer"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    customer
        .equals("activeSub", "customer")
        .equals("form.sections.1.fields.0.key", "customer_lastname")
        .equals("form.sections.1.fields.1.key", "customer_lastname_required");
}

/// Catalog switches are saved into the shared row and the product form follows them at once.
#[laravel::test(app = create)]
async fn the_root_store_switches_product_fields_for_every_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{SHOP_CONFIG}/product"))
        .acting_as(&owner)
        .json(json!({ "values": { "product_tags": "0", "product_qty_decimal": "1", "product_tax": "auto" } }))
        .await
        .assert_redirect();
    assert_eq!(stored("product_tags", "0").await.as_deref(), Some("0"));
    assert_eq!(stored("product_qty_decimal", "0").await.as_deref(), Some("1"));
    assert_eq!(stored("product_tags", "1").await, None, "never in the store's own row");
    let gates = product_gates(&StoreId::root()).await.expect("gates");
    assert!(
        !gates.enabled(GatedField::Tags),
        "the product form reads the switch just saved"
    );
    assert!(gates.decimal_quantities());
    let storefront = storefront_settings(&StoreId::root())
        .await
        .expect("storefront settings");
    assert!(
        !storefront.tags && storefront.decimal_quantities,
        "the storefront of a store without its own row follows the shared switch"
    );
    app.post(format!("{SHOP_CONFIG}/order"))
        .acting_as(&owner)
        .json(json!({ "values": { "product_buy_out_of_stock": "0", "product_preorder": "0" } }))
        .await
        .assert_redirect();
    let sale = sale_settings(&StoreId::root()).await.expect("sale settings");
    assert!(
        !sale.sell_out_of_stock && !sale.preorder,
        "and so do the stock rules of an order"
    );

    app.post(format!("{SHOP_CONFIG}/product"))
        .acting_as(&owner)
        .json(json!({ "values": { "product_tax": "999999" } }))
        .await
        .assert_invalid(&["values.product_tax"]);
    app.post(format!("{SHOP_CONFIG}/shipping"))
        .acting_as(&owner)
        .json(json!({ "values": {} }))
        .await
        .assert_not_found();
}

/// Customer and order settings are a shared base: the root store edits it, another store overrides only what it
/// changes and never sees the catalog tab.
#[laravel::test(app = create)]
async fn a_store_overrides_customer_settings_without_touching_the_shared_base(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{SHOP_CONFIG}/customer"))
        .acting_as(&owner)
        .json(json!({ "values": { "customer_phone": "1", "customer_phone_required": "1", "customer_address1": "0" } }))
        .await
        .assert_redirect();
    assert_eq!(stored("customer_phone", "0").await.as_deref(), Some("1"));
    assert_eq!(
        stored("customer_address1", "0").await.as_deref(),
        Some("1"),
        "the first address line stays on"
    );

    let other = AdminStore::of_many(StoreId::parse(OTHER_STORE).expect("store"));
    assert!(!SettingsTab::visible(other.is_root()).contains(&SettingsTab::Product));
    let form = spec(SettingsTab::Customer, &Choices::default());
    save(
        &form,
        &other,
        &submit(&[("customer_phone", "1"), ("customer_company", "1")]),
        &[],
    )
    .await
    .expect("save")
    .expect("accepted");
    assert_eq!(
        stored("customer_phone", OTHER_STORE).await,
        None,
        "unchanged values stay inherited"
    );
    assert_eq!(stored("customer_company", OTHER_STORE).await.as_deref(), Some("1"));
    assert_eq!(
        stored("customer_company", "0").await.as_deref(),
        Some("0"),
        "the base is untouched"
    );

    let in_force = effective(other.store()).await.expect("effective");
    assert_eq!(in_force.get("customer_company").map(String::as_str), Some("1"));
    assert_eq!(in_force.get("customer_phone_required").map(String::as_str), Some("1"));
    let shown = view(&form, &other).await.expect("view");
    let phone = shown.sections[1]
        .fields
        .iter()
        .find(|field| field.key == "customer_phone")
        .expect("phone row");
    assert!(phone.inherited);
}

/// List sizes are whole numbers within bounds, the captcha pages a list of known forms, saved in the store's rows.
#[laravel::test(app = create)]
async fn limits_and_captcha_pages_are_checked_and_saved_for_the_store(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(format!("{SHOP_CONFIG}/limit"))
        .acting_as(&owner)
        .json(json!({ "values": { "product_list": "0", "product_top": "many" } }))
        .await
        .assert_invalid(&["values.product_list", "values.product_top"]);
    app.post(format!("{SHOP_CONFIG}/limit"))
        .acting_as(&owner)
        .json(json!({ "values": { "product_list": "48" } }))
        .await
        .assert_redirect();
    assert_eq!(stored("product_list", "1").await.as_deref(), Some("48"));

    app.post(format!("{SHOP_CONFIG}/captcha"))
        .acting_as(&owner)
        .json(json!({ "values": { "captcha_mode": "1", "captcha_page": "[\"checkout\",\"register\"]" } }))
        .await
        .assert_redirect();
    assert_eq!(
        stored("captcha_page", "1").await.as_deref(),
        Some(r#"["register","checkout"]"#)
    );
    app.post(format!("{SHOP_CONFIG}/captcha"))
        .acting_as(&owner)
        .json(json!({ "values": { "captcha_page": "[\"admin\"]" } }))
        .await
        .assert_invalid(&["values.captcha_page"]);
}

/// Seeding adds the missing settings with S-Cart's defaults and never overwrites a value the owner chose.
#[laravel::test(app = create)]
async fn seeding_adds_missing_settings_and_keeps_the_owners_choices(_app: Application) {
    assert_test_database().await;
    seed_shop_admin().await.expect("first seed");
    assert_eq!(stored("customer_email", "0").await.as_deref(), Some("1"));
    assert_eq!(stored("customer_address1_required", "0").await.as_deref(), Some("1"));
    assert_eq!(stored("customer_city", "0").await.as_deref(), Some("0"));
    assert_eq!(stored("customer_ward", "0").await.as_deref(), Some("0"));
    assert_eq!(stored("shop_allow_guest", "0").await.as_deref(), Some("1"));
    assert_eq!(stored("product_list", "1").await.as_deref(), Some("20"));
    assert_eq!(stored("captcha_page", "1").await.as_deref(), Some("[]"));

    db::query!("UPDATE gp247_admin_config SET value = '0' WHERE key = 'customer_email' AND store_id = '0'")
        .update()
        .await
        .expect("owner's choice");
    let again = seed_shop_admin().await.expect("second seed");
    assert_eq!(again.config, 0, "nothing left to add");
    assert_eq!(stored("customer_email", "0").await.as_deref(), Some("0"));
}
