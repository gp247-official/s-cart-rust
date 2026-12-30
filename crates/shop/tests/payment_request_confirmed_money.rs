//! Feature-Test: money an external payment service confirms through its signed webhook always reaches the request's
//! ledger once — late, overpaid or after cancelling it is kept with a reconciliation note — while a service cannot
//! record money for a request it was not asked to collect, nor in another currency; money by hand never counts as
//! confirmed.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-confirmed-money

mod support;

use gp247_core::plugin_manager::application::events::ServiceWebhookReceived;
use gp247_core::plugin_manager::infrastructure::webhook::DispatchServiceWebhook;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::ledger::{ManualEntry, record_manual};
use gp247_shop::payment_request::application::records::movements_of;
use gp247_shop::payment_request::application::service::cancel;
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::queue::Job;
use laravel::testing::prelude::*;
use serde_json::json;
use support::payment::{
    DATABASE_DOWN, LEDGER, SERVICE_KEY, context, create_app, currencies, draft, new_request, nothing, owner_rows,
    reload,
};

/// Marks request `id` as sent to the test service (what starting a collect does).
async fn sent_to_service(id: i64) {
    db::query!("UPDATE gp247_payment_request SET gateway = {SERVICE_KEY}, gateway_ref = 'cs_1' WHERE id = {id}")
        .update()
        .await
        .unwrap();
}

/// Delivers a webhook of the test service; the outcome the queue sees.
async fn deliver(event: &str, data: serde_json::Value, nonce: &str) -> laravel::Result<()> {
    ServiceWebhookReceived {
        key: SERVICE_KEY.into(),
        capability: "payment".into(),
        event: event.into(),
        payload: data.to_string(),
        nonce: nonce.into(),
    }
    .dispatch()
    .await
}

/// Delivers a webhook of the test service that is handled.
async fn webhook(event: &str, data: serde_json::Value, nonce: &str) {
    deliver(event, data, nonce).await.expect("listeners run");
}

/// Money confirmed while the database fails is not acknowledged as refused: the queue tries again, and the second try
/// records it once.
#[laravel::test(app = create_app)]
async fn money_confirmed_while_the_database_fails_is_tried_again_and_recorded_once(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", DATABASE_DOWN)).await;
    sent_to_service(request.id).await;
    let data = json!({"request_id": request.id, "gateway_ref": "cap_down", "amount": "100", "currency": "USD"});

    let failed = deliver("payment.collected", data.clone(), "down-1").await;

    assert!(failed.is_err(), "a database failure must reach the queue");
    assert!(movements_of(request.id).await.unwrap().is_empty());
    assert!(
        DispatchServiceWebhook::options().tries.is_some_and(|tries| tries > 1),
        "the queued webhook must be tried again"
    );

    db::query!("CREATE TABLE test_owner_online (id bigint)")
        .insert()
        .await
        .unwrap();
    webhook("payment.collected", data.clone(), "down-1").await;
    webhook("payment.collected", data, "down-1").await;

    assert_eq!(movements_of(request.id).await.unwrap().len(), 1);
    assert_eq!(reload(request.id).await.status, "settled");
    assert_eq!(owner_rows().await.len(), 1);
}

#[laravel::test(app = create_app)]
async fn a_collection_the_service_confirms_is_recorded_once(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "150000", "VND", "webhook")).await;
    sent_to_service(request.id).await;
    let data = json!({"request_id": request.id, "gateway_ref": "cap_1", "amount": "150000", "currency": "VND", "reference": "cs_1"});

    webhook("payment.collected", data.clone(), "n1").await;
    webhook("payment.collected", data, "n2").await;

    let movements = movements_of(request.id).await.unwrap();
    assert_eq!(movements.len(), 1);
    assert_eq!(movements[0].gateway, SERVICE_KEY);
    assert_eq!(movements[0].method, "gateway");
    assert_eq!(movements[0].reference.as_deref(), Some("cs_1"));
    assert!(
        movements[0]
            .metadata
            .as_deref()
            .unwrap_or_default()
            .contains("\"confirmed\":true")
    );
    assert_eq!(reload(request.id).await.status, "settled");
    assert_eq!(owner_rows().await.len(), 1, "the owner was told once");
}

#[laravel::test(app = create_app)]
async fn money_confirmed_after_cancelling_or_above_the_amount_is_kept_and_explained(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "late")).await;
    cancel(&request, Some("admin-1")).await.unwrap().unwrap();
    sent_to_service(request.id).await;

    webhook(
        "payment.collected",
        json!({"request_id": request.id, "gateway_ref": "cap_late", "amount": "130", "currency": "usd"}),
        "n3",
    )
    .await;

    let movements = movements_of(request.id).await.unwrap();
    assert_eq!(movements.len(), 1);
    let note = movements[0].note.clone().unwrap_or_default();
    assert!(
        note.contains("request is cancelled") && note.contains("exceeds the requested"),
        "note: {note}"
    );
    let after = reload(request.id).await;
    assert_eq!(after.status, "cancelled", "a cancelled request stays cancelled");
    assert_eq!(after.settled_amount, Decimal::from(130));
}

#[laravel::test(app = create_app)]
async fn a_service_cannot_record_money_for_a_request_it_was_not_asked_to_collect(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "foreign")).await;

    webhook(
        "payment.collected",
        json!({"request_id": request.id, "gateway_ref": "cap_x", "amount": "100", "currency": "USD"}),
        "n4",
    )
    .await;
    sent_to_service(request.id).await;
    webhook(
        "payment.collected",
        json!({"request_id": request.id, "gateway_ref": "cap_y", "amount": "100", "currency": "EUR"}),
        "n5",
    )
    .await;
    webhook(
        "payment.collected",
        json!({"request_id": 999_999, "gateway_ref": "cap_z", "amount": "100", "currency": "USD"}),
        "n6",
    )
    .await;
    webhook(
        "payment.collected",
        json!({"request_id": request.id, "amount": "100"}),
        "n7",
    )
    .await;
    webhook("payment.unknown", json!({}), "n8").await;
    webhook(
        "payment.collected",
        json!({"request_id": request.id, "gateway_ref": "cap_big", "amount": "99999999999999", "currency": "USD"}),
        "n8b",
    )
    .await;

    assert!(movements_of(request.id).await.unwrap().is_empty());
    assert_eq!(reload(request.id).await.status, "open");
}

#[laravel::test(app = create_app)]
async fn a_refund_made_at_the_gateway_is_recorded_against_its_collection(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "dashboard")).await;
    sent_to_service(request.id).await;
    webhook(
        "payment.collected",
        json!({"request_id": request.id, "gateway_ref": "cap_d", "amount": "100", "currency": "USD"}),
        "n9",
    )
    .await;

    let refund = json!({"request_id": request.id, "gateway_ref": "re_d", "collect_ref": "cap_d", "amount": "40", "currency": "USD"});
    webhook("payment.refunded", refund.clone(), "n10").await;
    webhook("payment.refunded", refund, "n11").await;
    webhook("payment.refunded", json!({"request_id": request.id, "gateway_ref": "re_e", "collect_ref": "unknown", "amount": "1", "currency": "USD"}), "n12").await;

    let movements = movements_of(request.id).await.unwrap();
    assert_eq!(movements.len(), 2);
    let collect_id = movements.iter().find(|m| m.kind == "collect").unwrap().id;
    let refund = movements.iter().find(|m| m.kind == "refund").expect("refund movement");
    assert!(
        refund
            .metadata
            .as_deref()
            .unwrap_or_default()
            .contains(&format!("\"refund_of\":{collect_id}"))
    );
    let after = reload(request.id).await;
    assert_eq!(after.settled_amount, Decimal::from(60));
    assert_eq!(after.status, "partially_settled");
    assert!(owner_rows().await.iter().any(|(_, kind)| kind == "reversed"));
}

#[laravel::test(app = create_app)]
async fn money_by_hand_is_never_treated_as_confirmed(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "hand")).await;
    cancel(&request, None).await.unwrap().unwrap();

    let entry = ManualEntry {
        amount: "10".into(),
        ..ManualEntry::default()
    };
    let refused = record_manual(&ctx, &reload(request.id).await, &entry, "admin-1")
        .await
        .unwrap()
        .unwrap_err();

    assert_eq!(refused[0].rule, PaymentRule::NoLongerTakesMoney);
    assert!(movements_of(request.id).await.unwrap().is_empty());
}
