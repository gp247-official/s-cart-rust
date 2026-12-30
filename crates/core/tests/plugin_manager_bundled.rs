//! Feature-Test: S-Cart's own plugins are compiled into the binary and turned on and off from the admin, per
//! store when they are store-scoped. A plugin that is off serves no route, shows no menu and offers no
//! capability; its data stays. It is never uninstalled.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-story US-PLG-active-requires-source
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle

mod support;

use std::sync::Arc;

use gp247_core::admin_shell::domain::registry::MenuItem;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::capabilities::{
    CapabilityRegistry, CaptchaCapability, CaptchaProvider, ProviderOwner, RegisteredProvider, register_provider,
};
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::application::kinds::KindFuture;
use gp247_core::plugin_manager::application::records::{Actor, installed_version};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::plugin_manager::infrastructure::middleware::{ExtensionRoute, extension_enabled};
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::extension_packages::{refusal_codes, service};

/// Path of the bundled plugin's own page.
const PROBE: &str = "/__bundled/address-vn";

/// Manifest of the bundled `AddressVN` plugin, store-scoped.
const MANIFEST: &str = r#"{"manifestVersion":1,"platforms":["rust"],"tier":"bundled","configGroup":"Plugins",
"configKey":"AddressVN","configCode":"Shipping","name":"Address VN","version":"0.3.0","storeScope":"store",
"capabilities":[{"name":"captcha","version":1}]}"#;

/// A captcha that accepts everything (stands for the plugin's capability).
struct Always;

impl CaptchaProvider for Always {
    fn verify<'a>(&'a self, _response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async { true })
    }
}

/// The crate of a bundled plugin: declares it with a menu item, registers its capability provider, mounts its
/// page behind the guard.
struct AddressCrate;

impl ServiceProvider for AddressCrate {
    fn config(&self, config: &mut Config, _env: &Env) {
        declare_bundled(
            config,
            BundledPlugin::from_manifest(MANIFEST).menu(MenuItem::link("address.vn", "Address VN", "address-vn")),
        );
        let provider = RegisteredProvider::<CaptchaCapability> {
            id: "address-vn".into(),
            owner: ProviderOwner::Extension {
                group: ExtensionGroup::Plugins,
                key: "AddressVN".into(),
            },
            spec_version: 1,
            order: 0,
            provider: Arc::new(Always),
        };
        register_provider(config, provider).expect("provider");
    }

    fn register(&self, app: &mut Registrar) {
        app.routing().web(|route| {
            route
                .get(PROBE, async || "address-vn")
                .middleware(extension_enabled(ExtensionRoute::plugin("AddressVN")));
        });
    }
}

/// The extension test application with the bundled plugin's crate.
fn with_address_crate() -> Application {
    support::extension_packages::configure()
        .with_providers(|providers| {
            providers.add(AddressCrate);
        })
        .create()
}

/// Ids of the captcha providers offered to `store`.
async fn offered(store: &StoreId) -> Vec<String> {
    let registry = laravel::resolve::<CapabilityRegistry<CaptchaCapability>>()
        .await
        .expect("registry");
    let snapshot = service().await.active().current().await;
    registry
        .providers_for(store, &snapshot)
        .into_iter()
        .map(|p| p.id)
        .collect()
}

/// Menu keys shown to `store`.
async fn menu(store: &StoreId) -> Vec<String> {
    let snapshot = service().await.active().current().await;
    snapshot.menu(store).into_iter().map(|m| m.key).collect()
}

/// A bundled plugin that was never turned on does not run: no page, no menu, no capability; the extension
/// screen lists it with its version, ready to be turned on.
#[laravel::test(app = with_address_crate)]
async fn a_new_bundled_plugin_stays_off_until_it_is_turned_on(app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    app.get(PROBE).await.assert_not_found();
    assert!(offered(&root).await.is_empty());
    assert!(menu(&root).await.is_empty());
    let entries = catalog(service().await.active(), Some(ExtensionGroup::Plugins))
        .await
        .expect("catalog");
    let entry = entries.iter().find(|e| e.key == "AddressVN").expect("listed");
    assert_eq!(
        (entry.tier_label.as_str(), entry.enabled, entry.manageable),
        ("P4", false, true)
    );
    assert_eq!(entry.active_version.as_deref(), Some("0.3.0"));
}

/// Turning it on makes its page, menu and capability work at once and records its data version; turning it
/// off removes them again while its data stays.
#[laravel::test(app = with_address_crate)]
async fn turning_a_bundled_plugin_on_and_off_takes_effect_at_once(app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    let lifecycle = service().await;
    lifecycle
        .set_enabled(ExtensionGroup::Plugins, "AddressVN", None, true, &Actor::cli())
        .await
        .expect("turn on");
    app.get(PROBE).await.assert_ok();
    assert_eq!(offered(&root).await, ["address-vn"]);
    assert_eq!(menu(&root).await, ["address.vn"]);
    assert_eq!(
        installed_version("AddressVN").await.expect("read").as_deref(),
        Some("0.3.0")
    );

    lifecycle
        .set_enabled(ExtensionGroup::Plugins, "AddressVN", None, false, &Actor::cli())
        .await
        .expect("turn off");
    app.get(PROBE).await.assert_not_found();
    assert!(offered(&root).await.is_empty());
    assert!(menu(&root).await.is_empty());
    assert_eq!(
        installed_version("AddressVN").await.expect("read").as_deref(),
        Some("0.3.0"),
        "its data version stays"
    );
}

/// A store-scoped bundled plugin turned off for one store keeps running for the others.
#[laravel::test(app = with_address_crate)]
async fn a_store_scoped_bundled_plugin_runs_only_where_it_is_on(_app: Application) {
    assert_test_database().await;
    support::insert_store("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V", "second", "second.example.test").await;
    let (root, second) = (
        StoreId::root(),
        StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").expect("store"),
    );
    let lifecycle = service().await;
    lifecycle
        .set_enabled(ExtensionGroup::Plugins, "AddressVN", None, true, &Actor::cli())
        .await
        .expect("turn on");
    lifecycle
        .set_enabled(
            ExtensionGroup::Plugins,
            "AddressVN",
            Some(&second),
            false,
            &Actor::cli(),
        )
        .await
        .expect("off for the second store");
    assert_eq!(offered(&root).await, ["address-vn"]);
    assert!(offered(&second).await.is_empty());
}

/// A bundled plugin is code of the binary: it cannot be uninstalled.
#[laravel::test(app = with_address_crate)]
async fn a_bundled_plugin_cannot_be_uninstalled(_app: Application) {
    assert_test_database().await;
    let result = service()
        .await
        .uninstall(ExtensionGroup::Plugins, "AddressVN", &Actor::cli())
        .await;
    assert_eq!(refusal_codes(&result), [ProblemCode::ActionNotAllowed]);
}

/// A bundled plugin turned on earlier but missing from this build does not run, and `doctor` names it.
// @aidlc-story US-PLG-active-requires-source
#[laravel::test(app = with_address_crate)]
async fn a_turned_on_bundled_plugin_missing_from_the_build_is_reported(app: Application) {
    assert_test_database().await;
    gp247_core::plugin_manager::application::records::set_flag(
        ExtensionGroup::Plugins,
        "Shipping",
        "GoneVN",
        &StoreId::global(),
        true,
    )
    .await
    .expect("stale flag");
    gp247_core::plugin_manager::application::records::announce_change(&[StoreId::global()]).await;
    let snapshot = service().await.active().current().await;
    assert!(!snapshot.is_enabled(ExtensionGroup::Plugins, "GoneVN", &StoreId::root()));
    let doctor = app.command_args(vec!["gp247:doctor", "--json"]).await;
    assert!(doctor.output().contains("GoneVN"), "{}", doctor.output());
}

/// A site installed a package under a key that a later build of S-Cart brings as a plugin of its own: neither runs, the
/// check says what to do, and once the package is gone the plugin can be turned on.
#[laravel::test(app = with_address_crate)]
async fn a_plugin_of_the_build_waits_until_the_package_with_its_key_is_removed(app: Application) {
    assert_test_database().await;
    let root = StoreId::root();
    db::query!(
        "INSERT INTO gp247_admin_extension (\"group\", key, tier, active_version, created_at, updated_at)
         VALUES ('Plugins', 'AddressVN', 'declarative', '9.0.0', now(), now())"
    )
    .statement()
    .await
    .expect("record of the package");

    app.get(PROBE).await.assert_not_found();
    assert!(offered(&root).await.is_empty());
    let checks = app.command_args(["gp247:doctor", "--json"]).await.output().to_string();
    assert!(
        checks.contains("AddressVN: this build brings a plugin of the same key"),
        "{checks}"
    );

    let service = service().await;
    service
        .forget(ExtensionGroup::Plugins, "AddressVN", &Actor::cli())
        .await
        .expect("forget the package, whose files are gone");
    service
        .set_enabled(ExtensionGroup::Plugins, "AddressVN", None, true, &Actor::cli())
        .await
        .expect("turn the plugin on");
    app.get(PROBE).await.assert_ok().assert_see("address-vn");
}
