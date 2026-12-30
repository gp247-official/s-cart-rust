//! Feature-Test: the owner of a purpose checks a request when it is created or changed — its refusal shows on the field
//! it is about and nothing is saved; a purpose naming subjects requires one; a purpose whose plugin is off for the
//! store is neither offered nor accepted there.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-owner-validation

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment_request::application::service::{create, update};
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::db;
use laravel::testing::prelude::*;
use support::payment::{
    LEDGER, ORDERS, PLUGIN_PURPOSE, context, create_app, currencies, draft, new_request, nothing, reload, with_plugin,
};

async fn count() -> i64 {
    db::query!("SELECT COUNT(*) FROM gp247_payment_request")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

#[laravel::test(app = create_app)]
async fn the_owner_refusal_shows_on_its_field_and_nothing_is_saved(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;

    let missing = create(
        &ctx,
        &StoreId::root(),
        &draft(ORDERS, "in", "10", "USD", "missing"),
        None,
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(missing[0].field, "subject_id");
    assert_eq!(missing[0].rule, PaymentRule::OwnerRefused);
    assert_eq!(missing[0].message.as_deref(), Some("Order not found"));

    let too_much = create(
        &ctx,
        &StoreId::root(),
        &draft(ORDERS, "in", "1000.01", "USD", "ORD-1"),
        None,
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(
        too_much[0].field, "amount",
        "a refusal without a field lands on the amount"
    );
    assert_eq!(count().await, 0);

    let request = new_request(&ctx, &draft(ORDERS, "in", "10", "USD", "ORD-1")).await;
    assert_eq!(
        request.subject_type.as_deref(),
        Some("shop_order"),
        "the only subject type is filled in"
    );
    let changed = update(&ctx, &request, &draft(ORDERS, "in", "2000", "USD", "ORD-1"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(changed[0].field, "amount");
    assert_eq!(reload(request.id).await.amount, "10".parse().unwrap());
}

#[laravel::test(app = create_app)]
async fn a_purpose_naming_subjects_requires_one(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;

    let without = create(&ctx, &StoreId::root(), &draft(ORDERS, "in", "10", "USD", ""), None)
        .await
        .unwrap()
        .unwrap_err();

    assert_eq!(without[0].field, "subject_id");
    assert_eq!(without[0].rule, PaymentRule::Required);
}

#[laravel::test(app = create_app)]
async fn a_purpose_whose_plugin_is_off_for_the_store_is_not_offered_there(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let root = StoreId::root();
    let off = context(with_plugin(Some(StoreId::ROOT))).await;
    let on = context(with_plugin(None)).await;

    let offered: Vec<String> = off
        .purposes
        .options(&root, &off.snapshot)
        .await
        .into_iter()
        .map(|o| o.value)
        .collect();
    assert!(!offered.contains(&PLUGIN_PURPOSE.to_string()));
    assert!(offered.contains(&LEDGER.to_string()));
    let refused = create(&off, &root, &draft(PLUGIN_PURPOSE, "in", "10", "USD", "p"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(refused[0].rule, PaymentRule::PurposeUnavailable);

    let offered: Vec<String> = on
        .purposes
        .options(&root, &on.snapshot)
        .await
        .into_iter()
        .map(|o| o.value)
        .collect();
    assert!(offered.contains(&PLUGIN_PURPOSE.to_string()));
}
