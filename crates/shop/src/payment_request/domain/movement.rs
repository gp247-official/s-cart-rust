//! What recording one movement does to a request (S-Cart PHP `PaymentRequestService::recordMovement`, `deriveStatus`):
//! refusals in the PHP order, money a gateway confirmed always kept with a reconciliation note, the new settled amount
//! and status.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-story US-payment-request-confirmed-money
// @aidlc-adr ADR-payment-request-movement-seam

use laravel::numeric::Decimal;
use laravel::time::Timestamp;

use super::model::{MANUAL_GATEWAY, MovementType, PaymentRequest, RequestStatus};
use super::rules::PaymentRule;

/// The movement about to be recorded.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementDraft {
    /// Kind.
    pub kind: MovementType,
    /// Positive amount already rounded to the currency precision.
    pub amount: Decimal,
    /// Gateway key.
    pub gateway: String,
    /// Money a gateway reports as already moved (never set for money recorded by hand).
    pub confirmed: bool,
}

/// What the purpose of the request allows when money moves.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurposeState {
    /// The owner is registered and available: money may be recorded by hand and the owner is told.
    pub settleable: bool,
    /// The purpose accepts more than the requested amount.
    pub allow_over: bool,
}

/// The outcome of recording a movement.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovementPlan {
    /// Settled amount after the movement.
    pub settled_after: Decimal,
    /// Status after the movement.
    pub status_after: RequestStatus,
    /// Gateway to set on the request (first gateway other than `manual`).
    pub gateway_after: Option<String>,
    /// Reconciliation note added to the movement when a gateway confirmed money the request did not expect.
    pub reconcile: Option<String>,
    /// Whether the purpose owner is told (only when it is settleable).
    pub notify_owner: bool,
}

/// Status derived from the money of a request (PHP `deriveStatus`).
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
pub fn derive_status(cancelled: bool, settled: &Decimal, amount: &Decimal) -> RequestStatus {
    if cancelled {
        RequestStatus::Cancelled
    } else if *settled <= Decimal::from(0) {
        RequestStatus::Open
    } else if settled >= amount {
        RequestStatus::Settled
    } else {
        RequestStatus::PartiallySettled
    }
}

/// Decides recording `draft` on `request` at `now`.
///
/// # Errors
///
/// [`PaymentRule::KindMismatch`] when a collection / payout does not settle the request's direction. When the money
/// is not confirmed by a gateway, the first of: [`PaymentRule::AmountNotPositive`],
/// [`PaymentRule::NoLongerTakesMoney`], [`PaymentRule::PurposeUnavailable`], [`PaymentRule::ExceedsOutstanding`],
/// [`PaymentRule::RefundExceedsCollected`]. Confirmed money is refused only when not positive.
///
/// AI-DLC: unit payment-request · story US-payment-request-confirmed-money
pub fn plan_movement(
    request: &PaymentRequest,
    draft: &MovementDraft,
    purpose: PurposeState,
    now: Timestamp,
) -> Result<MovementPlan, PaymentRule> {
    let zero = Decimal::from(0);
    if draft.amount <= zero {
        return Err(PaymentRule::AmountNotPositive);
    }
    // WHY: the caller chose the kind from what it read before the row lock; a direction changed meanwhile must not
    // turn money received into a payout (or the reverse).
    if draft.kind != MovementType::Refund && draft.kind != request.direction.settling_type() {
        return Err(PaymentRule::KindMismatch);
    }
    let signed = if draft.kind == MovementType::Refund {
        -draft.amount.clone()
    } else {
        draft.amount.clone()
    };
    let settled_after = &request.settled_amount + &signed;

    let accepts = request.accepts_money(now);
    let over = signed > zero && settled_after > request.amount && !purpose.allow_over;
    let below = settled_after < zero;
    let mut mismatches = Vec::new();
    if !accepts {
        mismatches.push(if request.is_cancelled() {
            "request is cancelled".to_string()
        } else {
            "request has expired".to_string()
        });
    }
    if !purpose.settleable {
        mismatches.push(format!("purpose \"{}\" is not available any more", request.purpose));
    }
    if over {
        mismatches.push(format!(
            "exceeds the requested {} {} (settled would be {})",
            request.amount, request.currency, settled_after
        ));
    }
    if below {
        mismatches.push("refund exceeds the amount collected".to_string());
    }
    if !mismatches.is_empty() && !draft.confirmed {
        return Err(if !accepts {
            PaymentRule::NoLongerTakesMoney
        } else if !purpose.settleable {
            PaymentRule::PurposeUnavailable
        } else if signed > zero {
            PaymentRule::ExceedsOutstanding
        } else {
            PaymentRule::RefundExceedsCollected
        });
    }

    let settled_after = if settled_after < zero { zero } else { settled_after };
    let status_after = derive_status(
        request.cancelled_at.is_some() || request.is_cancelled(),
        &settled_after,
        &request.amount,
    );
    let gateway_after = (request.gateway.as_deref().is_none_or(str::is_empty) && draft.gateway != MANUAL_GATEWAY)
        .then(|| draft.gateway.clone());
    let reconcile = (!mismatches.is_empty()).then(|| {
        format!(
            "Recorded as confirmed by {} although it {}",
            draft.gateway,
            mismatches.join("; ")
        )
    });
    Ok(MovementPlan {
        settled_after,
        status_after,
        gateway_after,
        reconcile,
        notify_owner: purpose.settleable,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payment_request::domain::model::Direction;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    fn request(settled: &str, status: RequestStatus) -> PaymentRequest {
        PaymentRequest {
            id: 7,
            direction: Direction::In,
            amount: d("100.00"),
            currency: "USD".into(),
            settled_amount: d(settled),
            status,
            purpose: "free".into(),
            subject_type: None,
            subject_id: None,
            store_id: "1".into(),
            gateway: None,
            gateway_ref: None,
            expires_at: Some(at(50)),
            cancelled_at: None,
        }
    }

    fn draft(kind: MovementType, amount: &str, confirmed: bool) -> MovementDraft {
        MovementDraft {
            kind,
            amount: d(amount),
            gateway: if confirmed {
                "PayService".into()
            } else {
                MANUAL_GATEWAY.into()
            },
            confirmed,
        }
    }

    const OPEN: PurposeState = PurposeState {
        settleable: true,
        allow_over: false,
    };

    #[test]
    fn status_follows_the_money() {
        assert_eq!(derive_status(false, &d("0"), &d("100")), RequestStatus::Open);
        assert_eq!(
            derive_status(false, &d("0.01"), &d("100")),
            RequestStatus::PartiallySettled
        );
        assert_eq!(derive_status(false, &d("100.00"), &d("100")), RequestStatus::Settled);
        assert_eq!(derive_status(false, &d("130"), &d("100")), RequestStatus::Settled);
        assert_eq!(derive_status(true, &d("0"), &d("100")), RequestStatus::Cancelled);
    }

    #[test]
    fn money_by_hand_settles_up_to_the_amount() {
        let plan = plan_movement(
            &request("40", RequestStatus::PartiallySettled),
            &draft(MovementType::Collect, "60", false),
            OPEN,
            at(10),
        )
        .unwrap();
        assert_eq!(plan.settled_after, d("100"));
        assert_eq!(plan.status_after, RequestStatus::Settled);
        assert_eq!(plan.gateway_after, None);
        assert_eq!(plan.reconcile, None);
        assert!(plan.notify_owner);
        assert_eq!(
            plan_movement(
                &request("40", RequestStatus::PartiallySettled),
                &draft(MovementType::Collect, "60.01", false),
                OPEN,
                at(10)
            ),
            Err(PaymentRule::ExceedsOutstanding)
        );
        let over = PurposeState {
            allow_over: true,
            ..OPEN
        };
        assert!(
            plan_movement(
                &request("40", RequestStatus::PartiallySettled),
                &draft(MovementType::Collect, "70", false),
                over,
                at(10)
            )
            .is_ok()
        );
    }

    #[test]
    fn refusals_follow_the_php_order() {
        let gone = PurposeState {
            settleable: false,
            allow_over: false,
        };
        assert_eq!(
            plan_movement(
                &request("0", RequestStatus::Open),
                &draft(MovementType::Collect, "500", false),
                gone,
                at(60)
            ),
            Err(PaymentRule::NoLongerTakesMoney)
        );
        assert_eq!(
            plan_movement(
                &request("0", RequestStatus::Open),
                &draft(MovementType::Collect, "500", false),
                gone,
                at(10)
            ),
            Err(PaymentRule::PurposeUnavailable)
        );
        assert_eq!(
            plan_movement(
                &request("10", RequestStatus::PartiallySettled),
                &draft(MovementType::Refund, "10.01", false),
                OPEN,
                at(10)
            ),
            Err(PaymentRule::RefundExceedsCollected)
        );
        assert_eq!(
            plan_movement(
                &request("0", RequestStatus::Open),
                &draft(MovementType::Collect, "0", true),
                OPEN,
                at(10)
            ),
            Err(PaymentRule::AmountNotPositive)
        );
    }

    #[test]
    fn confirmed_money_is_kept_with_a_note_even_when_late_or_over() {
        let mut cancelled = request("0", RequestStatus::Cancelled);
        cancelled.cancelled_at = Some(at(5));
        let plan = plan_movement(&cancelled, &draft(MovementType::Collect, "130", true), OPEN, at(10)).unwrap();
        assert_eq!(plan.settled_after, d("130"));
        assert_eq!(plan.status_after, RequestStatus::Cancelled);
        assert_eq!(plan.gateway_after.as_deref(), Some("PayService"));
        assert_eq!(
            plan.reconcile.as_deref(),
            Some(
                "Recorded as confirmed by PayService although it request is cancelled; exceeds the requested 100.00 USD (settled would be 130)"
            )
        );
        let gone = PurposeState {
            settleable: false,
            allow_over: false,
        };
        let orphan = plan_movement(
            &request("0", RequestStatus::Open),
            &draft(MovementType::Collect, "100", true),
            gone,
            at(10),
        )
        .unwrap();
        assert!(!orphan.notify_owner);
        assert_eq!(orphan.status_after, RequestStatus::Settled);
    }

    #[test]
    fn a_movement_must_settle_the_direction_of_the_request() {
        assert_eq!(
            plan_movement(
                &request("0", RequestStatus::Open),
                &draft(MovementType::Payout, "10", true),
                OPEN,
                at(10)
            ),
            Err(PaymentRule::KindMismatch)
        );
    }

    #[test]
    fn a_refund_lowers_the_settled_amount_and_never_below_zero() {
        let plan = plan_movement(
            &request("100", RequestStatus::Settled),
            &draft(MovementType::Refund, "30", true),
            OPEN,
            at(10),
        )
        .unwrap();
        assert_eq!(plan.settled_after, d("70"));
        assert_eq!(plan.status_after, RequestStatus::PartiallySettled);
        let all = plan_movement(
            &request("20", RequestStatus::PartiallySettled),
            &draft(MovementType::Refund, "50", true),
            OPEN,
            at(10),
        )
        .unwrap();
        assert_eq!(all.settled_after, d("0"));
        assert_eq!(all.status_after, RequestStatus::Open);
        assert!(all.reconcile.is_some());
    }
}
