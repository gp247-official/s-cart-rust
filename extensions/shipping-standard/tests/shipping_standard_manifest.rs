//! Feature-Test: the ShippingStandard plugin shipped in the binary declares itself with a valid manifest, and every broken
//! variant of that manifest stops the application at start instead of running a half-declared plugin
//! (MC-extension-model-viability, fail-closed).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-story US-plugin-manager-manifest-contract
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-plugin-manager-bundled-package-conformance

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, BundledPlugins};
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::testing::bundled::bundled_manifest_mutations;

/// The manifest compiled into the plugin.
fn manifest() -> &'static str {
    std::str::from_utf8(gp247_shipping_standard::MANIFEST).expect("utf-8")
}

/// The shipped manifest is a valid bundled plugin of this crate's key and version, with its capability.
#[test]
fn the_shipped_manifest_declares_a_valid_bundled_plugin() {
    let plugin = BundledPlugin::from_manifest(manifest());
    let locked = BundledPlugins::new(vec![plugin]).expect("the shipped manifest is valid");
    let declared = locked
        .get(gp247_shipping_standard::CONFIG_KEY)
        .and_then(BundledPlugin::manifest)
        .expect("declared");
    assert_eq!(declared.tier, Tier::Bundled);
    assert_eq!(declared.group, ExtensionGroup::Plugins);
    assert_eq!(declared.version.as_str(), env!("CARGO_PKG_VERSION"));
    let capability = declared.capabilities.first().map(|c| (c.name.as_str(), c.version));
    assert_eq!(capability, Some(("shipping", 1)));
}

/// Every broken variant of the manifest, and the plugin declared twice, stops the start.
#[test]
fn every_broken_manifest_stops_the_start() {
    let variants = bundled_manifest_mutations(manifest());
    let total = variants.len();
    let mut refused = 0;
    for (what, broken) in variants {
        let outcome = BundledPlugins::new(vec![BundledPlugin::from_manifest(&broken)]);
        assert!(outcome.is_err(), "{what}: accepted");
        refused += 1;
    }
    assert_eq!(refused, total);
    let twice = BundledPlugins::new(vec![
        BundledPlugin::from_manifest(manifest()),
        BundledPlugin::from_manifest(manifest()),
    ]);
    assert!(
        twice
            .unwrap_err()
            .iter()
            .any(|problem| problem.contains("declared twice"))
    );
}
