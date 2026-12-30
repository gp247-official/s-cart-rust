//! Refunds through the gateway that collected the money, and refunds of payments the purpose owner holds outside the
//! request (S-Cart PHP `refundViaGateway`, `refundableAmount`, `refundFromSource`), plus the idempotency keys the
//! core gives gateways.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-story US-payment-request-refund-source
// @aidlc-adr ADR-payment-request-gateway-capability

use laravel::numeric::Decimal;
use laravel::time::Timestamp;

use super::currency::minor_units;
use super::model::{Direction, MANUAL_GATEWAY, MovementType, PaymentMovement, PaymentRequest};
use super::rules::PaymentRule;

/// What is left to refund of collection `original`, given the movements of its request (never negative).
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn refundable(original: &PaymentMovement, movements: &[PaymentMovement]) -> Decimal {
    let zero = Decimal::from(0);
    if original.kind != MovementType::Collect {
        return zero;
    }
    let refunded: Decimal = movements
        .iter()
        .filter(|m| m.kind == MovementType::Refund && m.refund_of == Some(original.id))
        .map(|m| m.amount.clone())
        .sum();
    let left = &original.amount - &refunded;
    if left < zero { zero } else { left }
}

/// Number of refunds already recorded against `original`.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn refunds_of(original: &PaymentMovement, movements: &[PaymentMovement]) -> usize {
    movements
        .iter()
        .filter(|m| m.kind == MovementType::Refund && m.refund_of == Some(original.id))
        .count()
}

/// Checks a refund of `amount` (rounded) from collection `original` of `request` through its gateway.
///
/// # Errors
///
/// [`PaymentRule::NotRefundable`] for another request's movement, a movement that is not a collection, money
/// recorded by hand or a gateway that cannot refund; [`PaymentRule::RefundTooLarge`] for nothing or more than what is
/// left.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn check_gateway_refund(
    request: &PaymentRequest,
    original: &PaymentMovement,
    amount: &Decimal,
    left: &Decimal,
    gateway_refunds: bool,
) -> Result<(), PaymentRule> {
    // WHY not manual: money recorded by hand was paid outside the system, there is no gateway to give it back through.
    if original.request_id != request.id
        || original.kind != MovementType::Collect
        || original.gateway == MANUAL_GATEWAY
        || original.gateway_ref.as_deref().is_none_or(str::is_empty)
        || !gateway_refunds
    {
        return Err(PaymentRule::NotRefundable);
    }
    if *amount <= Decimal::from(0) || amount > left {
        return Err(PaymentRule::RefundTooLarge);
    }
    Ok(())
}

/// Most a refund from a source may give back: what the request still has to pay out, capped by the source.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn source_refund_cap(request: &PaymentRequest, source_left: &Decimal) -> Decimal {
    let outstanding = request.outstanding();
    if &outstanding < source_left {
        outstanding
    } else {
        source_left.clone()
    }
}

/// Checks a refund of `amount` from a source of `request` (a request `out` that still takes money).
///
/// # Errors
///
/// [`PaymentRule::NotPayable`] when the request is not `out`, is settled, cancelled or expired;
/// [`PaymentRule::RefundTooLarge`] above [`source_refund_cap`].
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
pub fn check_source_refund(
    request: &PaymentRequest,
    amount: &Decimal,
    source_left: &Decimal,
    now: Timestamp,
) -> Result<(), PaymentRule> {
    if request.direction != Direction::Out || !request.accepts_money(now) || request.is_settled() {
        return Err(PaymentRule::NotPayable);
    }
    if *amount <= Decimal::from(0) || *amount > source_refund_cap(request, source_left) {
        return Err(PaymentRule::RefundTooLarge);
    }
    Ok(())
}

/// Key of a collect session: one per request, amount, currency and hour, so a payer retrying within the hour reuses
/// the session (PHP Stripe key `gp247-payreq-<id>-<minor>-<cur>-<YmdH>`).
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn collect_key(request_id: i64, outstanding: &Decimal, precision: u32, currency: &str, now: Timestamp) -> String {
    let hour = now.strftime("%Y%m%d%H");
    format!(
        "gp247-payreq-{request_id}-{}-{currency}-{hour}",
        minor_units(outstanding, precision)
    )
}

/// Key of the `earlier`+1-th refund of collection `movement_id` for `amount`.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn refund_key(movement_id: i64, earlier: usize, amount: &Decimal, precision: u32) -> String {
    format!(
        "gp247-payreq-refund-{movement_id}-{earlier}-{}",
        minor_units(amount, precision)
    )
}

/// Key of a refund from a source, given `source_digest`, the hex SHA-256 of its gateway reference (PHP uses SHA-1;
/// SHA-256 here, same shape — no SHA-1 in the workspace). The caller hashes the reference with
/// `application::digest::sha256_hex`, so this layer stays free of hashing crates.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub fn source_refund_key(
    request_id: i64,
    source_digest: &str,
    earlier_payouts: usize,
    amount: &Decimal,
    precision: u32,
) -> String {
    let short = source_digest.get(..12).unwrap_or(source_digest);
    format!(
        "gp247-src-refund-{request_id}-{short}-{earlier_payouts}-{}",
        minor_units(amount, precision)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payment_request::domain::model::RequestStatus;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn movement(id: i64, kind: MovementType, amount: &str, refund_of: Option<i64>) -> PaymentMovement {
        PaymentMovement {
            id,
            request_id: 1,
            kind,
            amount: d(amount),
            gateway: "PayService".into(),
            gateway_ref: Some(format!("ref-{id}")),
            refund_of,
            paid_at: None,
            admin_id: None,
        }
    }

    fn request(direction: Direction, settled: &str) -> PaymentRequest {
        PaymentRequest {
            id: 1,
            direction,
            amount: d("100"),
            currency: "USD".into(),
            settled_amount: d(settled),
            status: RequestStatus::PartiallySettled,
            purpose: "free".into(),
            subject_type: None,
            subject_id: None,
            store_id: "1".into(),
            gateway: None,
            gateway_ref: None,
            expires_at: None,
            cancelled_at: None,
        }
    }

    #[test]
    fn what_is_left_counts_only_refunds_of_that_collection() {
        let paid = movement(1, MovementType::Collect, "80", None);
        let all = vec![
            paid.clone(),
            movement(2, MovementType::Refund, "30", Some(1)),
            movement(3, MovementType::Refund, "5", Some(9)),
        ];
        assert_eq!(refundable(&paid, &all), d("50"));
        assert_eq!(refunds_of(&paid, &all), 1);
        assert_eq!(refundable(&movement(4, MovementType::Payout, "10", None), &all), d("0"));
    }

    #[test]
    fn only_a_gateway_collection_of_the_request_is_refunded_up_to_what_is_left() {
        let req = request(Direction::In, "80");
        let paid = movement(1, MovementType::Collect, "80", None);
        assert_eq!(check_gateway_refund(&req, &paid, &d("50"), &d("50"), true), Ok(()));
        assert_eq!(
            check_gateway_refund(&req, &paid, &d("50.01"), &d("50"), true),
            Err(PaymentRule::RefundTooLarge)
        );
        assert_eq!(
            check_gateway_refund(&req, &paid, &d("0"), &d("50"), true),
            Err(PaymentRule::RefundTooLarge)
        );
        assert_eq!(
            check_gateway_refund(&req, &paid, &d("5"), &d("50"), false),
            Err(PaymentRule::NotRefundable)
        );
        let by_hand = PaymentMovement {
            gateway: MANUAL_GATEWAY.into(),
            ..paid.clone()
        };
        assert_eq!(
            check_gateway_refund(&req, &by_hand, &d("5"), &d("50"), true),
            Err(PaymentRule::NotRefundable)
        );
        let elsewhere = PaymentMovement { request_id: 2, ..paid };
        assert_eq!(
            check_gateway_refund(&req, &elsewhere, &d("5"), &d("50"), true),
            Err(PaymentRule::NotRefundable)
        );
    }

    #[test]
    fn a_source_refund_is_capped_by_the_request_and_the_source() {
        let now = Timestamp::from_second(10).unwrap();
        let req = request(Direction::Out, "70");
        assert_eq!(source_refund_cap(&req, &d("50")), d("30"));
        assert_eq!(source_refund_cap(&req, &d("20")), d("20"));
        assert_eq!(check_source_refund(&req, &d("30"), &d("50"), now), Ok(()));
        assert_eq!(
            check_source_refund(&req, &d("31"), &d("50"), now),
            Err(PaymentRule::RefundTooLarge)
        );
        assert_eq!(
            check_source_refund(&request(Direction::In, "0"), &d("1"), &d("50"), now),
            Err(PaymentRule::NotPayable)
        );
    }

    #[test]
    fn keys_are_stable_for_the_same_inputs() {
        let now = Timestamp::from_second(1_765_000_000).unwrap();
        assert_eq!(
            collect_key(12, &d("150000"), 0, "VND", now),
            "gp247-payreq-12-150000-VND-2025120605"
        );
        assert_eq!(refund_key(5, 1, &d("12.5"), 2), "gp247-payreq-refund-5-1-1250");
        // WHY: hex SHA-256 of "pi_123"; the hashing itself is tested in `application::digest`.
        let digest = "8bbf7c44c84adb6111948a0baed19b14e68260a6a66d35d0a9d2f83450a98fd2";
        let key = source_refund_key(3, digest, 0, &d("10"), 2);
        assert_eq!(key, source_refund_key(3, digest, 0, &d("10"), 2));
        assert_eq!(key, "gp247-src-refund-3-8bbf7c44c84a-0-1000");
        assert_eq!(
            source_refund_key(3, "abc", 0, &d("10"), 2),
            "gp247-src-refund-3-abc-0-1000"
        );
    }
}
