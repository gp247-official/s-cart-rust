//! Address test application: core and shop with test address providers registered the way a plugin crate does —
//! a two-level list provider for VN, a postcode provider for JP, providers failing, panicking or hanging in each
//! call, and one owned by an extension so it runs only where that extension is on.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-story US-shop-address-free-text-fallback

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::{ActiveExtension, ActiveSnapshot};
use gp247_core::plugin_manager::application::capabilities::{ProviderOwner, RegisteredProvider, register_provider};
use gp247_core::plugin_manager::domain::manifest::{Manifest, StoreScope, parse};
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::plugin_manager::domain::version::Version;
use gp247_shop::ShopServiceProvider;
use gp247_shop::address::{
    AddressCapability, AddressComponent, AddressOption, AddressProvider, AddressSchema, AddressSuggestion,
    ComponentInput, ComponentKind, ListsAddressOptions, MatchedComponent, NormalizedAddress, ProviderError,
    ProviderFuture, ResolvesPostcode, SuggestedValue,
};
use gp247_shop::shop_address::application::context::AddressContext;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::testing::prelude::*;

/// A second store, where the test extension is switched off.
pub const OTHER_STORE: &str = "STO-01JFAKE0000000000000000002";

/// Key of the extension owning [`EXTENSION_PROVIDER`].
pub const EXTENSION_KEY: &str = "FakeLaos";

/// Provider owned by an extension (serves LA).
pub const EXTENSION_PROVIDER: &str = "FakeLaos";

/// Calls made to the VN list provider, to check caching.
pub static VN_OPTION_CALLS: AtomicUsize = AtomicUsize::new(0);

/// How a test provider behaves in every call after `schema`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Behaviour {
    /// Answers.
    Works,
    /// `schema` itself fails.
    SchemaFails,
    /// Returns an error.
    Fails,
    /// Panics.
    Panics,
    /// Never answers within the time limit.
    Hangs,
}

/// A configurable in-memory provider.
pub struct FakeProvider {
    countries: &'static [&'static str],
    behaviour: Behaviour,
    lists: bool,
    lookups: bool,
}

fn vn_schema() -> AddressSchema {
    AddressSchema {
        country: "VN".into(),
        data_version: "test-1".into(),
        components: vec![
            AddressComponent::new("province", "test.address.province", ComponentKind::List),
            AddressComponent::new("ward", "test.address.ward", ComponentKind::List).under("province"),
        ],
        default_mapping: BTreeMap::from([
            ("city".to_string(), "province".to_string()),
            ("ward".to_string(), "ward".to_string()),
        ]),
        default_editable: Vec::new(),
    }
}

fn jp_schema() -> AddressSchema {
    AddressSchema {
        country: "JP".into(),
        data_version: "test-jp".into(),
        components: vec![
            AddressComponent::new("postcode", "test.address.postcode", ComponentKind::Lookup),
            AddressComponent::new("prefecture", "test.address.prefecture", ComponentKind::List),
            AddressComponent::new("town", "test.address.town", ComponentKind::Derived),
        ],
        default_mapping: BTreeMap::from([
            ("postcode".to_string(), "postcode".to_string()),
            ("city".to_string(), "prefecture".to_string()),
            ("address2".to_string(), "town".to_string()),
        ]),
        default_editable: vec!["address2".into()],
    }
}

fn generic_schema(country: &str) -> AddressSchema {
    AddressSchema {
        country: country.into(),
        ..vn_schema()
    }
}

const PROVINCES: [(&str, &str); 2] = [("01", "Thành phố Hà Nội"), ("79", "Thành phố Hồ Chí Minh")];
const WARDS: [(&str, &str, &str); 3] = [
    ("01", "00004", "Phường Ba Đình"),
    ("01", "00008", "Phường Ngọc Hà"),
    ("79", "26734", "Phường Sài Gòn"),
];

fn unit_by(code: Option<&str>, name: Option<&str>, units: &[(&str, &str)]) -> Option<MatchedComponent> {
    units
        .iter()
        .find(|(c, n)| {
            code.is_some_and(|code| code == *c)
                || (code.is_none() && name.is_some_and(|name| name.to_lowercase() == n.to_lowercase()))
        })
        .map(|(c, n)| MatchedComponent {
            code: (*c).into(),
            name: (*n).into(),
        })
}

impl FakeProvider {
    fn fail<T: Send + 'static>(&self) -> Option<ProviderFuture<'static, T>> {
        match self.behaviour {
            Behaviour::Works | Behaviour::SchemaFails => None,
            Behaviour::Fails => Some(Box::pin(async { Err(ProviderError("test failure".into())) })),
            Behaviour::Panics => Some(Box::pin(async { panic!("test provider panics") })),
            Behaviour::Hangs => Some(Box::pin(async {
                laravel::task::sleep(laravel::time::ExactDuration::from(std::time::Duration::from_secs(30))).await;
                Err(ProviderError("too late".into()))
            })),
        }
    }

    fn normalize_now(&self, country: &str, components: &BTreeMap<String, ComponentInput>) -> NormalizedAddress {
        let mut out = NormalizedAddress::default();
        if country == "JP" {
            if let Some(zip) = components.get("postcode").and_then(|p| p.name.clone()) {
                if zip == "100-0001" {
                    out.components.insert(
                        "postcode".into(),
                        MatchedComponent {
                            code: "1000001".into(),
                            name: zip,
                        },
                    );
                } else if zip.starts_with('9') {
                    out.errors.insert("postcode".into(), "test.address.zip_refused".into());
                }
            }
            if let Some(town) = components.get("town") {
                let _ = town;
                out.components.insert(
                    "town".into(),
                    MatchedComponent {
                        code: "T1".into(),
                        name: "Chiyoda".into(),
                    },
                );
            }
            return out;
        }
        let province = components
            .get("province")
            .and_then(|p| unit_by(p.code.as_deref(), p.name.as_deref(), &PROVINCES));
        if let Some(p) = &province {
            out.components.insert("province".into(), p.clone());
        }
        if let Some(ward) = components.get("ward") {
            let wards: Vec<(&str, &str)> = WARDS
                .iter()
                .filter(|(p, _, _)| province.as_ref().is_some_and(|m| m.code == *p))
                .map(|(_, c, n)| (*c, *n))
                .collect();
            match unit_by(ward.code.as_deref(), ward.name.as_deref(), &wards) {
                Some(m) => {
                    out.components.insert("ward".into(), m);
                }
                None => {
                    out.errors.insert("ward".into(), "test.address.unknown_ward".into());
                }
            }
        }
        out
    }
}

impl AddressProvider for FakeProvider {
    fn countries(&self) -> &[&'static str] {
        self.countries
    }

    fn schema<'a>(&'a self, country: &'a str) -> ProviderFuture<'a, AddressSchema> {
        if self.behaviour == Behaviour::SchemaFails {
            return Box::pin(async { Err(ProviderError("schema failure".into())) });
        }
        let schema = match country {
            "VN" => vn_schema(),
            "JP" => jp_schema(),
            other => generic_schema(other),
        };
        Box::pin(async move { Ok(schema) })
    }

    fn normalize<'a>(
        &'a self,
        country: &'a str,
        components: &'a BTreeMap<String, ComponentInput>,
        _locale: &'a str,
    ) -> ProviderFuture<'a, NormalizedAddress> {
        if let Some(failure) = self.fail() {
            return failure;
        }
        let answer = self.normalize_now(country, components);
        Box::pin(async move { Ok(answer) })
    }

    fn options(&self) -> Option<&dyn ListsAddressOptions> {
        self.lists.then_some(self as &dyn ListsAddressOptions)
    }

    fn postcode(&self) -> Option<&dyn ResolvesPostcode> {
        self.lookups.then_some(self as &dyn ResolvesPostcode)
    }
}

impl ListsAddressOptions for FakeProvider {
    fn options<'a>(
        &'a self,
        country: &'a str,
        component: &'a str,
        parent: Option<&'a str>,
        _locale: &'a str,
    ) -> ProviderFuture<'a, Vec<AddressOption>> {
        if let Some(failure) = self.fail() {
            return failure;
        }
        if country == "VN" {
            VN_OPTION_CALLS.fetch_add(1, Ordering::SeqCst);
        }
        let option = |c: &str, n: &str| AddressOption {
            code: c.into(),
            name: n.into(),
        };
        let list: Vec<AddressOption> = match (component, parent) {
            ("province", _) => PROVINCES.iter().map(|(c, n)| option(c, n)).collect(),
            ("prefecture", _) => vec![option("13", "東京都")],
            ("ward", Some(p)) => WARDS
                .iter()
                .filter(|(pp, _, _)| *pp == p)
                .map(|(_, c, n)| option(c, n))
                .collect(),
            _ => Vec::new(),
        };
        Box::pin(async move { Ok(list) })
    }
}

impl ResolvesPostcode for FakeProvider {
    fn lookup<'a>(
        &'a self,
        _country: &'a str,
        postcode: &'a str,
        _locale: &'a str,
    ) -> ProviderFuture<'a, Vec<AddressSuggestion>> {
        if let Some(failure) = self.fail() {
            return failure;
        }
        let found = if postcode.replace(['－', '〒'], "-").contains("100") {
            vec![AddressSuggestion {
                components: BTreeMap::from([
                    (
                        "prefecture".to_string(),
                        SuggestedValue {
                            code: Some("13".into()),
                            name: "東京都".into(),
                        },
                    ),
                    (
                        "town".to_string(),
                        SuggestedValue {
                            code: None,
                            name: "千代田".into(),
                        },
                    ),
                ]),
            }]
        } else {
            Vec::new()
        };
        Box::pin(async move { Ok(found) })
    }
}

fn entry(id: &str, owner: ProviderOwner, provider: FakeProvider) -> RegisteredProvider<AddressCapability> {
    RegisteredProvider {
        id: id.to_string(),
        owner,
        spec_version: 1,
        order: 0,
        provider: Arc::new(provider),
    }
}

fn fake(countries: &'static [&'static str], behaviour: Behaviour, lists: bool, lookups: bool) -> FakeProvider {
    FakeProvider {
        countries,
        behaviour,
        lists,
        lookups,
    }
}

/// Registers the test providers like a plugin crate does.
pub struct TestAddressProviders;

impl ServiceProvider for TestAddressProviders {
    fn config(&self, config: &mut Config, _env: &Env) {
        let core = || ProviderOwner::Core;
        let all = [
            entry("FakeVN", core(), fake(&["VN"], Behaviour::Works, true, false)),
            entry("FakeJP", core(), fake(&["JP"], Behaviour::Works, true, true)),
            entry(
                "BrokenSchema",
                core(),
                fake(&["TH"], Behaviour::SchemaFails, true, true),
            ),
            entry("BrokenCalls", core(), fake(&["KR"], Behaviour::Fails, true, true)),
            entry("PanicCalls", core(), fake(&["SG"], Behaviour::Panics, true, true)),
            entry("SlowCalls", core(), fake(&["MY"], Behaviour::Hangs, true, true)),
            entry("ZetaCN", core(), fake(&["CN"], Behaviour::Works, true, false)),
            entry("AlphaCN", core(), fake(&["CN"], Behaviour::Works, true, false)),
            entry(
                EXTENSION_PROVIDER,
                ProviderOwner::Extension {
                    group: ExtensionGroup::Plugins,
                    key: EXTENSION_KEY.into(),
                },
                fake(&["LA"], Behaviour::Works, true, false),
            ),
        ];
        for provider in all {
            register_provider(config, provider).expect("test provider registers");
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The address test application.
pub fn configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(TestAddressProviders);
            providers.add(ShopServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("shop_base", "resources/theme/base/common");
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// The storefront test application (core, front and shop, template storage of its own) with the test providers.
pub fn storefront_create() -> Application {
    let builder = super::storefront::builder().with_providers(|providers| {
        providers.add(TestAddressProviders);
    });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

/// Installs and starts template `key` whose package holds `views` (name, source), signed like a real one.
pub async fn install_template(key: &str, views: &[(&str, &str)]) {
    let package = gp247_core::testing::extensions::scratch_dir("address-template");
    let manifest = serde_json::json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "template", "configGroup": "Templates",
        "configKey": key, "configCode": key, "name": key, "version": "1.0", "auth": "Test",
        "jinja": { "dataMap": "1", "screens": [], "options": [] }
    });
    std::fs::write(package.join("gp247.json"), manifest.to_string()).expect("write manifest");
    for (view, source) in views {
        let file = package.join("views").join(view);
        std::fs::create_dir_all(file.parent().expect("view directory")).expect("create view directory");
        std::fs::write(file, source).expect("write view");
    }
    gp247_core::testing::extensions::install_and_activate(&package)
        .await
        .expect("install the template");
}

/// Sets the template of store `id`, creating its row when it has none.
pub async fn use_template(id: &str, key: &str) {
    // WHY: a store code holds 20 characters, a generated store id 30.
    let code = &id[id.len().saturating_sub(12)..];
    db::query!(
        "INSERT INTO gp247_admin_store (id, code, domain, language, currency, status, template)
         VALUES ({id}, {code}, {id}, 'en', 'USD', 1, {key}) ON CONFLICT (id) DO UPDATE SET template = EXCLUDED.template"
    )
    .insert()
    .await
    .expect("set store template");
}

/// The admin test application with the test address providers.
pub fn admin_configure() -> ApplicationBuilder {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(TestAddressProviders);
            providers.add(ShopServiceProvider);
        })
        .with_views(|views, _| {
            views.namespace("gp247_test", "tests/views");
        })
        .with_auth(|auth, config| {
            gp247_core::admin_shell::admin_auth(auth, config);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(laravel::inertia::middleware(super::admin::TestInertia));
            });
        });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

/// Creates the admin test application with the test address providers.
pub fn admin_create() -> Application {
    admin_configure().create()
}

/// Creates the address test application.
pub fn create() -> Application {
    configure().create()
}

/// Adds the countries tests use to the shop's country list.
pub async fn countries() {
    for (code, name) in [
        ("VN", "Vietnam"),
        ("JP", "Japan"),
        ("TH", "Thailand"),
        ("KR", "Korea"),
        ("SG", "Singapore"),
        ("MY", "Malaysia"),
        ("LA", "Laos"),
        ("US", "United States"),
        ("CN", "China"),
    ] {
        db::query!(
            "INSERT INTO gp247_admin_country (code, name) VALUES ({code}, {name}) ON CONFLICT (code) DO NOTHING"
        )
        .insert()
        .await
        .expect("insert country");
    }
}

/// Stores `value` for `key` on `store` (`"0"` = GLOBAL) and drops the cached configuration.
pub async fn set_config(store: &str, key: &str, value: &str) {
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ('test', 'test', {key}, {value}, 0, {store}, 0, '')
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"
    )
    .insert()
    .await
    .expect("insert config");
    let repository =
        laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
            .await
            .expect("config repository");
    repository
        .invalidate(&StoreId::parse(store).expect("store id"))
        .await
        .expect("invalidate config");
}

/// Shows (and requires when asked) address fields on GLOBAL.
pub async fn show_fields(fields: &[(&str, bool)]) {
    for (field, required) in fields {
        set_config("0", &format!("customer_{field}"), "1").await;
        set_config(
            "0",
            &format!("customer_{field}_required"),
            if *required { "1" } else { "0" },
        )
        .await;
    }
}

/// Context of the root store in Vietnamese with the running extensions of the process.
pub async fn context() -> AddressContext {
    AddressContext::load(&StoreId::root(), Locale::parse("vi").expect("locale"))
        .await
        .expect("address context")
}

/// Manifest of the test extension: a store-scoped bundled plugin.
fn extension_manifest() -> Manifest {
    let json = br#"{"manifestVersion":1,"configGroup":"Plugins","configKey":"FakeLaos","configCode":"Other","version":"1.0.0","tier":"bundled","platforms":["rust"],"storeScope":"store","capabilities":[{"name":"address","version":1}]}"#;
    let manifest = parse(json).expect("test manifest").manifest;
    assert_eq!(manifest.store_scope, StoreScope::Store);
    manifest
}

/// Context of `store` with the test extension switched on (`on`) or absent.
pub async fn context_with_extension(store: &str, on: bool) -> AddressContext {
    let mut extensions = Vec::new();
    if on {
        extensions.push(ActiveExtension {
            group: ExtensionGroup::Plugins,
            key: EXTENSION_KEY.into(),
            tier: Tier::Bundled,
            version: Version::parse("1.0.0").expect("version"),
            path: std::path::PathBuf::new(),
            manifest: Arc::new(extension_manifest()),
            enabled_globally: true,
            store_flags: BTreeMap::from([(OTHER_STORE.to_string(), false)]),
        });
    }
    AddressContext::load_with(
        &StoreId::parse(store).expect("store"),
        Locale::parse("vi").expect("locale"),
        Arc::new(ActiveSnapshot::new(extensions)),
    )
    .await
    .expect("address context")
}
