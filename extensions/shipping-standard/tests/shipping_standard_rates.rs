//! Feature-Test: the flat-rate carrier quotes the fee of the store (its own row, else GLOBAL, else the default), free
//! from the store's threshold, in the base currency; it registers for the `ShippingStandard` extension and offers
//! nothing but quotes.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-bundled-standard-provider

use std::str::FromStr;

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::capabilities::ProviderOwner;
use gp247_core::plugin_manager::domain::manifest::parse;
use gp247_core::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use gp247_core::testing::assert_test_database;
use gp247_shipping_standard::{CONFIG_KEY, MANIFEST, ShippingStandardServiceProvider, registered_provider};
use gp247_shop::ShopServiceProvider;
use gp247_shop::shipping::{Money, RateRequest, ShippingAddress};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;

const STORE: &str = "STO-01JFAKE0000000000000000002";

fn configure() -> ApplicationBuilder {
    let builder = Application::configure().with_providers(|providers| {
        providers.add(CoreServiceProvider);
        providers.add(ShopServiceProvider);
        providers.add(ShippingStandardServiceProvider);
    });
    gp247_core::testing::guarded_application(builder, env!("CARGO_MANIFEST_DIR"))
}

fn create() -> Application {
    configure().create()
}

async fn set(store: &str, key: &str, value: &str) {
    db::query!(
        "INSERT INTO gp247_admin_config (\"group\", code, key, value, security, store_id, sort, detail)
         VALUES ('ShippingStandard', 'ShippingStandard_config', {key}, {value}, 0, {store}, 0, '')
         ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value"
    )
    .insert()
    .await
    .expect("config");
    let repository =
        laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
            .await
            .expect("repository");
    repository
        .invalidate(&StoreId::parse(store).expect("store"))
        .await
        .expect("invalidate");
}

async fn base_currency(code: &str) {
    db::query!(
        "INSERT INTO gp247_shop_currency (name, code, symbol, exchange_rate, precision, status, is_base, sort)
         SELECT {code}, {code}, {code}, 1, 2, 1, 1, 0 WHERE NOT EXISTS (SELECT 1 FROM gp247_shop_currency WHERE code = {code}::text)"
    )
    .insert()
    .await
    .expect("currency");
}

fn ask(store: &str, declared: &str) -> RateRequest {
    RateRequest {
        store_id: store.into(),
        origin: ShippingAddress::default(),
        destination: ShippingAddress::default(),
        items: Vec::new(),
        declared_value: Money::parse(declared, "USD"),
        cod_amount: None,
        payment_method: String::new(),
    }
}

fn d(text: &str) -> Decimal {
    Decimal::from_str(text).expect("decimal")
}

#[test]
fn the_plugin_is_a_bundled_shipping_provider_that_only_quotes() {
    let manifest = parse(MANIFEST).expect("manifest").manifest;
    assert_eq!((manifest.tier, manifest.key.as_str()), (Tier::Bundled, CONFIG_KEY));
    assert_eq!(manifest.capabilities[0].name, "shipping");
    let registered = registered_provider();
    assert_eq!(
        registered.owner,
        ProviderOwner::Extension {
            group: ExtensionGroup::Plugins,
            key: CONFIG_KEY.into()
        }
    );
    let provider = registered.provider;
    assert!(provider.shipments().is_none() && provider.tracking().is_none() && !provider.supports_cod());
    assert!(provider.settings_path().is_some());
}

#[laravel::test(app = create)]
async fn the_fee_of_the_store_applies_below_the_threshold_and_falls_back_to_global(_app: Application) {
    assert_test_database().await;
    base_currency("USD").await;
    let provider = registered_provider().provider;

    let defaults = provider.rates(&ask("1", "300")).await.expect("rates");
    assert_eq!(defaults.rates[0].amount, Money::new(d("20"), "USD"), "the default fee");

    set("0", "fee", "15").await;
    set("0", "shipping_free", "200").await;
    set(STORE, "fee", "9.5").await;
    let global = provider.rates(&ask("1", "100")).await.expect("rates");
    assert_eq!(global.rates[0].amount.amount, d("15"));
    let own = provider.rates(&ask(STORE, "100")).await.expect("rates");
    assert_eq!(own.rates[0].amount.amount, d("9.5"), "the store row wins");
    let free = provider.rates(&ask(STORE, "200")).await.expect("rates");
    assert_eq!(
        free.rates[0].amount.amount,
        d("0"),
        "from the threshold shipping is free"
    );
    assert_eq!(free.rates[0].amount.currency, "USD", "in the base currency");
}
