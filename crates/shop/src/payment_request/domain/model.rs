//! A payment request and the money movements recorded against it (S-Cart PHP `PaymentRequest`, `PaymentMovement`):
//! plain values the rules read, without database access.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-story US-payment-request-movement-ledger
// @aidlc-adr ADR-payment-request-module-and-money

use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Gateway key of money recorded by hand; always available.
pub const MANUAL_GATEWAY: &str = "manual";

/// Which way the money of a request goes.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Money comes in (collect).
    In,
    /// Money goes out (pay out, refund).
    Out,
}

impl Direction {
    /// Stored value.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn as_str(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Out => "out",
        }
    }

    /// The direction stored as `value`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "in" => Some(Self::In),
            "out" => Some(Self::Out),
            _ => None,
        }
    }

    /// The movement that settles a request of this direction.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn settling_type(self) -> MovementType {
        match self {
            Self::In => MovementType::Collect,
            Self::Out => MovementType::Payout,
        }
    }
}

/// Kind of a movement; the amount is always positive and the meaning is here.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementType {
    /// Money received for a request `in`.
    Collect,
    /// Money paid for a request `out`.
    Payout,
    /// Money given back from an earlier collection or payout.
    Refund,
}

impl MovementType {
    /// Stored value.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collect => "collect",
            Self::Payout => "payout",
            Self::Refund => "refund",
        }
    }

    /// The type stored as `value`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "collect" => Some(Self::Collect),
            "payout" => Some(Self::Payout),
            "refund" => Some(Self::Refund),
            _ => None,
        }
    }
}

/// How a movement was made.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MovementMethod {
    /// Through a payment gateway.
    Gateway,
    /// Recorded by an administrator (bank transfer, cash).
    Manual,
}

impl MovementMethod {
    /// Stored value.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gateway => "gateway",
            Self::Manual => "manual",
        }
    }
}

/// Stored status of a request; `expired` is never stored (see [`DisplayStatus`]).
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    /// No money yet.
    Open,
    /// Some money, less than the amount.
    PartiallySettled,
    /// The whole amount (or more).
    Settled,
    /// Cancelled before any money moved.
    Cancelled,
}

impl RequestStatus {
    /// Stored value.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::PartiallySettled => "partially_settled",
            Self::Settled => "settled",
            Self::Cancelled => "cancelled",
        }
    }

    /// The status stored as `value`; unknown values read as open (as PHP compares strings).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "partially_settled" => Self::PartiallySettled,
            "settled" => Self::Settled,
            "cancelled" => Self::Cancelled,
            _ => Self::Open,
        }
    }
}

/// Status as screens show it: an open request past its due time shows as expired.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayStatus {
    /// No money yet.
    Open,
    /// Some money.
    PartiallySettled,
    /// Fully paid.
    Settled,
    /// Cancelled.
    Cancelled,
    /// Open past its due time.
    Expired,
}

impl DisplayStatus {
    /// Value used by filters and badges.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::PartiallySettled => "partially_settled",
            Self::Settled => "settled",
            Self::Cancelled => "cancelled",
            Self::Expired => "expired",
        }
    }
}

/// A payment request as the rules see it.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentRequest {
    /// Id.
    pub id: i64,
    /// Direction (locked once money moved).
    pub direction: Direction,
    /// Requested amount, rounded to the currency precision.
    pub amount: Decimal,
    /// ISO currency code (upper case).
    pub currency: String,
    /// Money settled so far (collections or payouts minus refunds).
    pub settled_amount: Decimal,
    /// Stored status.
    pub status: RequestStatus,
    /// Purpose key.
    pub purpose: String,
    /// Subject type the purpose owner reads (opaque to this Unit).
    pub subject_type: Option<String>,
    /// Subject id.
    pub subject_id: Option<String>,
    /// Owning store.
    pub store_id: String,
    /// Gateway key used for the request (empty until one is used).
    pub gateway: Option<String>,
    /// Reference of the gateway session started last.
    pub gateway_ref: Option<String>,
    /// Due time.
    pub expires_at: Option<Timestamp>,
    /// When the request was cancelled.
    pub cancelled_at: Option<Timestamp>,
}

impl PaymentRequest {
    /// Whether it is open past its due time at `now`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn is_expired(&self, now: Timestamp) -> bool {
        self.status == RequestStatus::Open && self.expires_at.is_some_and(|due| due < now)
    }

    /// Whether it was cancelled.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn is_cancelled(&self) -> bool {
        self.status == RequestStatus::Cancelled
    }

    /// Whether the whole amount was settled.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn is_settled(&self) -> bool {
        self.status == RequestStatus::Settled
    }

    /// Whether it still takes money at `now` (neither cancelled nor expired).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn accepts_money(&self, now: Timestamp) -> bool {
        !self.is_cancelled() && !self.is_expired(now)
    }

    /// What is still owed (never negative).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn outstanding(&self) -> Decimal {
        let left = &self.amount - &self.settled_amount;
        if left < Decimal::from(0) {
            Decimal::from(0)
        } else {
            left
        }
    }

    /// Status shown at `now`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn display_status(&self, now: Timestamp) -> DisplayStatus {
        if self.is_expired(now) {
            return DisplayStatus::Expired;
        }
        match self.status {
            RequestStatus::Open => DisplayStatus::Open,
            RequestStatus::PartiallySettled => DisplayStatus::PartiallySettled,
            RequestStatus::Settled => DisplayStatus::Settled,
            RequestStatus::Cancelled => DisplayStatus::Cancelled,
        }
    }
}

/// A recorded movement as the rules see it.
///
/// AI-DLC: unit payment-request · story US-payment-request-movement-ledger
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentMovement {
    /// Id.
    pub id: i64,
    /// Request it belongs to.
    pub request_id: i64,
    /// Kind.
    pub kind: MovementType,
    /// Positive amount in the request currency.
    pub amount: Decimal,
    /// Gateway key (`manual` by hand).
    pub gateway: String,
    /// Unique reference at the gateway, when it gave one.
    pub gateway_ref: Option<String>,
    /// For a refund through a gateway: the collection it gives back.
    pub refund_of: Option<i64>,
    /// When the money moved, as typed by hand or told by the gateway.
    pub paid_at: Option<Timestamp>,
    /// Administrator who recorded it (`None`: a gateway).
    pub admin_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(status: RequestStatus, expires_at: Option<Timestamp>) -> PaymentRequest {
        PaymentRequest {
            id: 1,
            direction: Direction::In,
            amount: "100".parse().unwrap(),
            currency: "USD".into(),
            settled_amount: "30".parse().unwrap(),
            status,
            purpose: "free".into(),
            subject_type: None,
            subject_id: None,
            store_id: "1".into(),
            gateway: None,
            gateway_ref: None,
            expires_at,
            cancelled_at: None,
        }
    }

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    #[test]
    fn only_an_open_request_past_its_due_time_is_expired() {
        assert!(request(RequestStatus::Open, Some(at(10))).is_expired(at(11)));
        assert!(!request(RequestStatus::Open, Some(at(10))).is_expired(at(10)));
        assert!(!request(RequestStatus::Open, None).is_expired(at(11)));
        assert!(!request(RequestStatus::PartiallySettled, Some(at(10))).is_expired(at(11)));
        assert_eq!(
            request(RequestStatus::Open, Some(at(10))).display_status(at(11)),
            DisplayStatus::Expired
        );
        assert!(!request(RequestStatus::Open, Some(at(10))).accepts_money(at(11)));
        assert!(!request(RequestStatus::Cancelled, None).accepts_money(at(11)));
    }

    #[test]
    fn outstanding_is_never_negative() {
        let mut paid = request(RequestStatus::Settled, None);
        assert_eq!(paid.outstanding(), "70".parse().unwrap());
        paid.settled_amount = "120".parse().unwrap();
        assert_eq!(paid.outstanding(), Decimal::from(0));
    }

    #[test]
    fn stored_values_round_trip() {
        for d in [Direction::In, Direction::Out] {
            assert_eq!(Direction::parse(d.as_str()), Some(d));
        }
        for t in [MovementType::Collect, MovementType::Payout, MovementType::Refund] {
            assert_eq!(MovementType::parse(t.as_str()), Some(t));
        }
        for s in [
            RequestStatus::Open,
            RequestStatus::PartiallySettled,
            RequestStatus::Settled,
            RequestStatus::Cancelled,
        ] {
            assert_eq!(RequestStatus::parse(s.as_str()), s);
        }
        assert_eq!(Direction::parse("sideways"), None);
        assert_eq!(Direction::Out.settling_type(), MovementType::Payout);
        assert_eq!(MovementMethod::Manual.as_str(), "manual");
    }
}
