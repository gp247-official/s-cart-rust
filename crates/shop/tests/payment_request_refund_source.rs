//! Feature-Test: a request to pay out (for example an order refund) lists the gateway payments its purpose owner holds
//! outside the request and refunds one through the gateway that took it — never more than the request still has to
//! pay nor what is left of that payment; the payout tells the owner.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-refund-source

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::gateway_flow::{refund_from_source, refund_sources, refund_via_gateway};
use gp247_shop::payment_request::application::ledger::{MovementInput, record_movement};
use gp247_shop::payment_request::application::records::{MovementRow, RequestRow, movements_of};
use gp247_shop::payment_request::application::service::PaymentContext;
use gp247_shop::payment_request::domain::model::{MovementMethod, MovementType};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use gp247_shop::shop_admin::application::order::ledger::{Entry, Source, record_by_hand};
use gp247_shop::shop_admin::domain::order::ledger::EntryKind;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::Map;
use support::order::{ROOT, admin_context, order, product as order_product};
use support::payment::{
    FAKE_PAY, LEDGER, ORDERS, calls, context, create_app, currencies, draft, new_request, nothing, owner_rows, reload,
};

#[laravel::test(app = create_app)]
async fn only_payments_a_running_gateway_can_refund_are_listed(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let out = new_request(&ctx, &draft(ORDERS, "out", "80", "USD", "src-list")).await;
    let collect = new_request(&ctx, &draft(ORDERS, "in", "80", "USD", "src-in")).await;

    let sources = refund_sources(&ctx, &out).await.unwrap();
    assert_eq!(sources.len(), 1, "manual and non-refunding gateways are dropped");
    assert_eq!(sources[0].gateway, FAKE_PAY);
    assert_eq!(sources[0].gateway_ref, "pi_src-list");
    assert!(
        refund_sources(&ctx, &collect).await.unwrap().is_empty(),
        "a request to collect has no sources"
    );
    let free = new_request(&ctx, &draft(LEDGER, "out", "80", "USD", "src-free")).await;
    assert!(refund_sources(&ctx, &free).await.unwrap().is_empty());
}

#[laravel::test(app = create_app)]
async fn a_source_payment_is_refunded_as_a_payout_within_both_limits(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(ORDERS, "out", "80", "USD", "src-pay")).await;

    let too_much = refund_from_source(&ctx, &request, FAKE_PAY, "pi_src-pay", "50.01", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(too_much[0].field, "source_amount");
    assert_eq!(too_much[0].rule, PaymentRule::RefundTooLarge);
    let not_a_source = refund_from_source(&ctx, &request, FAKE_PAY, "pi_other", "5", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(not_a_source[0].rule, PaymentRule::NotARefundSource);
    assert_eq!(calls("src-pay", "refund"), 0);

    let paid = refund_from_source(&ctx, &request, FAKE_PAY, "pi_src-pay", "50", "a")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(paid.kind, "payout");
    assert!(
        paid.gateway_ref
            .as_deref()
            .unwrap_or_default()
            .contains("gp247-src-refund-")
    );
    assert!(
        paid.metadata
            .as_deref()
            .unwrap_or_default()
            .contains("\"source_ref\":\"pi_src-pay\"")
    );
    assert_eq!(owner_rows().await, vec![(paid.id, "settled".to_string())]);
    let after = reload(request.id).await;
    assert_eq!(after.settled_amount, Decimal::from(50));
    assert_eq!(after.status, "partially_settled");
    let capped = refund_from_source(&ctx, &request, FAKE_PAY, "pi_src-pay", "31", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(capped[0].rule, PaymentRule::RefundTooLarge, "only 30 left to pay out");
    assert_eq!(movements_of(request.id).await.unwrap().len(), 1);
}

/// `amount` the gateway [`FAKE_PAY`] confirmed.
fn collect(amount: &str) -> MovementInput {
    MovementInput {
        kind: Some(MovementType::Collect),
        amount: amount.parse().unwrap(),
        gateway: FAKE_PAY.into(),
        gateway_ref: None,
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

/// The payment `pi_<marker>` of `amount`, collected for a request of its own.
async fn collected(ctx: &PaymentContext, marker: &str, amount: &str) -> (RequestRow, MovementRow) {
    let request = new_request(ctx, &draft(ORDERS, "in", amount, "USD", marker)).await;
    let input = MovementInput {
        gateway_ref: Some(format!("pi_{marker}")),
        ..collect(amount)
    };
    let paid = record_movement(ctx, request.id, &input).await.unwrap().unwrap();
    (request, paid)
}

/// Two requests to pay the same payment back, pressed at once: together they give back what was paid, not twice that.
#[laravel::test(app = create_app)]
async fn two_requests_never_give_one_payment_back_twice(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    collected(&ctx, "src-race", "50").await;
    let refund = |request: RequestRow| {
        let ctx = ctx.clone();
        laravel::task::spawn(
            async move { refund_from_source(&ctx, &request, FAKE_PAY, "pi_src-race", "50", "a").await },
        )
    };
    let first = refund(new_request(&ctx, &draft(ORDERS, "out", "50", "USD", "src-race")).await);
    let second = refund(new_request(&ctx, &draft(ORDERS, "out", "50", "USD", "src-race")).await);
    let outcomes = [first.await.unwrap().unwrap(), second.await.unwrap().unwrap()];
    assert_eq!(outcomes.iter().filter(|outcome| outcome.is_ok()).count(), 1);
    assert_eq!(calls("src-race", "refund"), 1, "the gateway was asked once");
}

/// What one request gave back is not there any more for another, nor for the request that collected it.
#[laravel::test(app = create_app)]
async fn what_was_given_back_counts_for_every_request(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let (collecting, paid) = collected(&ctx, "src-left", "50").await;
    let out = new_request(&ctx, &draft(ORDERS, "out", "50", "USD", "src-left")).await;
    refund_from_source(&ctx, &out, FAKE_PAY, "pi_src-left", "30", "a")
        .await
        .unwrap()
        .unwrap();

    let too_much = refund_via_gateway(&ctx, &collecting, paid.id, "20.01", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(too_much[0].rule, PaymentRule::RefundTooLarge);
    let other = new_request(&ctx, &draft(ORDERS, "out", "50", "USD", "src-left")).await;
    assert_eq!(
        refund_sources(&ctx, &other).await.unwrap()[0].refundable,
        Decimal::from(20)
    );
    refund_via_gateway(&ctx, &collecting, paid.id, "20", "a")
        .await
        .unwrap()
        .unwrap();
    assert!(
        refund_sources(&ctx, &other).await.unwrap().is_empty(),
        "nothing is left"
    );
    assert_eq!(calls("src-left", "refund"), 2);
}

/// Money of an order given back in another way — in cash, by hand — is not there any more for the gateway that collected it.
#[laravel::test(app = create_app)]
async fn what_an_order_gave_back_by_hand_is_not_refunded_again(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let shirt = order_product(ROOT, "CASHBACK", "5").await;
    let id = order(ROOT, "OD-CASHBACK", 2, &[(&shirt, "1", "100")]).await;
    let mut asked = draft("order.balance", "in", "100", "USD", &id);
    asked.subject_type = "shop_order".into();
    let request = new_request(&ctx, &asked).await;
    let input = MovementInput {
        gateway_ref: Some("pi_cashback".into()),
        ..collect("100")
    };
    let paid = record_movement(&ctx, request.id, &input).await.unwrap().unwrap();
    let entry = Entry {
        kind: EntryKind::Refund,
        amount: Decimal::from(70),
        method: None,
        reference: None,
        paid_at: None,
        note: None,
        source: Source::Manual,
        history: None,
    };
    record_by_hand(&admin_context(ROOT), &id, entry).await.unwrap().unwrap();

    let again = refund_via_gateway(&ctx, &request, paid.id, "30.01", "a")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(again[0].rule, PaymentRule::RefundTooLarge);
    assert_eq!(calls(&id, "refund"), 0, "the gateway is not asked");
    refund_via_gateway(&ctx, &request, paid.id, "30", "a")
        .await
        .unwrap()
        .unwrap();
}

/// A reference with characters that JSON writes in another way is recognized as well.
#[laravel::test(app = create_app)]
async fn a_reference_with_quotes_is_not_refunded_twice(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let marker = r#"odd"\ref"#;
    collected(&ctx, marker, "50").await;
    let out = new_request(&ctx, &draft(ORDERS, "out", "50", "USD", marker)).await;
    refund_from_source(&ctx, &out, FAKE_PAY, &format!("pi_{marker}"), "50", "a")
        .await
        .unwrap()
        .unwrap();
    let other = new_request(&ctx, &draft(ORDERS, "out", "50", "USD", marker)).await;
    assert!(refund_sources(&ctx, &other).await.unwrap().is_empty());
}
