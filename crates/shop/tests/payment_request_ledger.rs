//! Feature-Test: every time real money moves for a payment request it is one movement row — replays and concurrent
//! identical writes record it once, money by hand cannot pass the requested amount, and the request status follows.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-movement-ledger

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::ledger::{ManualEntry, MovementInput, record_manual, record_movement};
use gp247_shop::payment_request::application::records::movements_of;
use gp247_shop::payment_request::domain::model::{MovementMethod, MovementType};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::Map;
use support::payment::{FAKE_PAY, LEDGER, context, create_app, currencies, draft, new_request, nothing, reload};

fn confirmed(reference: &str, amount: &str) -> MovementInput {
    MovementInput {
        kind: Some(MovementType::Collect),
        amount: amount.parse().unwrap(),
        gateway: FAKE_PAY.into(),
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

fn by_hand(amount: &str) -> ManualEntry {
    ManualEntry {
        amount: amount.into(),
        reference: "UNC-001".into(),
        ..ManualEntry::default()
    }
}

#[laravel::test(app = create_app)]
async fn replaying_the_same_gateway_reference_records_the_money_once(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "replay")).await;

    let first = record_movement(&ctx, request.id, &confirmed("pi_1", "100"))
        .await
        .unwrap()
        .unwrap();
    let again = record_movement(&ctx, request.id, &confirmed("pi_1", "100"))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(first.id, again.id);
    assert_eq!(movements_of(request.id).await.unwrap().len(), 1);
    let after = reload(request.id).await;
    assert_eq!(after.settled_amount, Decimal::from(100));
    assert_eq!(after.status, "settled");
    assert_eq!(after.gateway.as_deref(), Some(FAKE_PAY));
}

#[laravel::test(app = create_app)]
async fn two_identical_writes_at_the_same_time_record_the_money_once(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "race")).await;

    let input = confirmed("pi_race", "40");
    let (a, b) = (ctx.clone(), ctx.clone());
    let (ia, ib) = (input.clone(), input.clone());
    let id = request.id;
    let first = laravel::task::spawn(async move { record_movement(&a, id, &ia).await });
    let second = laravel::task::spawn(async move { record_movement(&b, id, &ib).await });
    let (first, second) = (
        first.await.unwrap().unwrap().unwrap(),
        second.await.unwrap().unwrap().unwrap(),
    );

    assert_eq!(first.id, second.id);
    assert_eq!(movements_of(request.id).await.unwrap().len(), 1);
    assert_eq!(reload(request.id).await.settled_amount, Decimal::from(40));
}

#[laravel::test(app = create_app)]
async fn money_by_hand_settles_in_parts_and_cannot_pass_the_requested_amount(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "150000", "VND", "parts")).await;

    record_manual(&ctx, &request, &by_hand("50000"), "admin-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reload(request.id).await.status, "partially_settled");

    let over = record_manual(&ctx, &request, &by_hand("100001"), "admin-1")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(over[0].field, "amount");
    assert_eq!(over[0].rule, PaymentRule::ExceedsOutstanding);

    let rest = record_manual(&ctx, &request, &by_hand("100000"), "admin-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rest.kind, "collect");
    assert_eq!(rest.method, "manual");
    assert_eq!(rest.gateway, "manual");
    assert_eq!(rest.reference.as_deref(), Some("UNC-001"));
    assert_eq!(rest.admin_id.as_deref(), Some("admin-1"));
    let after = reload(request.id).await;
    assert_eq!(after.status, "settled");
    assert_eq!(after.settled_amount, Decimal::from(150_000));
    assert_eq!(after.gateway, None, "money by hand does not set a gateway");
}

#[laravel::test(app = create_app)]
async fn a_payment_request_out_is_settled_by_payouts(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "out", "20", "USD", "payout")).await;

    let paid = record_manual(&ctx, &request, &by_hand("20"), "admin-1")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(paid.kind, "payout");
    assert_eq!(reload(request.id).await.status, "settled");
    let invalid = record_manual(&ctx, &request, &by_hand("abc"), "admin-1")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(invalid[0].rule, PaymentRule::InvalidAmount);
}

#[laravel::test(app = create_app)]
async fn a_gateway_reference_already_used_by_other_money_is_refused_not_replayed(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let first = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "clash-a")).await;
    let second = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "clash-b")).await;
    record_movement(&ctx, first.id, &confirmed("ref-1", "100"))
        .await
        .unwrap()
        .unwrap();

    let other_request = record_movement(&ctx, second.id, &confirmed("ref-1", "100"))
        .await
        .unwrap();
    let mut other_gateway = confirmed("ref-1", "100");
    other_gateway.gateway = "OtherPay".into();
    let other_gateway = record_movement(&ctx, first.id, &other_gateway).await.unwrap();

    assert_eq!(other_request.unwrap_err(), PaymentRule::ReferenceConflict);
    assert_eq!(other_gateway.unwrap_err(), PaymentRule::ReferenceConflict);
    assert!(movements_of(second.id).await.unwrap().is_empty());
    assert_eq!(reload(second.id).await.status, "open");
}
