//! Feature-Test: crates register providers of a core capability (captcha); a provider owned by an extension
//! is offered only where that extension runs, a provider for a specification outside N / N-1 is refused at
//! start-up, and the core's own providers are always offered.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-per-store-plugin-enable-list
// @aidlc-adr ADR-plugin-manager-capability-registry

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::capabilities::{
    CapabilityRegistry, CaptchaCapability, CaptchaProvider, ProviderOwner, Readiness, RegisteredProvider,
    register_provider,
};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;
use support::extension_packages::{Package, service};

static OUT_OF_RANGE_REFUSED: AtomicBool = AtomicBool::new(false);

/// A captcha that accepts one fixed answer.
struct FixedCaptcha;

impl CaptchaProvider for FixedCaptcha {
    fn verify<'a>(&'a self, response: &'a str, _ip: Option<&'a str>) -> KindFuture<'a, bool> {
        Box::pin(async move { response == "42" })
    }
}

/// A registration of `id` owned by `owner` for specification `version`.
fn captcha(id: &str, owner: ProviderOwner, version: u32) -> RegisteredProvider<CaptchaCapability> {
    RegisteredProvider {
        id: id.to_string(),
        owner,
        spec_version: version,
        order: 0,
        provider: Arc::new(FixedCaptcha),
    }
}

/// A crate registering captcha providers: one of the core, one of the `Banner` extension, one for a
/// specification version the core does not speak.
struct CaptchaCrate;

impl ServiceProvider for CaptchaCrate {
    fn config(&self, config: &mut Config, _env: &Env) {
        let banner = ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: "Banner".into(),
        };
        register_provider(config, captcha("core-captcha", ProviderOwner::Core, 1)).expect("core provider");
        register_provider(config, captcha("banner-captcha", banner.clone(), 0)).expect("N-1 provider");
        if register_provider(config, captcha("future-captcha", banner, 9)).is_err() {
            OUT_OF_RANGE_REFUSED.store(true, Ordering::SeqCst);
        }
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The extension test application with the captcha crate.
fn with_captcha_crate() -> Application {
    support::extension_packages::configure()
        .with_providers(|providers| {
            providers.add(CaptchaCrate);
        })
        .create()
}

/// Ids of the captcha providers offered to `store`.
async fn offered(store: &StoreId) -> Vec<String> {
    let registry = laravel::resolve::<CapabilityRegistry<CaptchaCapability>>()
        .await
        .expect("captcha registry");
    let snapshot = service().await.active().current().await;
    registry
        .providers_for(store, &snapshot)
        .into_iter()
        .map(|p| p.id)
        .collect()
}

/// An extension's provider is offered only where the extension runs; the core's provider always is; a
/// specification outside N / N-1 was refused when the crate registered it.
#[laravel::test(app = with_captcha_crate)]
async fn extension_providers_follow_where_their_extension_runs(_app: Application) {
    assert_test_database().await;
    assert!(
        OUT_OF_RANGE_REFUSED.load(Ordering::SeqCst),
        "a provider for specification 9 was accepted"
    );
    let root = StoreId::root();
    assert_eq!(offered(&root).await, ["core-captcha"]);

    Package::plugin("Banner", "1.0").install().await;
    assert_eq!(
        offered(&root).await,
        ["banner-captcha", "core-captcha"],
        "same order: by id"
    );

    service()
        .await
        .set_enabled(ExtensionGroup::Plugins, "Banner", Some(&root), false, &Actor::cli())
        .await
        .expect("disable in the root store");
    assert_eq!(offered(&root).await, ["core-captcha"]);

    let registry = laravel::resolve::<CapabilityRegistry<CaptchaCapability>>()
        .await
        .expect("captcha registry");
    let snapshot = service().await.active().current().await;
    assert_eq!(
        registry.readiness(&root, &snapshot).await,
        [("core-captcha".to_string(), Readiness::Ok)]
    );
}
