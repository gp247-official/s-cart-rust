//! Unit tests of the kinds, the declarative checks, the running-extension snapshot, the capability registry and
//! the catalog (file system only; the database paths are covered by the Feature-Tests).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use super::active::build_snapshot;
use super::bundled::{BundledPlugin, BundledPlugins};
use super::capabilities::{
    Capability, CapabilityError, CapabilityRegistry, ProviderOwner, Readiness, RegisteredProvider,
};
use super::catalog::{bundled_entries, group_counts, package_entries};
use super::declarative::{DeclarativeKind, check_declarative, compile_results, partial_sources};
use super::kinds::{ExtensionKind, ExtensionKinds, KindError, scan_storage, version_dir};
use super::records::ExtensionRecord;
use super::texts::texts_of;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::manifest::{Manifest, parse};
use crate::plugin_manager::domain::presence::Presence;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// A second store.
const S2: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";

/// A temporary directory removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("gp247-pm-rt-{}", laravel::str::random(16)));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Manifest of the declarative plugin `key` at `version`.
fn plugin_manifest(key: &str, version: &str) -> Value {
    json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": key, "configCode": "Other", "name": key, "version": version, "storeScope": "store",
        "permissions": ["admin.menu", "storefront.blocks", "lang", "storefront.scripts",
            {"storefront.external_origins": ["https://cdn.example.com"]}],
        "admin": {"menu": [{"key": "settings", "label": "ext.label", "icon": "fa fa-cog", "parent": "extension", "order": 3}]}
    })
}

/// Writes `files` under `dir`.
fn write_files(dir: &Path, files: &[(&str, &[u8])]) {
    for (name, bytes) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

/// Writes an installed version of `key` in `storage` with `manifest`.
fn install(storage: &Path, key: &str, version: &str, manifest: &Value) -> PathBuf {
    let dir = storage.join(key).join(version);
    write_files(
        &dir,
        &[
            ("gp247.json", manifest.to_string().as_bytes()),
            ("views/blocks/top.html", b"<p>{{ 1 }}</p>"),
            (
                "lang/en.json",
                br#"{"ext.Banner.label":"Hi","ext.label":"No","admin.logout":"No"}"#,
            ),
            ("public/app.js", b"1"),
        ],
    );
    dir
}

/// A record of `key` running `active`.
fn record(group: &str, key: &str, tier: &str, active: Option<&str>, pending: Option<&str>) -> ExtensionRecord {
    ExtensionRecord {
        group: group.into(),
        key: key.into(),
        tier: tier.into(),
        active_version: active.map(Into::into),
        pending_version: pending.map(Into::into),
        checksum: None,
        pending_checksum: None,
        key_id: None,
        pending_key_id: None,
        permissions: Some(r#"["admin.menu"]"#.into()),
        permissions_hash: None,
        pending_permissions: None,
        pending_permissions_hash: None,
        approved_by: None,
        approved_at: None,
    }
}

#[test]
fn versions_are_stored_once_scanned_and_removed() {
    let storage = Temp::new();
    let staging = Temp::new();
    let kind = DeclarativeKind::new(storage.path());
    let source = staging.path().join("pkg");
    write_files(&source, &[("gp247.json", b"{}")]);
    let v1 = Version::parse("1.0").unwrap();
    let dir = kind.store_version(&source, "Banner", &v1).unwrap();
    assert!(dir.join("gp247.json").is_file() && !source.exists());
    write_files(&source, &[("gp247.json", b"{}")]);
    assert!(matches!(
        kind.store_version(&source, "Banner", &v1),
        Err(KindError::Refused(p)) if p.code == ProblemCode::AlreadyInstalled
    ));
    assert!(matches!(
        kind.store_version(&source, "../x", &v1),
        Err(KindError::Refused(_))
    ));
    fs::create_dir_all(storage.path().join("Banner/not-a-version")).unwrap();
    fs::create_dir_all(storage.path().join("Banner/2.0")).unwrap();
    let found = kind.scan();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].key.as_str(), found[0].version.as_str()), ("Banner", "1.0"));
    kind.remove_version("Banner", &v1).unwrap();
    kind.remove_version("Banner", &v1).unwrap();
    assert!(scan_storage(storage.path()).is_empty());
    assert!(version_dir(storage.path(), "bad key", &v1).is_none());
}

#[test]
fn a_kind_per_group_and_tier_and_only_installable_tiers() {
    struct Wrong;
    impl ExtensionKind for Wrong {
        fn group(&self) -> ExtensionGroup {
            ExtensionGroup::Plugins
        }
        fn tier(&self) -> Tier {
            Tier::Service
        }
        fn storage(&self) -> &Path {
            Path::new("x")
        }
        fn check<'a>(
            &'a self,
            _: &'a Path,
            _: &'a crate::plugin_manager::domain::manifest::Manifest,
        ) -> super::kinds::KindFuture<'a, Result<(), Vec<crate::plugin_manager::domain::errors::PackageProblem>>>
        {
            Box::pin(async { Ok(()) })
        }
    }
    let p1: Arc<dyn ExtensionKind> = Arc::new(DeclarativeKind::new("a"));
    let kinds = ExtensionKinds::new(vec![Arc::clone(&p1)]).unwrap();
    assert!(kinds.get(ExtensionGroup::Plugins, Tier::Declarative).is_some());
    assert!(kinds.get(ExtensionGroup::Templates, Tier::Template).is_none());
    assert_eq!(kinds.of_group(ExtensionGroup::Plugins).count(), 1);
    assert_eq!(kinds.all().len(), 1);
    assert!(format!("{kinds:?}").contains("Declarative"));
    assert_eq!(ExtensionKinds::new(vec![Arc::clone(&p1), p1]).unwrap_err().len(), 1);
    assert_eq!(ExtensionKinds::new(vec![Arc::new(Wrong)]).unwrap_err().len(), 1);
}

/// The check of a declarative package whose partials compile, except `views/hooks/bad.html`.
fn check(root: &Path, manifest: &Manifest) -> Result<(), Vec<PackageProblem>> {
    let compiled = partial_sources(root)
        .into_keys()
        .map(|file| {
            let reason = file.ends_with("bad.html").then(|| "syntax error".to_string());
            (file, reason)
        })
        .collect();
    check_declarative(root, manifest, &compiled)
}

#[tokio::test]
async fn a_package_without_partials_needs_no_sandbox() {
    let pkg = Temp::new();
    write_files(pkg.path(), &[("gp247.json", b"{}"), ("lang/en.json", b"{}")]);
    assert_eq!(compile_results(pkg.path()).await, Ok(BTreeMap::new()));
}

#[test]
fn declarative_packages_hold_only_data_covered_by_permissions() {
    let pkg = Temp::new();
    let manifest_value = plugin_manifest("Banner", "1.0");
    let manifest = parse(manifest_value.to_string().as_bytes()).unwrap().manifest;
    install(pkg.path(), "Banner", "1.0", &manifest_value);
    let root = pkg.path().join("Banner/1.0");
    assert!(check(&root, &manifest).is_ok());
    let unchecked = check_declarative(&root, &manifest, &BTreeMap::new()).unwrap_err();
    assert!(
        unchecked.iter().all(|p| p.code == ProblemCode::InvalidLayout),
        "{unchecked:?}"
    );

    write_files(&root, &[("src/lib.rs", b"fn main(){}")]);
    let codes: Vec<_> = check(&root, &manifest).unwrap_err().iter().map(|p| p.code).collect();
    assert_eq!(codes, [ProblemCode::FileNotAllowed]);
    fs::remove_dir_all(root.join("src")).unwrap();

    write_files(&root, &[("views/hooks/bad.html", b"{% if %}")]);
    assert_eq!(check(&root, &manifest).unwrap_err()[0].code, ProblemCode::InvalidLayout);
    fs::remove_file(root.join("views/hooks/bad.html")).unwrap();

    write_files(&root, &[("lang/vi.json", br#"{"a": 1}"#)]);
    assert_eq!(check(&root, &manifest).unwrap_err()[0].code, ProblemCode::InvalidLayout);
    fs::remove_file(root.join("lang/vi.json")).unwrap();

    let mut narrow = manifest_value.clone();
    narrow["permissions"] = json!(["admin.menu"]);
    let narrow = parse(narrow.to_string().as_bytes()).unwrap().manifest;
    let codes: Vec<_> = check(&root, &narrow).unwrap_err().iter().map(|p| p.code).collect();
    assert!(
        codes.iter().all(|c| *c == ProblemCode::PermissionUndeclared) && codes.len() >= 3,
        "{codes:?}"
    );
}

#[test]
fn the_snapshot_serves_intact_active_versions_with_their_store_flags() {
    let storage = Temp::new();
    let kinds = ExtensionKinds::new(vec![Arc::new(DeclarativeKind::new(storage.path()))]).unwrap();
    let banner = install(storage.path(), "Banner", "1.0", &plugin_manifest("Banner", "1.0"));
    let odd: [(&str, &[u8]); 2] = [
        ("lang/vi.json", b"broken"),
        ("lang/readme.json", br#"{"ext.Banner.label":"No"}"#),
    ];
    write_files(&banner, &odd);
    install(storage.path(), "Altered", "1.0", &plugin_manifest("Other", "1.0"));
    let records = vec![
        record("Plugins", "Banner", "declarative", Some("1.0"), None),
        record("Plugins", "Altered", "declarative", Some("1.0"), None),
        record("Plugins", "Gone", "declarative", Some("1.0"), None),
        record("Plugins", "Waiting", "declarative", None, Some("1.0")),
        record("Plugins", "Odd", "service", Some("1.0"), None),
    ];
    let flags = vec![
        ("Plugins".to_string(), "Banner".to_string(), "0".to_string(), true),
        ("Plugins".to_string(), "Banner".to_string(), S2.to_string(), false),
    ];
    let snapshot = build_snapshot(&kinds, &records, &flags);
    assert_eq!(snapshot.all().len(), 1, "only the intact active version is served");
    let (s1, s2) = (StoreId::root(), StoreId::parse(S2).unwrap());
    assert!(snapshot.is_enabled(ExtensionGroup::Plugins, "Banner", &s1));
    assert!(!snapshot.is_enabled(ExtensionGroup::Plugins, "Banner", &s2));
    assert!(snapshot.plugin("Banner", &s1).is_some() && snapshot.plugin("Banner", &s2).is_none());
    assert!(snapshot.template("Banner").is_none());
    let menu = snapshot.menu(&s1);
    assert_eq!(menu.len(), 1);
    assert_eq!(menu[0].key, "ext.Banner.settings");
    assert_eq!(menu[0].path.as_deref(), Some("ext/Banner/config"));
    assert_eq!(menu[0].parent.as_deref(), Some("extension"));
    assert!(snapshot.menu(&s2).is_empty());
    let partials = snapshot.partials(&s1);
    assert_eq!(
        (partials[0].kind.as_str(), partials[0].name.as_str()),
        ("blocks", "top")
    );
    let texts: Vec<_> = texts_of(&snapshot)
        .into_iter()
        .map(|e| (e.locale, e.key, e.text))
        .collect();
    assert_eq!(
        texts,
        [("en".to_string(), "ext.Banner.label".to_string(), "Hi".to_string())],
        "only its own texts, of readable files named after a language"
    );
    let csp = snapshot.csp(&s1);
    assert!(csp.scripts);
    assert_eq!(csp.origins, ["https://cdn.example.com"]);
    assert_eq!(snapshot.csp(&s2), super::active::CspNeeds::default());
    let off = build_snapshot(&kinds, &records[..1], &[]);
    assert!(!off.is_enabled(ExtensionGroup::Plugins, "Banner", &s1));
    assert!(texts_of(&off).is_empty());
}

/// A test capability at version 3.
struct Greeting;

/// Its provider.
trait Greeter: Send + Sync {
    fn hello(&self) -> String;
}

struct English;

impl Greeter for English {
    fn hello(&self) -> String {
        "hello".into()
    }
}

impl Capability for Greeting {
    const NAME: &'static str = "greeting";
    const VERSION: u32 = 3;
    type Provider = dyn Greeter;

    fn readiness(provider: Arc<dyn Greeter>, _store: StoreId) -> super::kinds::KindFuture<'static, Readiness> {
        Box::pin(async move {
            match provider.hello().as_str() {
                "hello" => Readiness::Ok,
                _ => panic!("unexpected greeting"),
            }
        })
    }
}

/// A provider registration.
fn provider(id: &str, owner: ProviderOwner, version: u32, order: i32) -> RegisteredProvider<Greeting> {
    RegisteredProvider {
        id: id.into(),
        owner,
        spec_version: version,
        order,
        provider: Arc::new(English),
    }
}

#[test]
fn providers_register_at_n_or_n_minus_one_and_follow_the_running_extensions() {
    let mut registry = CapabilityRegistry::<Greeting>::default();
    registry.register(provider("core", ProviderOwner::Core, 3, 5)).unwrap();
    let owner = ProviderOwner::Extension {
        group: ExtensionGroup::Plugins,
        key: "Banner".into(),
    };
    registry.register(provider("banner", owner, 2, 1)).unwrap();
    assert!(matches!(
        registry.register(provider("old", ProviderOwner::Core, 1, 0)),
        Err(CapabilityError::UnsupportedVersion { got: 1, .. })
    ));
    assert!(matches!(
        registry.register(provider("core", ProviderOwner::Core, 3, 0)),
        Err(CapabilityError::Duplicate { .. })
    ));
    assert_eq!(
        registry.all().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["banner", "core"]
    );
    assert!(format!("{registry:?}").contains("greeting"));
    let store = StoreId::root();
    let empty = super::active::ActiveSnapshot::default();
    let for_store: Vec<_> = registry
        .providers_for(&store, &empty)
        .into_iter()
        .map(|p| p.id)
        .collect();
    assert_eq!(for_store, ["core"]);
    assert_eq!(registry.clone().all().len(), 2);
    assert!(CapabilityRegistry::<Greeting>::accepts(3) && !CapabilityRegistry::<Greeting>::accepts(4));
}

#[test]
fn the_catalog_lists_every_tier_with_its_state() {
    let storage = Temp::new();
    install(storage.path(), "Banner", "1.0", &plugin_manifest("Banner", "1.0"));
    install(storage.path(), "Local", "0.9", &plugin_manifest("Local", "0.9"));
    let records = vec![
        record("Plugins", "Banner", "declarative", Some("1.0"), None),
        record("Plugins", "Ghost", "declarative", Some("1.0"), None),
    ];
    let flags = vec![("Plugins".to_string(), "Banner".to_string(), "0".to_string(), true)];
    let entries = package_entries(ExtensionGroup::Plugins, &scan_storage(storage.path()), &records, &flags);
    let by_key = |key: &str| entries.iter().find(|e| e.key == key).unwrap();
    assert_eq!(by_key("Banner").presence, Some(Presence::Installed));
    assert!(by_key("Banner").enabled && by_key("Banner").store_scoped);
    assert_eq!(by_key("Banner").permissions, ["admin.menu"]);
    assert_eq!(by_key("Local").presence, Some(Presence::LocalOnly));
    assert_eq!(by_key("Ghost").presence, Some(Presence::Orphan));
    assert_eq!(by_key("Banner").limits, "plugin.tier.declarative.limits");
    assert_eq!(by_key("Banner").config_group, "Other");
    let counts = group_counts(&entries);
    assert_eq!(counts.first(), Some(&("Payment", 0)));
    assert_eq!(counts.last(), Some(&("Other", 3)));
    let manifest = r#"{"manifestVersion":1,"platforms":["rust"],"tier":"bundled","configGroup":"Plugins",
        "configKey":"AddressVN","configCode":"Shipping","name":"Address VN","version":"0.3.0","licensed":true,
        "capabilities":[{"name":"address","version":1}]}"#;
    let declared = BundledPlugins::new(vec![BundledPlugin::from_manifest(manifest)]).expect("bundled");
    let on = vec![("Plugins".to_string(), "AddressVN".to_string(), "0".to_string(), true)];
    let bundled = bundled_entries(&declared, &on);
    assert_eq!((bundled[0].tier_label.as_str(), bundled[0].manageable), ("P4", true));
    assert!(bundled[0].enabled && bundled[0].licensed);
    assert_eq!(bundled[0].active_version.as_deref(), Some("0.3.0"));
    assert!(!bundled_entries(&declared, &[])[0].enabled, "off until turned on");
}
