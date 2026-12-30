//! Feature-Test: payment requests of an order — `order.balance` asks at most what is owed in the order's store and
//! currency, its money reaches the ledger once with the request reference and leaves the status alone; `order.refund`
//! gives money back and an order refunded to nothing becomes Refunded (a canceled one stays canceled); the detail opens
//! a request with its pay link.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-request-balance
// @aidlc-story US-SADM-order-payment-request-refund
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

mod support;

use std::sync::Arc;

use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_shop::payment::PaymentPurpose;
use gp247_shop::payment_request::application::ledger::{ManualEntry, record_manual};
use gp247_shop::payment_request::application::service::{create, update};
use gp247_shop::shop_admin::application::hooks::HookFuture;
use gp247_shop::shop_admin::application::order::hooks::{LedgerPeriodGuard, order_hooks};
use gp247_shop::shop_admin::application::order::purposes::{OrderBalancePurpose, close_stale_checkouts};
use gp247_shop::shop_admin::domain::order::history::PAID_AFTER_CANCEL;
use gp247_shop::shop_admin::domain::order::status::{CANCELED, DONE, NEW, PROCESSING, REFUNDED};
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::db;
use laravel::foundation::ServiceProvider;
use laravel::numeric::Decimal;
use laravel::testing::prelude::*;
use serde_json::json;
use support::order::{ROOT, history, order, product};
use support::payment::{context, currencies, draft, new_request, nothing};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

async fn received(id: &str) -> Decimal {
    db::query!("SELECT received FROM gp247_shop_order WHERE id = {id}")
        .scalar::<Decimal>()
        .await
        .unwrap()
        .unwrap()
}

async fn references(id: &str) -> Vec<String> {
    db::query!("SELECT COALESCE(gateway_transaction_id, '') FROM gp247_shop_order_transaction WHERE order_id = {id} ORDER BY created_at")
        .select_as()
        .await
        .unwrap()
}

fn order_draft(
    purpose: &str,
    direction: &str,
    amount: &str,
    currency: &str,
    id: &str,
) -> gp247_shop::payment_request::domain::rules::RequestDraft {
    let mut draft = draft(purpose, direction, amount, currency, id);
    draft.subject_type = "shop_order".into();
    draft
}

fn by_hand(amount: &str) -> ManualEntry {
    ManualEntry {
        amount: amount.into(),
        reference: String::new(),
        paid_at: None,
        note: String::new(),
    }
}

#[laravel::test(app = support::create)]
async fn a_balance_request_asks_what_is_owed_and_its_money_reaches_the_ledger_once() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "BAL", "5").await;
    let id = order(ROOT, "OD-BAL", PROCESSING, &[(&shirt, "1", "100")]).await;
    let ctx = context(nothing()).await;
    let root = gp247_core::kernel::StoreId::root();

    let over = create(
        &ctx,
        &root,
        &order_draft("order.balance", "in", "100.01", "USD", &id),
        None,
    )
    .await
    .unwrap();
    assert!(over.is_err(), "more than is owed");
    let other = create(&ctx, &root, &order_draft("order.balance", "in", "10", "VND", &id), None)
        .await
        .unwrap();
    assert!(other.is_err(), "another currency");

    let request = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", &id)).await;
    let movement = record_manual(&ctx, &request, &by_hand("40"), "admin-1")
        .await
        .unwrap()
        .unwrap();

    assert_eq!(received(&id).await, d("40"));
    assert_eq!(references(&id).await, vec![format!("payreq-mv-{}", movement.id)]);
    assert_eq!(history(&id).await, vec![format!("Payment request #{}", request.id)]);
    assert_eq!(
        support::order::status(&id).await,
        Some(PROCESSING),
        "money does not move the order status"
    );
}

#[laravel::test(app = support::create)]
async fn a_refund_to_nothing_marks_the_order_refunded_but_a_canceled_order_stays_canceled() {
    assert_test_database().await;
    currencies().await;
    support::order::statuses().await;
    let ctx = context(nothing()).await;
    for (id, status, expected) in [("OD-REF", NEW, REFUNDED), ("OD-REF-C", CANCELED, CANCELED)] {
        let sku = format!("SKU{id}");
        let shirt = product(ROOT, &sku, "5").await;
        order(ROOT, id, status, &[(&shirt, "1", "100")]).await;
        let pay = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", id)).await;
        record_manual(&ctx, &pay, &by_hand("100"), "admin-1")
            .await
            .unwrap()
            .unwrap();

        let refund = new_request(&ctx, &order_draft("order.refund", "out", "100", "USD", id)).await;
        record_manual(&ctx, &refund, &by_hand("100"), "admin-1")
            .await
            .unwrap()
            .unwrap();

        assert_eq!(received(id).await, d("0"));
        assert_eq!(support::order::status(id).await, Some(expected), "{id}");
    }
}

/// Admin application with the secret key payment links are encrypted with.
fn admin_with_key() -> Application {
    static KEY: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| laravel::crypt::Encrypter::generate_key(laravel::crypt::Cipher::Aes256Gcm));
    support::admin::configure()
        .with_env("GP247_SECRET_KEY", KEY.as_str())
        .create()
}

#[laravel::test(app = admin_with_key)]
async fn the_detail_opens_a_balance_request_with_its_link(app: Application) {
    assert_test_database().await;
    currencies().await;
    let owner = support::admin::owner().await;
    let shirt = product(ROOT, "OPEN", "5").await;
    let id = order(ROOT, "OD-OPEN", NEW, &[(&shirt, "1", "100")]).await;

    let response = app
        .post(format!("/gp247_admin/order/detail/{id}/payment_request"))
        .acting_as(&owner)
        .json(json!({ "kind": "balance" }))
        .await;
    let request: i64 =
        db::query!("SELECT id FROM gp247_payment_request WHERE subject_id = {id} AND purpose = 'order.balance'")
            .scalar()
            .await
            .unwrap()
            .unwrap();
    response.assert_redirect_to(format!("/gp247_admin/payment_request/{request}"));
    assert!(history(&id).await[0].starts_with(&format!("Payment request #{request} created (order.balance, 100")));
    app.post(format!("/gp247_admin/order/detail/{id}/payment_request"))
        .acting_as(&owner)
        .json(json!({ "kind": "refund" }))
        .await
        .assert_invalid(&["order"]);
}

/// An accounting plugin that closed everything before December 2026.
struct ClosedBefore;

impl LedgerPeriodGuard for ClosedBefore {
    fn allows<'a>(&'a self, _store: &'a StoreId, paid_on: &'a str) -> HookFuture<'a, bool> {
        Box::pin(async move { Ok(paid_on >= "2026-12-01") })
    }
}

struct Books;

impl ServiceProvider for Books {
    fn config(&self, config: &mut Config, _env: &Env) {
        order_hooks(config).period_guard(Arc::new(ClosedBefore));
    }

    fn register(&self, _app: &mut Registrar) {}
}

fn with_books() -> Application {
    support::configure()
        .with_providers(|p| {
            p.add(Books);
        })
        .create()
}

#[laravel::test(app = with_books)]
async fn money_recorded_by_hand_on_a_request_keeps_its_date_administrator_and_the_closed_period() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "DATED", "5").await;
    let id = order(ROOT, "OD-DATED", PROCESSING, &[(&shirt, "1", "100")]).await;
    db::query!("INSERT INTO gp247_admin_user (id, username, name, password, email) VALUES ('AU-dated', 'dated', 'Dana', 'x', 'dana@example.test')")
        .insert()
        .await
        .unwrap();
    let ctx = context(nothing()).await;
    let pay = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", &id)).await;
    let on = |day: &str| ManualEntry {
        paid_at: Some(format!("{day}T08:00:00Z").parse().unwrap()),
        ..by_hand("40")
    };

    assert!(
        record_manual(&ctx, &pay, &on("2026-11-30"), "AU-dated")
            .await
            .unwrap()
            .is_err(),
        "a date in the closed period is refused as on the order screen"
    );
    assert_eq!(received(&id).await, d("0"), "nothing is written");
    record_manual(&ctx, &pay, &on("2026-12-05"), "AU-dated")
        .await
        .unwrap()
        .unwrap();

    let (paid_at, admin): (String, Option<String>) = db::query!(
        "SELECT to_char(paid_at, 'YYYY-MM-DD HH24:MI'), admin_id FROM gp247_shop_order_transaction WHERE order_id = {id}"
    )
    .select_as()
    .await
    .unwrap()
    .into_iter()
    .next()
    .unwrap();
    assert_eq!(
        (paid_at.as_str(), admin.as_deref()),
        ("2026-12-05 08:00", Some("AU-dated"))
    );
    let by: String = db::query!("SELECT admin_id FROM gp247_shop_order_history WHERE order_id = {id}")
        .scalar()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(by, "AU-dated");
}

/// Whether the pay link of request `id` still takes money.
async fn payable(id: i64) -> bool {
    let request = support::payment::reload(id).await.to_domain();
    OrderBalancePurpose.still_payable(&request).await
}

/// The link of a balance stops taking money once its order is paid another way or canceled, and the open request is closed;
/// one that asks more than is still owed waits for the shop to correct it.
#[laravel::test(app = support::create)]
async fn a_balance_link_takes_no_money_the_order_no_longer_wants() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "LINK", "9").await;
    let ctx = context(nothing()).await;
    let mut asked = Vec::new();
    for id in ["OD-LINK-1", "OD-LINK-2", "OD-LINK-3"] {
        order(ROOT, id, PROCESSING, &[(&shirt, "1", "100")]).await;
        let request = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", id)).await;
        assert!(payable(request.id).await, "{id} is owed in full");
        asked.push(request.id);
    }

    db::query!("UPDATE gp247_shop_order SET received = 100 WHERE id = 'OD-LINK-1'")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_order SET status = {CANCELED} WHERE id = 'OD-LINK-2'")
        .update()
        .await
        .unwrap();
    db::query!("UPDATE gp247_shop_order SET received = 40 WHERE id = 'OD-LINK-3'")
        .update()
        .await
        .unwrap();
    for id in &asked {
        assert!(!payable(*id).await, "request {id}");
    }
    for id in ["OD-LINK-1", "OD-LINK-2", "OD-LINK-3"] {
        close_stale_checkouts(id).await.unwrap();
    }
    let mut left = Vec::new();
    for id in &asked {
        left.push(support::payment::reload(*id).await.status);
    }
    assert_eq!(left, ["cancelled", "cancelled", "open"]);
}

/// Money a gateway confirms for the balance of a canceled order is kept, and the shop reads that it must be given back.
#[laravel::test(app = support::create)]
async fn balance_money_for_a_canceled_order_is_said_in_its_history() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "LATE", "5").await;
    let id = order(ROOT, "OD-LATE", PROCESSING, &[(&shirt, "1", "100")]).await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", &id)).await;
    db::query!("UPDATE gp247_shop_order SET status = {CANCELED} WHERE id = {id}")
        .update()
        .await
        .unwrap();
    record_manual(&ctx, &request, &by_hand("100"), "admin-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(received(&id).await, d("100"));
    assert!(
        history(&id).await.iter().any(|line| line == PAID_AFTER_CANCEL),
        "{:?}",
        history(&id).await
    );
}

/// Goods first, money later: the link of an order that is done but not paid still takes the money, and stays open.
#[laravel::test(app = support::create)]
async fn an_order_done_before_it_is_paid_is_still_collected() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "LATER", "5").await;
    let id = order(ROOT, "OD-LATER", DONE, &[(&shirt, "1", "100")]).await;
    let ctx = context(nothing()).await;
    let request = new_request(&ctx, &order_draft("order.balance", "in", "100", "USD", &id)).await;
    close_stale_checkouts(&id).await.unwrap();
    assert!(payable(request.id).await);
    assert_eq!(support::payment::reload(request.id).await.status, "open");
}

/// A request that holds money can still be given more time; what the money was booked for cannot be changed.
#[laravel::test(app = support::create)]
async fn a_request_holding_money_keeps_its_purpose_but_not_its_date() {
    assert_test_database().await;
    currencies().await;
    let shirt = product(ROOT, "HELD", "5").await;
    let id = order(ROOT, "OD-HELD", PROCESSING, &[(&shirt, "1", "100")]).await;
    let ctx = context(nothing()).await;
    let mut asked = order_draft("order.balance", "in", "100", "USD", &id);
    let request = new_request(&ctx, &asked).await;
    record_manual(&ctx, &request, &by_hand("40"), "admin-1")
        .await
        .unwrap()
        .unwrap();
    asked.description = "Call before you come".into();
    let row = support::payment::reload(request.id).await;
    update(&ctx, &row, &asked, None)
        .await
        .unwrap()
        .expect("the text changes");
    let mut moved = asked.clone();
    (moved.purpose, moved.subject_type, moved.subject_id) = ("free".into(), String::new(), String::new());
    let refused = update(&ctx, &row, &moved, None)
        .await
        .unwrap()
        .expect_err("the purpose is kept");
    assert_eq!(refused[0].field, "purpose");

    let mut free = draft("free", "in", "10", "USD", "");
    let request = new_request(&ctx, &free).await;
    record_manual(&ctx, &request, &by_hand("4"), "admin-1")
        .await
        .unwrap()
        .unwrap();
    free.subject_type = "shop_order".into();
    let row = support::payment::reload(request.id).await;
    update(&ctx, &row, &free, None)
        .await
        .unwrap()
        .expect("a type without an id names nothing");
}
