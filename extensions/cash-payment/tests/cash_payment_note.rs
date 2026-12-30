//! Feature-Test: cash on delivery — one note per store (its own row, else the shared one, else the default), settled
//! outside the site, with no session to open and nothing to refund; it registers for the `CashPayment` extension.
// @aidlc-unit storefront
// @aidlc-story US-cash-payment-per-store-config
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_cash_payment::config::{DEFAULT_NOTE, note};
use gp247_cash_payment::{CONFIG_KEY, CashPaymentServiceProvider, MANIFEST, VERSION, registered_provider};
use gp247_core::CoreServiceProvider;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::testing::assert_test_database;
use gp247_shop::ShopServiceProvider;
use laravel::db;
use laravel::testing::prelude::*;

const STORE: &str = "STO-01JFAKE0000000000000000002";

fn create() -> Application {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
        providers.add(ShopServiceProvider);
        providers.add(CashPaymentServiceProvider);
    });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR")).create()
}

async fn set(store: &str, value: &str) {
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ('CashPayment', 'CashPayment_config', 'note', {value}, 0, {store}, 0, '')
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"
    )
    .insert()
    .await
    .expect("config");
    laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
        .await
        .expect("repository")
        .invalidate(&StoreId::parse(store).expect("store"))
        .await
        .expect("invalidate");
}

/// The shopper reads the note of the store they buy from.
#[laravel::test(app = create)]
async fn each_store_says_what_it_wants_about_cash(_app: Application) {
    assert_test_database().await;
    let gateway = registered_provider().provider;
    assert_eq!(gateway.checkout_info(STORE).await.note, DEFAULT_NOTE);
    set("0", "Cash or card at the door.").await;
    assert_eq!(note(STORE).await.unwrap(), "Cash or card at the door.");
    set(STORE, "  Exact change, please. ").await;
    assert_eq!(gateway.checkout_info(STORE).await.note, "Exact change, please.");
    assert_eq!(note("1").await.unwrap(), "Cash or card at the door.");
    set(STORE, "").await;
    assert_eq!(note(STORE).await.unwrap(), "", "a store may say nothing");
}

/// Cash is settled outside the site and belongs to the extension that turns it on.
#[laravel::test(app = create)]
async fn cash_opens_no_session_and_belongs_to_its_plugin(_app: Application) {
    let registered = registered_provider();
    assert_eq!(registered.provider.key(), CONFIG_KEY);
    assert!(registered.provider.settles_offline());
    assert!(registered.provider.collector().is_none());
    assert!(matches!(
        registered.owner,
        ProviderOwner::Extension { group: ExtensionGroup::Plugins, key } if key == CONFIG_KEY
    ));
    let manifest = parse(MANIFEST).expect("manifest").manifest;
    assert_eq!((manifest.tier, manifest.key.as_str()), (Tier::Bundled, CONFIG_KEY));
    assert_eq!(manifest.version.to_string(), VERSION);
    assert_eq!(manifest.capabilities[0].name, "payment");
}
