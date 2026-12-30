//! Feature-Test (app level): the S-Cart binary carries Vietnamese addresses — with AddressVN switched on for the
//! store, a Vietnamese address form offers provinces, then the wards of the chosen province, and keeps the official
//! names and codes; switched off — as it ships — the form is typed by hand as before.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-bundled-vn-provider
// @aidlc-story US-shop-address-free-text-fallback
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-shop-address-bundled-vn-catalog

use std::collections::BTreeMap;
use std::sync::Arc;

use gp247_address_vn::{CONFIG_KEY, MANIFEST};
use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtension, ActiveSnapshot};
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::application::lifecycle::ExtensionLifecycle;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::plugin_manager::domain::version::Version;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_address::application::context::AddressContext;
use gp247_shop::shop_address::application::service::{apply_to, field_set, options};
use gp247_shop::shop_address::domain::field::{Context, InputKind};
use gp247_shop::shop_address::domain::resolution::{AddressData, AddressInput, AddressMeta, META_COLUMN};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

fn create_app() -> Application {
    app::testing::configure().create()
}

/// Switches the Vietnamese address fields on (GLOBAL) and makes VN a shop country.
async fn vietnamese_shop() {
    db::query!("INSERT INTO gp247_admin_country (code, name) VALUES ('VN', 'Vietnam') ON CONFLICT (code) DO NOTHING")
        .insert()
        .await
        .expect("country");
    for key in [
        "customer_city",
        "customer_city_required",
        "customer_ward",
        "customer_ward_required",
        "customer_country",
    ] {
        db::query!(
            "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
             VALUES ('test', 'test', {key}, '1', 0, '0', 0, '')
             ON CONFLICT (key, store_id) DO UPDATE SET value = '1'"
        )
        .insert()
        .await
        .expect("config");
    }
}

/// The running extensions with AddressVN switched on (`on`) or not running at all.
fn snapshot(on: bool) -> Arc<ActiveSnapshot> {
    let mut extensions = Vec::new();
    if on {
        let manifest = parse(MANIFEST).expect("AddressVN manifest").manifest;
        extensions.push(ActiveExtension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.to_string(),
            tier: Tier::Bundled,
            version: Version::parse(gp247_address_vn::VERSION).expect("version"),
            path: std::path::PathBuf::new(),
            manifest: Arc::new(manifest),
            enabled_globally: true,
            store_flags: BTreeMap::new(),
        });
    }
    Arc::new(ActiveSnapshot::new(extensions))
}

async fn context(on: bool) -> AddressContext {
    AddressContext::load_with(&StoreId::root(), Locale::parse("vi").expect("vi"), snapshot(on))
        .await
        .expect("context")
}

#[laravel::test(app = create_app)]
async fn with_address_vn_on_a_vietnamese_address_is_picked_from_provinces_then_wards(_app: Application) {
    assert_test_database().await;
    vietnamese_shop().await;
    let context = context(true).await;

    let set = field_set(&context, Some("VN"), Context::Checkout)
        .await
        .expect("fields");
    assert_eq!(set.provider.as_deref(), Some("AddressVN"));
    assert_eq!(
        set.data_version, "2026-11-24",
        "the data version shows with the mapping"
    );
    let city = set.field("city").expect("city");
    let ward = set.field("ward").expect("ward");
    assert_eq!((city.input, ward.input), (InputKind::Select, InputKind::Select));
    assert_eq!(ward.parent_field.as_deref(), Some("city"));

    let provinces = options(&context, "VN", "province", None).await;
    assert_eq!(provinces.options.len(), 34);
    let hanoi = options(&context, "VN", "ward", Some("01")).await;
    assert!(hanoi.options.iter().any(|w| w.name == "Phường Ba Đình"));

    let sent: AddressInput = [("city", "ha noi"), ("ward", "ba dinh")]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let written = apply_to(&context, &set, &sent, AddressData::new(), None)
        .await
        .expect("accepted");
    assert_eq!(written["city"].as_deref(), Some("Thành phố Hà Nội"));
    assert_eq!(written["ward"].as_deref(), Some("Phường Ba Đình"));
    let meta = AddressMeta::from_json(written[META_COLUMN].as_deref().expect("meta")).expect("codes");
    assert_eq!(meta.components["ward"].code, "00004");
}

#[laravel::test(app = create_app)]
async fn with_address_vn_off_the_vietnamese_address_is_typed_by_hand(app: Application) {
    assert_test_database().await;
    vietnamese_shop().await;

    let set = field_set(&context(false).await, Some("VN"), Context::Checkout)
        .await
        .expect("fields");
    assert!(!set.has_provider());
    assert!(set.fields.iter().all(|f| f.input == InputKind::Text));

    // WHY: AddressVN ships off, so the storefront falls back to typing until an administrator turns it on.
    app.get("/address/schema?country=VN")
        .await
        .assert_ok()
        .assert_json(json!({ "country": "VN", "provider": null }));
}

/// The binary lists AddressVN as a bundled plugin, off; turning it on from the extension manager gives the
/// storefront the Vietnamese provider at once.
#[laravel::test(app = create_app)]
async fn address_vn_is_listed_off_and_turning_it_on_serves_vietnamese_addresses(app: Application) {
    assert_test_database().await;
    vietnamese_shop().await;
    let lifecycle = laravel::resolve::<ExtensionLifecycle>().await.expect("lifecycle");
    let entries = catalog(lifecycle.active(), Some(ExtensionGroup::Plugins))
        .await
        .expect("catalog");
    let entry = entries.iter().find(|e| e.key == CONFIG_KEY).expect("listed");
    assert_eq!((entry.tier_label.as_str(), entry.enabled), ("P4", false));

    lifecycle
        .set_enabled(ExtensionGroup::Plugins, CONFIG_KEY, None, true, &Actor::cli())
        .await
        .expect("turn on");
    app.get("/address/schema?country=VN")
        .await
        .assert_ok()
        .assert_json(json!({ "country": "VN", "provider": "AddressVN" }));
}
