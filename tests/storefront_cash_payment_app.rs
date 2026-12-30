//! Feature-Test (app level): the S-Cart binary carries cash on delivery — listed off as it ships, so a new shop offers no
//! payment method until its owner turns one on; a store where it is off does not offer it. Its settings screen exists
//! only while it is on, shows the payment checks and saves the note the shopper reads.
// @aidlc-unit storefront
// @aidlc-story US-cash-payment-per-store-config
// @aidlc-story US-cash-payment-config-readiness
// @aidlc-story US-LW-checkout-payment-note
// @aidlc-adr ADR-storefront-checkout-payment-methods

use gp247_cash_payment::CONFIG_KEY;
use gp247_core::admin_shell::AdminUser;
use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::catalog::catalog;
use gp247_core::plugin_manager::application::lifecycle::ExtensionLifecycle;
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::testing::assert_test_database;
use gp247_shop::payment::CheckoutFacts;
use gp247_shop::payment_request::application::gateways::CheckoutMethod;
use gp247_shop::payment_request::application::service::PaymentContext;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const OTHER: &str = "STO-01JFAKE0000000000000000002";
const SETTINGS: &str = "/gp247_admin/cash-payment/config";

fn create_app() -> Application {
    app::testing::configure().create()
}

async fn lifecycle() -> laravel::prelude::Inject<ExtensionLifecycle> {
    laravel::resolve::<ExtensionLifecycle>().await.expect("lifecycle")
}

async fn turn(store: Option<&str>, on: bool) {
    let store = store.map(|id| StoreId::parse(id).expect("store"));
    lifecycle()
        .await
        .set_enabled(ExtensionGroup::Plugins, CONFIG_KEY, store.as_ref(), on, &Actor::cli())
        .await
        .expect("turn");
}

/// The payment methods the checkout of `store` offers.
async fn offered(store: &str) -> Vec<CheckoutMethod> {
    let context = PaymentContext::load().await.expect("context");
    let facts = CheckoutFacts {
        store_id: store.into(),
        currency: "USD".into(),
        total: 10.into(),
        country: "US".into(),
    };
    context.gateways.checkout_methods(&facts, &context.snapshot).await
}

#[laravel::test(app = create_app)]
async fn cash_on_delivery_ships_off_and_is_offered_once_turned_on(_app: Application) {
    assert_test_database().await;
    let entries = catalog(lifecycle().await.active(), Some(ExtensionGroup::Plugins))
        .await
        .expect("catalog");
    let entry = entries.iter().find(|entry| entry.key == CONFIG_KEY).expect("listed");
    assert_eq!((entry.tier_label.as_str(), entry.enabled), ("P4", false));
    assert!(offered("1").await.is_empty(), "off as it ships");

    turn(None, true).await;
    let methods = offered("1").await;
    assert_eq!(methods.len(), 1);
    assert_eq!(methods[0].key, CONFIG_KEY);
    assert!(methods[0].offline && !methods[0].note.is_empty());

    turn(Some(OTHER), false).await;
    assert!(offered(OTHER).await.is_empty(), "a store may do without");
    assert_eq!(offered("1").await.len(), 1);
}

/// An administrator holding the `administrator` role.
async fn administrator() -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role("owner", "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
    admin
}

#[laravel::test(app = create_app)]
async fn the_owner_writes_the_note_the_shopper_reads(app: Application) {
    assert_test_database().await;
    let owner = administrator().await;
    app.get(SETTINGS).acting_as(&owner).await.assert_not_found();

    turn(None, true).await;
    let page = app.get(SETTINGS).acting_as(&owner).await.assert_ok().assert_inertia();
    assert_eq!(page.page().component, "shop::shipping/ProviderSettings");
    assert!(
        !page.page().props["readiness"].as_array().expect("checks").is_empty(),
        "what still keeps shoppers from paying this way"
    );
    app.post(SETTINGS)
        .acting_as(&owner)
        .json(json!({ "values": { "note": "Exact change, please." } }))
        .await
        .assert_redirect();
    assert_eq!(offered("1").await[0].note, "Exact change, please.");
    app.post(SETTINGS)
        .acting_as(&owner)
        .json(json!({ "values": { "note": "x".repeat(501) } }))
        .await;
    assert_eq!(offered("1").await[0].note, "Exact change, please.");
}
