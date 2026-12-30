//! Feature-Test: payment gateways declare what they can do — the manual gateway is always there, a payer is only
//! offered gateways that collect and that the store can use, and an external service declaring `payment` shows up
//! as a payment method of the store (with refunds only when its manifest says so).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-plugin-manager-external-service-registration

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::domain::model::MANUAL_GATEWAY;
use laravel::testing::prelude::*;
use support::payment::{
    COLLECT_ONLY, FAKE_PAY, LEDGER, SERVICE_KEY, context, create_app, currencies, draft, new_request, nothing,
    with_service,
};

#[laravel::test(app = create_app)]
async fn the_manual_gateway_is_always_running_and_never_offered_to_payers(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;

    let running = ctx.gateways.running(&StoreId::root(), &ctx.snapshot);
    let keys: Vec<&str> = running.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(keys, vec![MANUAL_GATEWAY, FAKE_PAY, COLLECT_ONLY]);
    let manual = &running[0];
    assert!(!manual.collects && !manual.refunds);
    assert!(running[1].collects && running[1].refunds);
    assert!(running[2].collects && !running[2].refunds);

    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "offer")).await;
    let offered = ctx.gateways.collect_gateways(&request.to_domain(), &ctx.snapshot).await;
    assert_eq!(
        offered.iter().map(|g| g.key.as_str()).collect::<Vec<_>>(),
        vec![FAKE_PAY, COLLECT_ONLY]
    );
}

#[laravel::test(app = create_app)]
async fn a_gateway_the_store_cannot_use_is_not_offered(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "unavailable")).await;

    let offered = ctx.gateways.collect_gateways(&request.to_domain(), &ctx.snapshot).await;

    assert!(offered.is_empty(), "both test gateways say the store cannot use them");
}

#[laravel::test(app = create_app)]
async fn an_external_service_declaring_payment_is_a_payment_method_of_the_store(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(with_service(&["collect"])).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "service")).await;

    let offered = ctx.gateways.collect_gateways(&request.to_domain(), &ctx.snapshot).await;
    let service = offered
        .iter()
        .find(|g| g.key == SERVICE_KEY)
        .expect("the service is offered");
    assert!(service.collects);
    assert!(!service.refunds, "the manifest does not declare refunds");

    let refunding = context(with_service(&["collect", "refund"])).await;
    let entry = refunding
        .gateways
        .find(SERVICE_KEY, &StoreId::root(), &refunding.snapshot)
        .expect("running");
    assert!(entry.refunds);
    assert!(
        ctx.gateways.find(SERVICE_KEY, &StoreId::root(), &nothing()).is_none(),
        "not running, not there"
    );
}
