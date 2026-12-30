//! Feature-Test: anyone running the shop records a request to collect or to pay out any amount for any purpose — the
//! amount rounds to the currency, unknown purposes, directions or currencies are refused, amount / currency /
//! direction lock once money moved, an open request past its due time reads as expired without any job, and a store
//! only sees its own requests.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request

mod support;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use gp247_core::testing::{ConcurrentDatabase, assert_test_database};
use gp247_shop::payment_request::application::ledger::{ManualEntry, record_manual};
use gp247_shop::payment_request::application::records::find_request;
use gp247_shop::payment_request::application::service::{cancel, create, update};
use gp247_shop::payment_request::domain::model::DisplayStatus;
use gp247_shop::payment_request::domain::rules::PaymentRule;
use laravel::db;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use support::payment::{
    LEDGER, context, create_app, create_concurrent, currencies, draft, new_request, nothing, reload,
};

#[laravel::test(app = create_app)]
async fn a_request_is_stored_rounded_to_its_currency_and_open(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;

    let request = new_request(&ctx, &draft(LEDGER, "in", "150000.4", "vnd", "create")).await;

    assert_eq!(request.amount, Decimal::from(150_000));
    assert_eq!(request.currency, "VND");
    assert_eq!(request.status, "open");
    assert_eq!(request.settled_amount, Decimal::from(0));
    assert_eq!(request.store_id, StoreId::ROOT);
    assert_eq!(request.created_by.as_deref(), Some("admin-1"));
    assert_eq!(request.party_email.as_deref(), Some("ana@example.com"));
}

#[laravel::test(app = create_app)]
async fn unknown_purposes_directions_and_currencies_are_refused(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let root = StoreId::root();

    let unknown = create(&ctx, &root, &draft("no.such.purpose", "in", "1", "USD", "x"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (unknown[0].field, unknown[0].rule),
        ("purpose", PaymentRule::UnknownPurpose)
    );
    let sideways = create(&ctx, &root, &draft(LEDGER, "sideways", "1", "USD", "x"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (sideways[0].field, sideways[0].rule),
        ("direction", PaymentRule::UnknownDirection)
    );
    let euro = create(&ctx, &root, &draft(LEDGER, "in", "1", "EUR", "x"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (euro[0].field, euro[0].rule),
        ("currency", PaymentRule::UnknownCurrency)
    );
    let zero = create(&ctx, &root, &draft(LEDGER, "in", "0.4", "VND", "x"), None)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (zero[0].field, zero[0].rule),
        ("amount", PaymentRule::AmountNotPositive)
    );
}

#[laravel::test(app = create_app)]
async fn amount_currency_and_direction_lock_once_money_moved(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "lock")).await;

    update(&ctx, &request, &draft(LEDGER, "in", "120", "USD", "lock"), Some("a"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        reload(request.id).await.amount,
        Decimal::from(120),
        "no money yet: the amount may change"
    );

    let entry = ManualEntry {
        amount: "10".into(),
        ..ManualEntry::default()
    };
    record_manual(&ctx, &reload(request.id).await, &entry, "a")
        .await
        .unwrap()
        .unwrap();
    let locked = update(
        &ctx,
        &reload(request.id).await,
        &draft(LEDGER, "in", "130", "USD", "lock"),
        Some("a"),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!((locked[0].field, locked[0].rule), ("amount", PaymentRule::Locked));
    let other = update(
        &ctx,
        &reload(request.id).await,
        &draft(LEDGER, "out", "120", "USD", "lock"),
        Some("a"),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert_eq!(other[0].field, "direction");
    let party = draft(LEDGER, "in", "120", "USD", "lock");
    let renamed = gp247_shop::payment_request::domain::rules::RequestDraft {
        party_name: "Bao".into(),
        ..party
    };
    update(&ctx, &reload(request.id).await, &renamed, Some("a"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        reload(request.id).await.party_name.as_deref(),
        Some("Bao"),
        "other fields still change"
    );
    assert_eq!(
        cancel(&reload(request.id).await, Some("a")).await.unwrap(),
        Err(PaymentRule::HoldsMoney)
    );
}

#[laravel::test(app = create_app)]
async fn an_open_request_past_its_due_time_reads_as_expired_without_a_job(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "due")).await;
    let id = request.id;
    db::query!("UPDATE gp247_payment_request SET expires_at = NOW() - INTERVAL '1 hour' WHERE id = {id}")
        .update()
        .await
        .unwrap();

    let stored = reload(id).await;
    assert_eq!(stored.status, "open", "nothing rewrote the stored status");
    assert_eq!(
        stored.to_domain().display_status(laravel::now().timestamp()),
        DisplayStatus::Expired
    );
    let entry = ManualEntry {
        amount: "10".into(),
        ..ManualEntry::default()
    };
    let refused = record_manual(&ctx, &stored, &entry, "a").await.unwrap().unwrap_err();
    assert_eq!(refused[0].rule, PaymentRule::NoLongerTakesMoney);
}

#[laravel::test(app = create_app)]
async fn a_store_only_reads_its_own_requests(_app: Application) {
    assert_test_database().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &draft(LEDGER, "in", "100", "USD", "scope")).await;

    assert!(find_request(request.id, Some(StoreId::ROOT)).await.unwrap().is_some());
    assert!(
        find_request(request.id, Some("STO-01JFAKE0000000000000000002"))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        find_request(request.id, None).await.unwrap().is_some(),
        "the root administrator sees every store"
    );
}

/// A request whose write loses the database connection is refused, not recorded twice: the payer could settle both.
#[laravel::test(app = create_concurrent)]
async fn a_request_is_not_created_twice_when_the_database_connection_is_lost(app: Application) {
    const MARKER: &str = "cut-off";
    let _turn = ConcurrentDatabase::ready(&app).await;
    let take = async || {
        db::query!("DELETE FROM gp247_payment_request WHERE subject_id = {MARKER}")
            .delete()
            .await
            .expect("remove the requests of the run")
    };
    take().await;
    currencies().await;
    let ctx = context(nothing()).await;
    let lost = lose_connection_on_insert("gp247_payment_request", async || {
        create(
            &ctx,
            &StoreId::root(),
            &draft(LEDGER, "in", "100", "USD", MARKER),
            Some("admin-1"),
        )
        .await
    })
    .await;
    let rows = take().await;
    assert!(lost.answer.is_err(), "{lost:?}");
    assert_eq!((lost.attempts, rows), (1, 0));
}
