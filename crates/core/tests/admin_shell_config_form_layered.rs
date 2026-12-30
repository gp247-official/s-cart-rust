//! Feature-Test: settings with a GLOBAL base that each store may override. The root store edits the base, a
//! store edits only the keys it really changes, and a checklist is stored as a JSON list.
// @aidlc-unit admin-shell
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

mod support;

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::config_form::{save, view};
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::domain::config_form::{
    ConfigField, ConfigFormSpec, ConfigSection, FieldKind, SelectOption,
};
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;

/// The customer form of a shop: two layered switches and a store-only checklist.
fn spec() -> ConfigFormSpec {
    ConfigFormSpec::new("shop", "admin.shop", "customer_config_attribute")
        .group("gp247_cart")
        .section(
            ConfigSection::new("customer", "admin.customer")
                .field(ConfigField::bool("lt_customer_phone", "p").layered())
                .field(
                    ConfigField::bool("lt_customer_company", "c")
                        .layered()
                        .default_value("1"),
                )
                .field(
                    ConfigField::new(
                        "lt_captcha_page",
                        "cp",
                        FieldKind::Checklist(vec![
                            SelectOption::new("register", "r"),
                            SelectOption::new("checkout", "c"),
                        ]),
                    )
                    .default_value("[]"),
                ),
        )
}

/// Submitted values from pairs.
fn submit(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

/// Stored value of `key` in `store`, if a row exists.
async fn stored(key: &str, store: &str) -> Option<String> {
    db::query!("SELECT value FROM gp247_admin_config WHERE key = {key} AND store_id = {store}")
        .scalar::<String>()
        .await
        .expect("read setting")
}

/// The administrator of another store than the root one.
fn second_store() -> AdminStore {
    AdminStore::of_many(StoreId::parse("STO-01JZB8C0000000000000000002").expect("store id"))
}

/// The root store writes the GLOBAL base of a layered setting, under the form's group.
#[laravel::test(app = support::create)]
async fn the_root_store_edits_the_base_every_store_inherits(_app: Application) {
    assert_test_database().await;
    let saved = save(
        &spec(),
        &AdminStore::root(),
        &submit(&[("lt_customer_phone", "1")]),
        &[],
    )
    .await
    .expect("save")
    .expect("accepted");
    assert!(saved >= 1);
    assert_eq!(stored("lt_customer_phone", "0").await.as_deref(), Some("1"));
    assert_eq!(
        stored("lt_customer_phone", "1").await,
        None,
        "nothing in the root store's own row"
    );
    let group =
        db::query!("SELECT \"group\" FROM gp247_admin_config WHERE key = 'lt_customer_phone' AND store_id = '0'")
            .scalar::<String>()
            .await
            .expect("group");
    assert_eq!(group.as_deref(), Some("gp247_cart"));

    let form = view(&spec(), &second_store()).await.expect("view");
    let phone = &form.sections[0].fields[0];
    assert_eq!(phone.value.as_deref(), Some("1"));
    assert!(phone.inherited, "another store shows the base it inherits");
}

/// Another store keeps inheriting what it did not change, and overrides only what it did.
#[laravel::test(app = support::create)]
async fn a_store_overrides_only_the_settings_it_changes(_app: Application) {
    assert_test_database().await;
    save(
        &spec(),
        &AdminStore::root(),
        &submit(&[("lt_customer_phone", "1")]),
        &[],
    )
    .await
    .expect("save base")
    .expect("accepted");

    save(
        &spec(),
        &second_store(),
        &submit(&[("lt_customer_phone", "1"), ("lt_customer_company", "0")]),
        &[],
    )
    .await
    .expect("save override")
    .expect("accepted");

    assert_eq!(
        stored("lt_customer_phone", "STO-01JZB8C0000000000000000002").await,
        None,
        "an unchanged value stays inherited"
    );
    assert_eq!(
        stored("lt_customer_company", "STO-01JZB8C0000000000000000002")
            .await
            .as_deref(),
        Some("0")
    );

    save(
        &spec(),
        &AdminStore::root(),
        &submit(&[("lt_customer_phone", "0")]),
        &[],
    )
    .await
    .expect("change base")
    .expect("accepted");
    let form = view(&spec(), &second_store()).await.expect("view");
    let fields = &form.sections[0].fields;
    assert_eq!(
        fields[0].value.as_deref(),
        Some("0"),
        "a later base change reaches the store"
    );
    assert!(!fields[1].inherited);
    assert_eq!(fields[1].value.as_deref(), Some("0"));
}

/// A checklist is stored as a JSON list of the chosen pages, and refuses pages it does not offer.
#[laravel::test(app = support::create)]
async fn a_checklist_is_saved_as_a_list_of_known_choices(_app: Application) {
    assert_test_database().await;
    save(
        &spec(),
        &AdminStore::root(),
        &submit(&[("lt_captcha_page", r#"["checkout","register"]"#)]),
        &[],
    )
    .await
    .expect("save")
    .expect("accepted");
    assert_eq!(
        stored("lt_captcha_page", "1").await.as_deref(),
        Some(r#"["register","checkout"]"#)
    );

    let refused = save(
        &spec(),
        &AdminStore::root(),
        &submit(&[("lt_captcha_page", r#"["admin"]"#)]),
        &[],
    )
    .await
    .expect("save");
    assert!(refused.is_err());
    let form = view(&spec(), &AdminStore::root()).await.expect("view");
    assert_eq!(form.sections[0].fields[2].kind, "checklist");
    assert_eq!(form.sections[0].fields[2].options.len(), 2);
}
