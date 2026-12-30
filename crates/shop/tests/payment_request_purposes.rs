//! Feature-Test: packages register purposes and are told, in the same database transaction, when money of their
//! requests moves — an owner that refuses leaves no money recorded; a purpose whose owner is gone stays readable but
//! takes no money by hand; the built-in free purpose needs no owner.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-purpose-registry

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::ledger::{ManualEntry, MovementInput, record_manual, record_movement};
use gp247_shop::payment_request::application::purposes::FREE;
use gp247_shop::payment_request::application::records::movements_of;
use gp247_shop::payment_request::domain::model::{MovementMethod, MovementType};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::Map;
use support::payment::{
    FAKE_PAY, LEDGER, PLUGIN_PURPOSE, REFUSING, context, create_app, currencies, draft, new_request, nothing,
    owner_rows, reload, with_plugin,
};

fn by_hand(amount: &str) -> ManualEntry {
    ManualEntry {
        amount: amount.into(),
        ..ManualEntry::default()
    }
}

#[laravel::test(app = create_app)]
async fn the_owner_records_the_money_in_its_own_ledger_once(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "owner")).await;

    let paid = record_manual(&ctx, &request, &by_hand("30"), "admin-1")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(owner_rows().await, vec![(paid.id, "settled".to_string())]);
}

#[laravel::test(app = create_app)]
async fn an_owner_that_refuses_leaves_no_money_recorded(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(REFUSING, "in", "100", "USD", "refuse")).await;

    let failed = record_manual(&ctx, &request, &by_hand("30"), "admin-1")
        .await
        .unwrap()
        .unwrap_err();

    assert_eq!(
        failed[0].rule,
        PaymentRule::OwnerRefused,
        "the owner's refusal is an answer, not a failure"
    );
    assert!(movements_of(request.id).await.unwrap().is_empty());
    assert!(owner_rows().await.is_empty(), "the owner's own write rolled back too");
    let after = reload(request.id).await;
    assert_eq!(after.settled_amount, Decimal::from(0));
    assert_eq!(after.status, "open");
}

#[laravel::test(app = create_app)]
async fn the_free_purpose_takes_money_without_an_owner(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(FREE, "out", "10", "USD", "free")).await;

    record_manual(&ctx, &request, &by_hand("10"), "admin-1")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(reload(request.id).await.status, "settled");
    assert!(owner_rows().await.is_empty());
}

#[laravel::test(app = create_app)]
async fn a_purpose_whose_owner_is_gone_is_readable_but_takes_no_money_by_hand(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let running = context(with_plugin(None)).await;
    let request = new_request(&running, &draft(PLUGIN_PURPOSE, "in", "100", "USD", "orphan")).await;
    let gone = context(nothing()).await;

    let refused = record_manual(&gone, &request, &by_hand("10"), "admin-1")
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].rule, PaymentRule::PurposeUnavailable);

    let id = request.id;
    db::query!("UPDATE gp247_payment_request SET purpose = 'unregistered.key' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    assert_eq!(gone.purposes.label_key("unregistered.key"), "unregistered.key");
    let confirmed = MovementInput {
        kind: Some(MovementType::Collect),
        amount: Decimal::from(100),
        gateway: FAKE_PAY.into(),
        gateway_ref: Some("pi_orphan".into()),
        method: MovementMethod::Gateway,
        reference: None,
        paid_at: None,
        admin_id: None,
        note: None,
        metadata: Map::new(),
        confirmed: true,
        refund_of: None,
    };
    let kept = record_movement(&gone, id, &confirmed).await.unwrap().unwrap();
    assert!(kept.note.unwrap_or_default().contains("is not available any more"));
    assert!(
        !gone
            .purposes
            .available(PLUGIN_PURPOSE, &StoreId::root(), &gone.snapshot)
            .await
    );
}
