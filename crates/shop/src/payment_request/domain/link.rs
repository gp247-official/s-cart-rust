//! The payment link of a request and what its public page shows (S-Cart PHP `issuePublicLink`, `assertPayable`,
//! `servingStoreId`, `ShopPaymentRequestController`).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-link
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-adr ADR-payment-request-admin-and-pay-page

use std::time::Duration;

use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Serialize;

use super::model::{Direction, PaymentRequest, RequestStatus};
use super::rules::PaymentRule;

/// Length of a link token (`laravel::str::random`, 62 symbols ⇒ about 256 bits).
pub const TOKEN_LENGTH: usize = 43;
/// How long the page waits for the gateway's confirmation after the payer was sent to pay.
pub const AWAITING_WINDOW: Duration = Duration::from_secs(3600);

/// Whether `token` has the shape of a link token (`[A-Za-z0-9_-]{20,100}`, as the PHP route).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn is_token_shape(token: &str) -> bool {
    (20..=100).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Checks that a payer can still pay `request` through a link.
///
/// # Errors
///
/// [`PaymentRule::NotPayable`] unless the request collects money, still takes money, is not settled and owes
/// something; [`PaymentRule::PurposeUnavailable`] when its purpose owner is gone.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn check_payable(request: &PaymentRequest, settleable: bool, now: Timestamp) -> Result<(), PaymentRule> {
    if request.direction != Direction::In
        || !request.accepts_money(now)
        || request.is_settled()
        || request.outstanding() <= Decimal::from(0)
    {
        return Err(PaymentRule::NotPayable);
    }
    if !settleable {
        return Err(PaymentRule::PurposeUnavailable);
    }
    Ok(())
}

/// The store whose domain serves the pages of a request of `store_id`: the store itself when it has its own domain,
/// the root store otherwise (`has_domain` is `None` for an unknown store, which serves itself so nothing matches).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub fn serving_store(store_id: &str, root: &str, has_domain: Option<bool>) -> String {
    if store_id.is_empty() || store_id == root {
        return root.to_string();
    }
    match has_domain {
        Some(false) => root.to_string(),
        _ => store_id.to_string(),
    }
}

/// What the public page of a request shows.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PayState {
    /// Fully paid.
    Settled,
    /// Cancelled.
    Cancelled,
    /// Past its due time.
    Expired,
    /// The payer was sent to a gateway lately; waiting for its confirmation.
    Awaiting,
    /// Can be paid.
    Payable,
    /// Cannot be paid any more for another reason (purpose gone).
    Closed,
}

/// The state shown at `now`; `sent_at` is when the payer was last sent to a gateway.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub fn pay_state(request: &PaymentRequest, settleable: bool, sent_at: Option<Timestamp>, now: Timestamp) -> PayState {
    if request.is_settled() {
        return PayState::Settled;
    }
    if request.is_cancelled() {
        return PayState::Cancelled;
    }
    if request.is_expired(now) {
        return PayState::Expired;
    }
    let waiting = request.status == RequestStatus::Open
        && request.gateway_ref.as_deref().is_some_and(|r| !r.is_empty())
        && sent_at.is_some_and(|sent| {
            now.duration_since(sent).as_secs() < i64::try_from(AWAITING_WINDOW.as_secs()).unwrap_or(i64::MAX)
        });
    if waiting {
        return PayState::Awaiting;
    }
    if check_payable(request, settleable, now).is_ok() {
        PayState::Payable
    } else {
        PayState::Closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    fn request(direction: Direction, status: RequestStatus, settled: &str) -> PaymentRequest {
        PaymentRequest {
            id: 1,
            direction,
            amount: "100".parse().unwrap(),
            currency: "USD".into(),
            settled_amount: settled.parse().unwrap(),
            status,
            purpose: "free".into(),
            subject_type: None,
            subject_id: None,
            store_id: "s2".into(),
            gateway: None,
            gateway_ref: None,
            expires_at: Some(at(1_000)),
            cancelled_at: None,
        }
    }

    #[test]
    fn tokens_have_a_fixed_shape() {
        assert!(is_token_shape(&"a".repeat(TOKEN_LENGTH)));
        assert!(is_token_shape("abc_DEF-0123456789xyz"));
        assert!(!is_token_shape("short"));
        assert!(!is_token_shape(&"a".repeat(101)));
        assert!(!is_token_shape("abcdefghijklmnopqrstu/"));
    }

    #[test]
    fn only_an_open_collection_that_owes_money_is_payable() {
        let open = request(Direction::In, RequestStatus::Open, "0");
        assert_eq!(check_payable(&open, true, at(10)), Ok(()));
        assert_eq!(
            check_payable(&open, false, at(10)),
            Err(PaymentRule::PurposeUnavailable)
        );
        assert_eq!(check_payable(&open, true, at(2_000)), Err(PaymentRule::NotPayable));
        assert_eq!(
            check_payable(&request(Direction::Out, RequestStatus::Open, "0"), true, at(10)),
            Err(PaymentRule::NotPayable)
        );
        assert_eq!(
            check_payable(&request(Direction::In, RequestStatus::Settled, "100"), true, at(10)),
            Err(PaymentRule::NotPayable)
        );
    }

    #[test]
    fn a_store_without_its_own_domain_is_served_by_the_root() {
        assert_eq!(serving_store("1", "1", None), "1");
        assert_eq!(serving_store("", "1", None), "1");
        assert_eq!(serving_store("s2", "1", Some(true)), "s2");
        assert_eq!(serving_store("s2", "1", Some(false)), "1");
        assert_eq!(serving_store("gone", "1", None), "gone");
    }

    #[test]
    fn the_page_waits_for_the_gateway_for_an_hour() {
        let mut sent = request(Direction::In, RequestStatus::Open, "0");
        sent.gateway_ref = Some("cs_1".into());
        assert_eq!(pay_state(&sent, true, Some(at(10)), at(20)), PayState::Awaiting);
        assert_eq!(pay_state(&sent, true, Some(at(10)), at(10 + 3_600)), PayState::Expired);
        sent.expires_at = None;
        assert_eq!(pay_state(&sent, true, Some(at(10)), at(10 + 3_600)), PayState::Payable);
        assert_eq!(pay_state(&sent, false, None, at(20)), PayState::Closed);
        assert_eq!(
            pay_state(
                &request(Direction::In, RequestStatus::Settled, "100"),
                true,
                None,
                at(20)
            ),
            PayState::Settled
        );
        assert_eq!(
            pay_state(
                &request(Direction::In, RequestStatus::Cancelled, "0"),
                true,
                None,
                at(20)
            ),
            PayState::Cancelled
        );
    }
}
