//! Feature-Test: an administrator refunds all or part of a collection through the gateway that collected it — never
//! more than what is left of that collection, never money recorded by hand, nothing recorded when the gateway
//! refuses; the refund lowers what the request has settled and tells the purpose owner.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-refund

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::gateway_flow::refund_via_gateway;
use gp247_shop::payment_request::application::ledger::{ManualEntry, MovementInput, record_manual, record_movement};
use gp247_shop::payment_request::application::records::{MovementRow, RequestRow, movements_of};
use gp247_shop::payment_request::application::service::PaymentContext;
use gp247_shop::payment_request::domain::model::{MovementMethod, MovementType};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::Map;
use support::payment::{
    COLLECT_ONLY, FAKE_PAY, LEDGER, calls, context, create_app, currencies, draft, new_request, nothing, owner_rows,
    reload,
};

/// A collection of `amount` the gateway `gateway` confirmed for `request`.
async fn collected(ctx: &PaymentContext, request: &RequestRow, gateway: &str, amount: &str) -> MovementRow {
    let input = MovementInput {
        kind: Some(MovementType::Collect),
        amount: amount.parse().unwrap(),
        gateway: gateway.into(),
        gateway_ref: Some(format!("pi_{}_{gateway}", request.id)),
        method: MovementMethod::Gateway,
        reference: None,
        paid_at: None,
        admin_id: None,
        note: None,
        metadata: Map::new(),
        confirmed: true,
        refund_of: None,
    };
    record_movement(ctx, request.id, &input).await.unwrap().unwrap()
}

#[laravel::test(app = create_app)]
async fn a_collection_is_refunded_in_parts_through_its_gateway(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "refund-parts")).await;
    let paid = collected(&ctx, &request, FAKE_PAY, "80").await;

    let first = refund_via_gateway(&ctx, &request, paid.id, "30", "admin-1")
        .await
        .unwrap()
        .unwrap();
    let second = refund_via_gateway(&ctx, &request, paid.id, "50", "admin-1")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(first.kind, "refund");
    assert!(
        first
            .gateway_ref
            .as_deref()
            .unwrap_or_default()
            .starts_with("re_refund-parts_gp247-payreq-refund-")
    );
    assert_ne!(
        first.gateway_ref, second.gateway_ref,
        "each refund has its own idempotency key"
    );
    assert!(
        first
            .metadata
            .as_deref()
            .unwrap_or_default()
            .contains(&format!("\"refund_of\":{}", paid.id))
    );
    assert_eq!(first.admin_id.as_deref(), Some("admin-1"));
    let after = reload(request.id).await;
    assert_eq!(after.settled_amount, Decimal::from(0));
    assert_eq!(after.status, "open");
    assert_eq!(owner_rows().await.iter().filter(|(_, k)| k == "reversed").count(), 2);

    let more = refund_via_gateway(&ctx, &request, paid.id, "0.01", "admin-1")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(more[0].rule, PaymentRule::RefundTooLarge);
    assert_eq!(
        calls("refund-parts", "refund"),
        2,
        "the gateway is not asked beyond what is left"
    );
}

#[laravel::test(app = create_app)]
async fn money_by_hand_or_through_a_gateway_that_cannot_refund_has_no_refund(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "no-refund")).await;
    let by_hand = record_manual(
        &ctx,
        &request,
        &ManualEntry {
            amount: "10".into(),
            ..ManualEntry::default()
        },
        "a",
    )
    .await
    .unwrap()
    .unwrap();
    let other = collected(&ctx, &request, COLLECT_ONLY, "10").await;

    for movement in [by_hand.id, other.id] {
        let refused = refund_via_gateway(&ctx, &request, movement, "5", "a")
            .await
            .unwrap()
            .unwrap_err();
        assert_eq!(refused[0].rule, PaymentRule::NotRefundable);
    }
    let unknown = refund_via_gateway(&ctx, &request, 999_999, "5", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(unknown[0].rule, PaymentRule::NotRefundable);
    assert_eq!(calls("no-refund", "refund"), 0);
}

#[laravel::test(app = create_app)]
async fn nothing_is_recorded_when_the_gateway_refuses_the_refund(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "fail-refund")).await;
    let paid = collected(&ctx, &request, FAKE_PAY, "50").await;

    let refused = refund_via_gateway(&ctx, &request, paid.id, "20", "a")
        .await
        .unwrap()
        .unwrap_err();

    assert_eq!(refused[0].rule, PaymentRule::GatewayUnavailable);
    assert_eq!(movements_of(request.id).await.unwrap().len(), 1);
    assert_eq!(reload(request.id).await.settled_amount, Decimal::from(50));
}

#[laravel::test(app = create_app)]
async fn two_refunds_of_one_collection_at_the_same_time_never_give_back_more_than_was_paid(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "refund-race")).await;
    let paid = collected(&ctx, &request, FAKE_PAY, "80").await;

    let (a, b) = (ctx.clone(), ctx.clone());
    let (ra, rb) = (request.clone(), request.clone());
    let id = paid.id;
    let first = laravel::task::spawn(async move { refund_via_gateway(&a, &ra, id, "50", "a").await });
    let second = laravel::task::spawn(async move { refund_via_gateway(&b, &rb, id, "50", "b").await });
    let outcomes = [first.await.unwrap().unwrap(), second.await.unwrap().unwrap()];

    assert_eq!(
        outcomes.iter().filter(|o| o.is_ok()).count(),
        1,
        "only one refund of 50 fits in 80"
    );
    assert_eq!(calls("refund-race", "refund"), 1, "the gateway was asked once");
    assert_eq!(reload(request.id).await.settled_amount, Decimal::from(30));
}
