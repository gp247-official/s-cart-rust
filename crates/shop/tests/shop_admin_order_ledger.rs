//! Feature-Test: the payment ledger of an order — every payment or refund is a line, what was received and the payment
//! status come from the lines only, a gateway reference is written once, a refund by hand cannot exceed what was
//! received, a closed accounting period refuses hand entries, and money is recorded on a finalized order too.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-ledger
// @aidlc-story US-SADM-money-sign-convention
// @aidlc-story US-SADM-payment-status-enum-alignment
// @aidlc-story US-SADM-payment-status-float-tolerance
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam
// @aidlc-adr ADR-shop-admin-order-php-deviations

mod support;

use std::sync::Arc;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::shop_admin::application::hooks::HookFuture;
use gp247_shop::shop_admin::application::order::hooks::{LedgerPeriodGuard, order_hooks};
use gp247_shop::shop_admin::application::order::ledger::{Entry, Recorded, Source, record_by_hand};
use gp247_shop::shop_admin::domain::order::OrderRule;
use gp247_shop::shop_admin::domain::order::ledger::EntryKind;
use gp247_shop::shop_admin::domain::order::status::{DONE, NEW};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::order::{ROOT, admin_context, history, order, product};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn entry(kind: EntryKind, amount: &str, reference: Option<&str>, source: Source) -> Entry {
    Entry {
        kind,
        amount: d(amount),
        method: None,
        reference: reference.map(str::to_string),
        paid_at: Some("2026-12-10 09:00".into()),
        note: None,
        source,
        history: None,
    }
}

/// `(received, balance, payment_status)` of order `id`.
async fn money(id: &str) -> (Decimal, Decimal, i32) {
    db::query!("SELECT received, balance, payment_status FROM gp247_shop_order WHERE id = {id}")
        .select_as::<(Decimal, Decimal, i32)>()
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
}

async fn lines(id: &str) -> i64 {
    db::query!("SELECT count(*) FROM gp247_shop_order_transaction WHERE order_id = {id}")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

#[laravel::test(app = support::create)]
async fn payments_and_refunds_are_lines_and_the_money_of_the_order_follows_them() {
    assert_test_database().await;
    let shirt = product(ROOT, "LEDGER", "5").await;
    let id = order(ROOT, "OD-LEDGER", NEW, &[(&shirt, "1", "100")]).await;
    let owner = admin_context(ROOT);

    record_by_hand(&owner, &id, entry(EntryKind::Payment, "60", None, Source::Manual))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(money(&id).await, (d("60"), d("40"), 2));
    record_by_hand(&owner, &id, entry(EntryKind::Payment, "40", None, Source::Manual))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(money(&id).await, (d("100"), d("0"), 3));
    record_by_hand(&owner, &id, entry(EntryKind::Refund, "30", None, Source::Manual))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        money(&id).await,
        (d("70"), d("30"), 2),
        "a partial refund lowers what was received"
    );

    let over = record_by_hand(&owner, &id, entry(EntryKind::Refund, "70.01", None, Source::Manual))
        .await
        .unwrap();
    assert_eq!(over, Err(OrderRule::RefundOverReceived));
    assert_eq!(lines(&id).await, 3);
    assert_eq!(
        history(&id).await,
        vec![
            "Payment recorded: 60 (2026-12-10 09:00:00)",
            "Payment recorded: 40 (2026-12-10 09:00:00)",
            "Refund recorded: 30 (2026-12-10 09:00:00)",
        ]
    );
}

#[laravel::test(app = support::create)]
async fn a_gateway_reference_is_written_once_and_money_reaches_a_finalized_order() {
    assert_test_database().await;
    let shirt = product(ROOT, "ONCE", "5").await;
    let id = order(ROOT, "OD-ONCE", DONE, &[(&shirt, "1", "100")]).await;
    let owner = admin_context(ROOT);

    let first = record_by_hand(
        &owner,
        &id,
        entry(EntryKind::Payment, "100", Some("gw:1"), Source::Gateway),
    )
    .await;
    let again = record_by_hand(
        &owner,
        &id,
        entry(EntryKind::Payment, "100", Some("gw:1"), Source::Gateway),
    )
    .await;

    assert!(matches!(first.unwrap(), Ok(Recorded::Added { .. })));
    assert_eq!(again.unwrap(), Ok(Recorded::AlreadyRecorded));
    assert_eq!(lines(&id).await, 1);
    assert_eq!(money(&id).await, (d("100"), d("0"), 3));
    assert_eq!(support::order::status(&id).await, Some(DONE));
}

/// An accounting plugin whose period is closed.
struct ClosedBooks;

impl LedgerPeriodGuard for ClosedBooks {
    fn allows<'a>(&'a self, _store: &'a StoreId, _paid_on: &'a str) -> HookFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

struct BooksProvider;

impl ServiceProvider for BooksProvider {
    fn config(&self, config: &mut Config, _env: &Env) {
        order_hooks(config).period_guard(Arc::new(ClosedBooks));
    }

    fn register(&self, _app: &mut Registrar) {}
}

fn closed_books() -> Application {
    support::configure()
        .with_providers(|p| {
            p.add(BooksProvider);
        })
        .create()
}

#[laravel::test(app = closed_books)]
async fn a_closed_period_refuses_hand_entries_but_not_gateway_money() {
    assert_test_database().await;
    let shirt = product(ROOT, "CLOSED", "5").await;
    let id = order(ROOT, "OD-CLOSED", NEW, &[(&shirt, "1", "100")]).await;
    let owner = admin_context(ROOT);

    let by_hand = record_by_hand(&owner, &id, entry(EntryKind::Payment, "10", None, Source::Manual))
        .await
        .unwrap();
    assert_eq!(by_hand, Err(OrderRule::PeriodClosed));
    record_by_hand(
        &owner,
        &id,
        entry(EntryKind::Payment, "10", Some("gw:2"), Source::Gateway),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(lines(&id).await, 1);
}

#[laravel::test(app = support::admin::create)]
async fn an_administrator_records_a_payment_and_a_refund_on_the_detail(app: Application) {
    assert_test_database().await;
    let owner = support::admin::owner().await;
    let shirt = product(ROOT, "HTTP", "5").await;
    let id = order(ROOT, "OD-HTTP", NEW, &[(&shirt, "1", "100")]).await;
    let detail = format!("/gp247_admin/order/detail/{id}");

    app.post(format!("{detail}/payment"))
        .acting_as(&owner)
        .json(json!({ "amount": "25.50", "paid_at": "2026-12-10", "method": "BankTransfer" }))
        .await
        .assert_redirect();
    app.post(format!("{detail}/refund"))
        .acting_as(&owner)
        .json(json!({ "amount": "30" }))
        .await
        .assert_invalid(&["order"]);
    app.post(format!("{detail}/payment"))
        .acting_as(&owner)
        .json(json!({ "amount": "0" }))
        .await
        .assert_invalid(&["amount"]);
    assert_eq!(money(&id).await, (d("25.50"), d("74.50"), 2));
}

#[laravel::test(app = support::admin::create)]
async fn a_typed_date_must_exist_and_an_amount_must_fit_the_currency(app: Application) {
    assert_test_database().await;
    support::payment::currencies().await;
    let owner = support::admin::owner().await;
    let shirt = product(ROOT, "HTTP2", "5").await;
    let id = order(ROOT, "OD-HTTP2", NEW, &[(&shirt, "1", "100")]).await;
    db::query!("UPDATE gp247_shop_order SET currency = 'VND' WHERE id = {id}")
        .update()
        .await
        .unwrap();
    let detail = format!("/gp247_admin/order/detail/{id}");

    app.post(format!("{detail}/payment"))
        .acting_as(&owner)
        .json(json!({ "amount": "10", "paid_at": "2026-02-30" }))
        .await
        .assert_invalid(&["paid_at"]);
    app.post(format!("{detail}/payment"))
        .acting_as(&owner)
        .json(json!({ "amount": "10.5" }))
        .await
        .assert_invalid(&["amount"]);
    app.post(format!("{detail}/payment"))
        .acting_as(&owner)
        .json(json!({ "amount": "10", "paid_at": "2026-12-10T08:30" }))
        .await
        .assert_redirect();
    assert_eq!(money(&id).await.0, d("10"));
    app.post(format!("{detail}/payment_request"))
        .acting_as(&owner)
        .json(json!({ "kind": "refund" }))
        .await
        .assert_redirect();
    let purpose: String = db::query!("SELECT purpose FROM gp247_payment_request WHERE subject_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(purpose, "order.refund");
}
