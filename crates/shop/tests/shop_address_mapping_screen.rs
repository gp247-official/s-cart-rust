//! Feature-Test: the "Address lists" screen — the owner sees each country with an address plugin and the plugin's
//! default mapping, saves which shop field each list fills (forms use it at once), cannot give two lists one field
//! or map a level without its parent, goes back to the plugin default, and an administrator without the
//! permission can neither open nor change it.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-field-mapping
// @aidlc-story US-shop-address-readiness-check
// @aidlc-adr ADR-shop-address-capability-provider-contract

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::service::provider_for;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::address::{admin_create, context, countries, show_fields};
use support::admin::{admin, assert_shop_page, owner};

const SCREEN: &str = "/gp247_admin/address_mapping";

async fn stored_mapping(store: &str) -> Option<String> {
    #[derive(db::FromRow)]
    struct Row {
        value: Option<String>,
    }
    db::query!("SELECT value FROM gp247_admin_config WHERE key = 'address_mapping_VN' AND store_id = {store}")
        .select_as::<Row>()
        .await
        .expect("select mapping")
        .into_iter()
        .next()
        .and_then(|r| r.value)
}

#[laravel::test(app = admin_create)]
async fn the_owner_sees_the_countries_with_an_address_plugin_and_its_default_mapping(app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let owner = owner().await;

    let page = app
        .get(format!("{SCREEN}?country=vn"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_shop_page(&page, "shop::address/Mapping");
    let props = &page.page().props;
    assert_eq!(props["country"], "VN");
    assert_eq!(props["target"], "global");
    assert_eq!(props["provider"]["id"], "FakeVN");
    assert_eq!(props["provider"]["dataVersion"], "test-1");
    assert_eq!(props["mapping"]["targets"]["province"], "city");
    assert_eq!(props["mapping"]["targets"]["ward"], "ward");
    assert_eq!(props["mapping"]["stored"], false);
    assert!(
        props["countries"]
            .as_array()
            .is_some_and(|c| c.iter().any(|c| c["code"] == "JP"))
    );
    assert_eq!(props["preview"]["provider"], "FakeVN");
    assert_eq!(props["readiness"][0]["state"], "ok");
    assert_eq!(props["urls"]["endpoint"], "/address");
}

#[laravel::test(app = admin_create)]
async fn a_saved_mapping_is_used_by_address_forms_at_once(app: Application) {
    assert_test_database().await;
    countries().await;
    let owner = owner().await;

    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({
            "country": "VN",
            "target": "global",
            "strict": false,
            "targets": { "province": "district", "ward": "ward" },
            "editable": {}
        }))
        .await
        .assert_redirect();

    let stored = stored_mapping("0").await.expect("saved on GLOBAL");
    assert!(stored.contains("\"district\""), "{stored}");
    let served = provider_for(&context().await, "VN").await.expect("provider");
    assert!(served.mapping.stored);
    assert!(!served.mapping.strict);
    assert_eq!(served.mapping.fields["district"].component, "province");
    assert!(!served.mapping.fields.contains_key("city"));
}

#[laravel::test(app = admin_create)]
async fn two_lists_cannot_fill_one_field_and_a_level_needs_its_parent(app: Application) {
    assert_test_database().await;
    countries().await;
    let owner = owner().await;

    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({ "country": "VN", "targets": { "province": "city", "ward": "city" } }))
        .await
        .assert_invalid(&["targets.ward"]);
    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({ "country": "VN", "targets": { "ward": "ward" } }))
        .await
        .assert_invalid(&["targets.ward"]);
    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({ "country": "VN", "targets": { "street": "city" } }))
        .await
        .assert_invalid(&["targets.street"]);
    assert!(stored_mapping("0").await.is_none(), "nothing saved");
}

#[laravel::test(app = admin_create)]
async fn back_to_the_plugin_default_removes_the_saved_mapping(app: Application) {
    assert_test_database().await;
    countries().await;
    let owner = owner().await;
    app.post(SCREEN)
        .acting_as(&owner)
        .json(json!({ "country": "VN", "targets": { "province": "district", "ward": "ward" } }))
        .await
        .assert_redirect();
    assert!(stored_mapping("0").await.is_some());

    app.post(format!("{SCREEN}/reset"))
        .acting_as(&owner)
        .json(json!({ "country": "VN", "target": "global" }))
        .await
        .assert_redirect();

    assert!(stored_mapping("0").await.is_none());
    let served = provider_for(&context().await, "VN").await.expect("provider");
    assert!(!served.mapping.stored);
    assert_eq!(served.mapping.fields["city"].component, "province");
}

#[laravel::test(app = admin_create)]
async fn an_administrator_without_the_permission_cannot_open_or_change_the_screen(app: Application) {
    assert_test_database().await;
    countries().await;
    let clerk = admin("clerk", None).await;

    app.get(SCREEN).acting_as(&clerk).await.assert_forbidden();
    app.post(SCREEN)
        .acting_as(&clerk)
        .json(json!({ "country": "VN", "targets": { "province": "district" } }))
        .await
        .assert_forbidden();
    app.post(format!("{SCREEN}/reset"))
        .acting_as(&clerk)
        .json(json!({ "country": "VN" }))
        .await
        .assert_forbidden();
    assert!(stored_mapping("0").await.is_none());
}

#[laravel::test(app = admin_create)]
async fn a_store_override_beats_global_for_that_store_only_and_a_store_administrator_cannot_write_global(
    _app: Application,
) {
    use std::collections::BTreeMap;

    use gp247_core::admin_shell::application::store_scoped::AdminStore;
    use gp247_core::kernel::locale::Locale;
    use gp247_core::kernel::store_id::StoreId;
    use gp247_shop::shop_address::application::context::AddressContext;
    use gp247_shop::shop_address::application::mapping_store::{MappingTarget, SaveRefusal, save};
    use gp247_shop::shop_address::domain::mapping::MappingRow;
    use support::address::OTHER_STORE;

    assert_test_database().await;
    let other = StoreId::parse(OTHER_STORE).expect("store id");
    let load = |store: StoreId| async move {
        AddressContext::load(&store, Locale::parse("vi").expect("vi"))
            .await
            .expect("context")
    };
    let served = provider_for(&load(StoreId::global()).await, "VN")
        .await
        .expect("provider");
    let rows = |field: &str| {
        BTreeMap::from([
            (
                field.to_string(),
                MappingRow {
                    component: "province".into(),
                    editable: false,
                },
            ),
            (
                "ward".to_string(),
                MappingRow {
                    component: "ward".into(),
                    editable: false,
                },
            ),
        ])
    };
    let root = AdminStore::of_many(StoreId::root());
    save(&root, &MappingTarget::Global, &served, &rows("city"), true)
        .await
        .expect("db")
        .expect("global saved");
    save(
        &root,
        &MappingTarget::Store(other.clone()),
        &served,
        &rows("district"),
        true,
    )
    .await
    .expect("db")
    .expect("store saved");

    let for_other = provider_for(&load(other.clone()).await, "VN").await.expect("provider");
    assert!(for_other.mapping.fields.contains_key("district"));
    let for_root = provider_for(&load(StoreId::root()).await, "VN")
        .await
        .expect("provider");
    assert!(
        for_root.mapping.fields.contains_key("city"),
        "the root store keeps GLOBAL"
    );

    let store_admin = AdminStore::of_many(other.clone());
    let refused = save(&store_admin, &MappingTarget::Global, &served, &rows("address1"), true)
        .await
        .expect("db");
    assert_eq!(refused, Err(SaveRefusal::Forbidden));
    let refused = save(
        &store_admin,
        &MappingTarget::Store(StoreId::root()),
        &served,
        &rows("address1"),
        true,
    )
    .await
    .expect("db");
    assert_eq!(refused, Err(SaveRefusal::Forbidden), "another store is out of scope");
}
