//! Feature-Test: an external payment service is a gateway like any other — the payer is sent to the session it opens
//! for what is still owed, refunds go through it with the core's idempotency key, every call is signed, and a refusal
//! records nothing. One that leaves its calls unanswered is hidden like any failing service.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-story US-plugin-manager-external-service-registration

mod support;

use std::sync::atomic::Ordering;

use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::lifecycle;
use gp247_shop::payment_request::application::gateway_flow::{issue_link, refund_via_gateway, start_collect};
use gp247_shop::payment_request::application::ledger::{MovementInput, record_movement};
use gp247_shop::payment_request::application::public_link::LinkCipher;
use gp247_shop::payment_request::application::records::movements_of;
use gp247_shop::payment_request::domain::model::{MovementMethod, MovementType};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::testing::prelude::*;
use serde_json::Map;
use support::payment::{
    LEDGER, SERVICE_KEY, context, create_app_with_key, create_app_with_plugin_storage, currencies, draft, new_request,
    reload, with_service,
};
use support::payment_service::{FakePaymentService, SERVICE_NAME, fake, manifest, shared_key};
use support::silent_service::SilentService;

/// Money the service collected and confirmed.
fn collected_by_the_service(amount: &str, reference: &str) -> MovementInput {
    MovementInput {
        kind: Some(MovementType::Collect),
        amount: amount.parse().unwrap(),
        gateway: SERVICE_KEY.into(),
        gateway_ref: Some(reference.into()),
        method: MovementMethod::Gateway,
        reference: None,
        paid_at: None,
        admin_id: None,
        note: None,
        metadata: Map::new(),
        confirmed: true,
        refund_of: None,
    }
}

#[laravel::test(app = create_app_with_key)]
async fn the_payer_is_sent_to_the_session_the_service_opens_for_what_is_owed(_app: Application) {
    assert_test_database().await;
    currencies().await;
    shared_key(SERVICE_KEY).await;
    let service = FakePaymentService::new();
    let _http = fake(&service);
    let ctx = context(with_service(&["collect"])).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "150000", "VND", "svc-collect")).await;

    let opened = start_collect(&ctx, &request, SERVICE_KEY, "https://shop.example/pay/tok")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        opened.redirect_url,
        format!("https://pay.example/checkout/cs_{}", request.id)
    );
    let body = service
        .bodies("/payment/collect")
        .pop()
        .expect("one signed collect call");
    assert_eq!(body["amount"], "150000", "money travels as a decimal string");
    assert_eq!(body["currency"], "VND");
    assert_eq!(body["return_url"], "https://shop.example/pay/tok");
    assert!(
        body["idempotency_key"]
            .as_str()
            .unwrap_or_default()
            .starts_with(&format!("gp247-payreq-{}-150000-VND-", request.id))
    );
    let after = reload(request.id).await;
    assert_eq!(after.gateway.as_deref(), Some(SERVICE_KEY));
    assert_eq!(after.gateway_ref, Some(format!("cs_{}", request.id)));
    assert_eq!(after.status, "open", "no money until the service confirms it");
}

#[laravel::test(app = create_app_with_key)]
async fn a_service_refusing_to_open_a_session_changes_nothing(_app: Application) {
    assert_test_database().await;
    currencies().await;
    shared_key(SERVICE_KEY).await;
    let service = FakePaymentService::new();
    service.status.store(422, Ordering::SeqCst);
    let _http = fake(&service);
    let ctx = context(with_service(&["collect"])).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "10", "USD", "svc-refuse")).await;

    let refused = start_collect(&ctx, &request, SERVICE_KEY, "https://shop.example/pay/t")
        .await
        .unwrap();

    assert_eq!(refused.unwrap_err(), PaymentRule::GatewayUnavailable);
    assert_eq!(reload(request.id).await.gateway, None);
    let manual = start_collect(&ctx, &request, "manual", "https://shop.example/pay/t")
        .await
        .unwrap();
    assert_eq!(
        manual.unwrap_err(),
        PaymentRule::GatewayUnavailable,
        "money by hand never opens a session"
    );
}

#[laravel::test(app = create_app_with_key)]
async fn a_collection_of_the_service_is_refunded_through_it(_app: Application) {
    assert_test_database().await;
    currencies().await;
    shared_key(SERVICE_KEY).await;
    let service = FakePaymentService::new();
    let _http = fake(&service);
    let ctx = context(with_service(&["collect", "refund"])).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "svc-refund")).await;
    let paid = collected_by_the_service("100", "cap_svc");
    let paid = record_movement(&ctx, request.id, &paid).await.unwrap().unwrap();

    let refund = refund_via_gateway(&ctx, &request, paid.id, "25.5", "admin-1")
        .await
        .unwrap()
        .unwrap();

    let body = service.bodies("/payment/refund").pop().expect("one signed refund call");
    assert_eq!(body["collect_ref"], "cap_svc");
    assert_eq!(body["amount"], "25.50");
    assert_eq!(
        refund.gateway_ref,
        Some(format!("re_{}", body["idempotency_key"].as_str().unwrap()))
    );
    assert_eq!(reload(request.id).await.settled_amount, "74.50".parse().unwrap());

    service.status.store(503, Ordering::SeqCst);
    let failed = refund_via_gateway(&ctx, &request, paid.id, "1", "admin-1")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(failed[0].rule, PaymentRule::GatewayUnavailable);
    assert_eq!(movements_of(request.id).await.unwrap().len(), 2);
}

#[laravel::test(app = create_app_with_key)]
async fn a_service_that_does_not_answer_keeps_the_payer_with_it_and_the_same_key_is_used_again(_app: Application) {
    assert_test_database().await;
    currencies().await;
    shared_key(SERVICE_KEY).await;
    let service = FakePaymentService::new();
    service.status.store(503, Ordering::SeqCst);
    let _http = fake(&service);
    let ctx = context(with_service(&["collect"])).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "10", "USD", "svc-silent")).await;

    let silent = start_collect(&ctx, &request, SERVICE_KEY, "https://shop.example/pay/t")
        .await
        .unwrap();
    assert_eq!(silent.unwrap_err(), PaymentRule::GatewayUnavailable);
    let kept = reload(request.id).await;
    assert_eq!(
        kept.gateway.as_deref(),
        Some(SERVICE_KEY),
        "its session may be open: no other gateway is offered"
    );

    service.status.store(200, Ordering::SeqCst);
    start_collect(&ctx, &kept, SERVICE_KEY, "https://shop.example/pay/t")
        .await
        .unwrap()
        .unwrap();
    let keys: Vec<String> = service
        .bodies("/payment/collect")
        .iter()
        .map(|body| body["idempotency_key"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(keys.len() >= 2 && keys.iter().all(|key| *key == keys[0]), "{keys:?}");
}

/// Two payers and an administrator's refund wait for a service that takes their calls and never answers: each is told
/// the gateway is unavailable, each call counts as a failure, and the third hides the service from the next payer.
#[laravel::test(app = create_app_with_plugin_storage)]
async fn a_payment_service_that_leaves_three_calls_unanswered_is_no_longer_offered(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let service = SilentService::start(&manifest(SERVICE_KEY));
    service.register(SERVICE_KEY).await;
    let ctx = context(lifecycle().await.active().current().await).await;
    let first = new_request(&ctx, &draft(LEDGER, "in", "10", "USD", "svc-hang-1")).await;
    let second = new_request(&ctx, &draft(LEDGER, "in", "20", "USD", "svc-hang-2")).await;
    let paid = new_request(&ctx, &draft(LEDGER, "in", "30", "USD", "svc-hang-3")).await;
    let next = new_request(&ctx, &draft(LEDGER, "in", "40", "USD", "svc-hang-4")).await;
    let collected = record_movement(&ctx, paid.id, &collected_by_the_service("30", "cap_hang"))
        .await
        .unwrap()
        .unwrap();
    let link = "https://shop.example/pay/t";

    // WHY one after the other: the test runs in one transaction, so only the waiting may overlap.
    let (one, two, refund) = tokio::join!(
        start_collect(&ctx, &first, SERVICE_KEY, link),
        async {
            service.received(1).await;
            start_collect(&ctx, &second, SERVICE_KEY, link).await
        },
        async {
            service.received(2).await;
            refund_via_gateway(&ctx, &paid, collected.id, "5", "admin-1").await
        },
    );

    assert_eq!(one.unwrap().unwrap_err(), PaymentRule::GatewayUnavailable);
    assert_eq!(two.unwrap().unwrap_err(), PaymentRule::GatewayUnavailable);
    assert_eq!(refund.unwrap().unwrap_err()[0].rule, PaymentRule::GatewayUnavailable);
    assert_eq!(
        service.asked(),
        ["/payment/collect", "/payment/collect", "/payment/refund"]
    );
    let after = context(lifecycle().await.active().current().await).await;
    let offered = after
        .gateways
        .collect_gateways(&next.to_domain(), &after.snapshot)
        .await;
    assert!(
        offered.iter().all(|gateway| gateway.key != SERVICE_KEY),
        "three unanswered calls hide the service"
    );
    let refused = start_collect(&after, &next, SERVICE_KEY, link).await.unwrap();
    assert_eq!(refused.unwrap_err(), PaymentRule::GatewayUnavailable);
    assert_eq!(service.asked().len(), 3, "a hidden service is not called");
}

/// The payer chooses the service by the name its approved manifest gives, not by its technical key.
#[laravel::test(app = create_app_with_plugin_storage)]
async fn the_payer_reads_the_name_of_the_service(app: Application) {
    assert_test_database().await;
    currencies().await;
    let service = SilentService::start(&manifest(SERVICE_KEY));
    service.register(SERVICE_KEY).await;
    let ctx = context(lifecycle().await.active().current().await).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "10", "USD", "svc-name")).await;
    let cipher = laravel::resolve::<LinkCipher>().await.unwrap();
    let token = issue_link(&ctx, &cipher, &request, "admin-1").await.unwrap().unwrap();

    let page = app.get(format!("/pay/{token}")).await;

    page.assert_ok()
        .assert_see(&format!("value=\"{SERVICE_KEY}\""))
        .assert_see(SERVICE_NAME);
}
