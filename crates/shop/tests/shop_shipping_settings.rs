//! Feature-Test: the shipping tab — the owner sets the pick-up address, parcel weight and tracking per store (stores
//! without their own rows read GLOBAL), limits are enforced, an address picked from the catalogue keeps its codes from the
//! server, and every screen reads the same five readiness checks in the same order; a carrier's own settings screen
//! shows only what concerns it.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-origin-config
// @aidlc-story US-shop-shipping-readiness-check
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-adr ADR-shop-shipping-settings-tab-and-origin

mod support;

use std::collections::BTreeMap;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_shipping::application::settings::{StoreSettings, readiness, readiness_view};
use gp247_shop::shop_shipping::domain::readiness::CheckState;
use laravel::testing::prelude::*;
use serde_json::json;
use support::address::{countries, show_fields};
use support::admin::{assert_shop_page, owner};
use support::shipping::{CORE_SHIP, set_config, shipments_create, shipping_on};

const TAB: &str = "/gp247_admin/config/shipping";

#[laravel::test(app = shipments_create)]
async fn the_owner_sets_the_shipping_tab_per_store_over_global(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app.get(TAB).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_shop_page(&page, "shop::shipping/Settings");
    let props = &page.page().props;
    assert_eq!(props["active"], "shipping");
    let sections: Vec<&str> = props["form"]["sections"]
        .as_array()
        .expect("sections")
        .iter()
        .map(|s| s["id"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(sections, ["status", "origin", "parcel", "tracking"]);
    assert!(
        props["carriers"]
            .as_array()
            .expect("carriers")
            .iter()
            .any(|c| c["id"] == CORE_SHIP)
    );

    app.post(TAB)
        .acting_as(&owner)
        .json(json!({ "values": {
            "use_shipping": "1", "shipping_origin_name": "Shop A", "shipping_origin_phone": "0901234567",
            "shipping_origin_country": "us", "shipping_origin_province": "Oregon", "shipping_origin_address": "1 Main St",
            "shipping_default_weight": "750", "shipping_sync_interval": "15", "shipping_cod_auto_record": "1"
        }}))
        .await
        .assert_redirect();
    let settings = StoreSettings::load(&StoreId::root()).await.expect("settings");
    assert!(settings.use_shipping() && settings.cod_auto_record());
    assert_eq!(
        (settings.default_weight_grams(), settings.sync_interval_minutes()),
        (750, 15)
    );
    assert_eq!(settings.origin().country, "US");
    set_config("0", "shipping_origin_province", "Global province").await;
    let other = StoreSettings::load(&StoreId::parse("STO-01JFAKE0000000000000000002").expect("store"))
        .await
        .expect("settings");
    assert_eq!(
        other.origin().province,
        "Global province",
        "a store without its own rows reads GLOBAL"
    );
    assert_eq!(
        StoreSettings::load(&StoreId::root())
            .await
            .expect("settings")
            .origin()
            .province,
        "Oregon",
        "the store row wins"
    );
}

#[laravel::test(app = shipments_create)]
async fn values_out_of_range_are_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    app.post(TAB)
        .acting_as(&owner)
        .json(json!({ "values": { "shipping_default_weight": "0", "shipping_sync_interval": "2000", "shipping_origin_country": "VNM" }}))
        .await
        .assert_invalid(&[
            "values.shipping_default_weight",
            "values.shipping_sync_interval",
            "values.shipping_origin_country",
        ]);
}

#[laravel::test(app = shipments_create)]
async fn a_pick_up_address_picked_from_the_catalogue_keeps_codes_set_by_the_server(app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("ward", true), ("country", true)]).await;
    let owner = owner().await;
    let page = app.get(TAB).acting_as(&owner).await.assert_ok().assert_inertia();
    assert!(
        page.page().props["originBlock"]["schema"].is_object(),
        "VN is served by an address provider"
    );

    app.post(TAB)
        .acting_as(&owner)
        .json(json!({ "values": {
            "shipping_origin_country": "VN", "shipping_origin_province": "thành phố hà nội", "city_code": "01",
            "shipping_origin_ward": "Phường Ba Đình", "ward_code": "00004", "shipping_origin_address": "1 Hoàng Diệu",
            "shipping_origin_meta": "{\"forged\":true}"
        }}))
        .await
        .assert_redirect();
    let origin = StoreSettings::load(&StoreId::root()).await.expect("settings").origin();
    assert_eq!(origin.province, "Thành phố Hà Nội", "the official name");
    assert_eq!(origin.codes.components.get("province").map(String::as_str), Some("01"));
    assert_eq!(origin.codes.components.get("ward").map(String::as_str), Some("00004"));
    assert_ne!(
        origin.codes.provider, "",
        "codes come from the provider, never from the request"
    );
}

#[laravel::test(app = shipments_create)]
async fn every_screen_reads_the_same_readiness_checks(_app: Application) {
    assert_test_database().await;
    let blank = readiness(&StoreId::root(), None, &BTreeMap::new())
        .await
        .expect("readiness");
    let keys: Vec<&str> = blank.iter().map(|c| c.key).collect();
    assert_eq!(
        keys,
        [
            "shipping_enabled",
            "customer_city",
            "customer_ward",
            "origin",
            "provider_enabled"
        ]
    );
    assert_eq!(blank[4].state, CheckState::Ok, "the core carrier runs");

    shipping_on().await;
    set_config("0", "customer_city", "1").await;
    set_config("0", "customer_district", "1").await;
    let ready = readiness(&StoreId::root(), Some(CORE_SHIP), &BTreeMap::new())
        .await
        .expect("readiness");
    assert!(ready.iter().all(|c| c.state == CheckState::Ok), "{ready:?}");
    let typed = BTreeMap::from([("shipping_origin_phone".to_string(), " ".to_string())]);
    let unsaved = readiness(&StoreId::root(), Some("FakeFlat"), &typed)
        .await
        .expect("readiness");
    assert_eq!(unsaved[3].state, CheckState::Error, "values typed and not saved count");
    assert_eq!(unsaved[4].state, CheckState::Error, "that carrier is off");

    let flat_screen = readiness_view(&StoreId::root(), Some(CORE_SHIP), &BTreeMap::new(), true)
        .await
        .expect("view");
    let shown: Vec<&str> = flat_screen.iter().map(|c| c.key).collect();
    assert_eq!(shown, ["shipping_enabled", "provider_enabled"]);
}

#[laravel::test(app = shipments_create)]
async fn a_blank_store_value_reads_the_global_one_like_the_checks(_app: Application) {
    assert_test_database().await;
    set_config("0", "shipping_origin_phone", "0901234567").await;
    set_config("1", "shipping_origin_phone", " ").await;
    let settings = StoreSettings::load(&StoreId::root()).await.expect("settings");
    assert_eq!(settings.origin().phone, "0901234567");
}

#[laravel::test(app = shipments_create)]
async fn the_shipping_labels_are_added_once_and_translate_the_screens(_app: Application) {
    assert_test_database().await;
    let added = gp247_shop::shop_shipping::infrastructure::seed::seed_shop_shipping()
        .await
        .expect("seed");
    assert!(added > 300, "vi, en and ja labels: {added}");
    let again = gp247_shop::shop_shipping::infrastructure::seed::seed_shop_shipping()
        .await
        .expect("seed again");
    assert_eq!(again, 0, "only missing rows are added");
}

#[laravel::test(app = shipments_create)]
async fn the_pick_up_address_saves_without_a_district_even_when_customers_must_give_one(app: Application) {
    assert_test_database().await;
    countries().await;
    show_fields(&[("city", true), ("district", true), ("ward", true), ("country", true)]).await;
    let owner = owner().await;
    app.post(TAB)
        .acting_as(&owner)
        .json(json!({ "values": {
            "shipping_origin_country": "VN", "shipping_origin_province": "Thành phố Hà Nội", "city_code": "01",
            "shipping_origin_district": "", "shipping_origin_ward": "Phường Ba Đình", "ward_code": "00004",
            "shipping_origin_address": "1 Hoàng Diệu",
            "shipping_origin_phone": "0901234567"
        }}))
        .await
        .assert_redirect();
    let origin = StoreSettings::load(&StoreId::root()).await.expect("settings").origin();
    assert_eq!(origin.line1, "1 Hoàng Diệu");
    assert_eq!(origin.district, "");
}
