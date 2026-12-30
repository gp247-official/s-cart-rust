//! Feature-Test: what the order purposes tell payment requests — a request must name an order of its store and
//! currency, the request screen shows the order with what is still owed or received, and only payments made through a
//! running gateway that refunds are offered as refund sources.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-payment-request-balance
// @aidlc-story US-SADM-order-payment-request-refund
// @aidlc-adr ADR-shop-admin-order-payment-ledger-seam

mod support;

use gp247_core::testing::assert_test_database;
use gp247_shop::payment::{Direction, PaymentPurpose, PaymentRequest, RequestStatus, RequestToCheck};
use gp247_shop::shop_admin::application::order::purposes::{OrderBalancePurpose, OrderRefundPurpose};
use gp247_shop::shop_admin::domain::order::status::NEW;
use laravel::db;
use laravel::numeric::Decimal;
use support::order::{ROOT, order, product};

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn check(
    subject_type: Option<&str>,
    subject: Option<&str>,
    store: &str,
    currency: &str,
    amount: &str,
) -> RequestToCheck {
    RequestToCheck {
        id: None,
        store_id: store.into(),
        direction: Direction::In,
        purpose: "order.balance".into(),
        amount: d(amount),
        currency: currency.into(),
        subject_type: subject_type.map(str::to_string),
        subject_id: subject.map(str::to_string),
    }
}

fn request(purpose: &str, subject: &str) -> PaymentRequest {
    PaymentRequest {
        id: 7,
        direction: Direction::Out,
        amount: d("10"),
        currency: "USD".into(),
        settled_amount: d("0"),
        status: RequestStatus::Open,
        purpose: purpose.into(),
        subject_type: Some("shop_order".into()),
        subject_id: Some(subject.into()),
        store_id: ROOT.into(),
        gateway: None,
        gateway_ref: None,
        expires_at: None,
        cancelled_at: None,
    }
}

#[laravel::test(app = support::create)]
async fn a_request_must_name_an_order_of_its_store_and_currency_within_its_ceiling() {
    assert_test_database().await;
    let shirt = product(ROOT, "PUR", "5").await;
    let id = order(ROOT, "OD-PUR", NEW, &[(&shirt, "1", "100")]).await;
    let balance = OrderBalancePurpose;

    let field = |r: Result<(), gp247_shop::payment::Rejected>| r.err().map(|e| (e.field, e.message));
    assert_eq!(
        field(
            balance
                .validate_request(&check(None, Some(&id), ROOT, "USD", "1"))
                .await
        ),
        Some((Some("subject_type"), "admin.order.payment_request_needs_order".into()))
    );
    assert_eq!(
        field(
            balance
                .validate_request(&check(Some("shop_order"), Some(" "), ROOT, "USD", "1"))
                .await
        ),
        Some((Some("subject_id"), "admin.order.payment_request_needs_order".into()))
    );
    assert_eq!(
        field(
            balance
                .validate_request(&check(Some("shop_order"), Some("OD-NONE"), ROOT, "USD", "1"))
                .await
        ),
        Some((Some("subject_id"), "admin.order.payment_request_order_missing".into()))
    );
    assert_eq!(
        field(
            balance
                .validate_request(&check(
                    Some("shop_order"),
                    Some(&id),
                    "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0B",
                    "USD",
                    "1"
                ))
                .await
        ),
        Some((Some("subject_id"), "admin.order.payment_request_other_store".into()))
    );
    assert_eq!(
        field(
            balance
                .validate_request(&check(Some("shop_order"), Some(&id), ROOT, "usd", "100"))
                .await
        ),
        None,
        "the currency is compared without case and the whole balance may be asked"
    );
    assert_eq!(balance.key(), "order.balance");
    assert_eq!(OrderRefundPurpose.directions(), &[Direction::Out]);
    assert!(balance.subject().is_some_and(|s| s.types[0].0 == "shop_order"));
}

#[laravel::test(app = support::create)]
async fn the_request_screen_shows_the_order_with_what_is_owed_or_received() {
    assert_test_database().await;
    let shirt = product(ROOT, "DESC", "5").await;
    let id = order(ROOT, "OD-DESC", NEW, &[(&shirt, "1", "100")]).await;
    db::query!("UPDATE gp247_shop_order SET received = 30 WHERE id = {id}")
        .update()
        .await
        .unwrap();

    let owed = OrderBalancePurpose
        .describe_subject(&request("order.balance", &id))
        .await
        .unwrap();
    let back = OrderRefundPurpose
        .describe_subject(&request("order.refund", &id))
        .await
        .unwrap();

    assert_eq!(owed.label, format!("#{id}"));
    assert_eq!(
        owed.url.as_deref(),
        Some(format!("/gp247_admin/order/detail/{id}").as_str())
    );
    assert_eq!(owed.suggested_amount, Some(d("70")));
    assert_eq!(back.suggested_amount, Some(d("30")));
    assert!(
        OrderBalancePurpose
            .describe_subject(&request("order.balance", "OD-NONE"))
            .await
            .is_none()
    );
}

#[laravel::test(app = support::create)]
async fn only_payments_of_a_running_gateway_that_refunds_are_refund_sources() {
    assert_test_database().await;
    let shirt = product(ROOT, "SRC", "5").await;
    let id = order(ROOT, "OD-SRC", NEW, &[(&shirt, "1", "100")]).await;
    let refund = OrderRefundPurpose;

    assert!(
        refund.refund_sources(&request("order.refund", &id)).await.is_empty(),
        "no payment yet"
    );
    db::query!(
        "INSERT INTO gp247_shop_order_transaction (id, order_id, type, amount, amount_base, method, gateway_transaction_id)
         VALUES ('TX-SRC', {id}, 'payment', 100, 100, 'GoneGateway', 'ref-1')"
    )
    .insert()
    .await
    .unwrap();
    assert!(
        refund.refund_sources(&request("order.refund", &id)).await.is_empty(),
        "a gateway that is not running cannot refund"
    );
    assert!(
        refund
            .refund_sources(&request("order.refund", "OD-NONE"))
            .await
            .is_empty()
    );
}
