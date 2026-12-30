//! Rules for creating, changing and cancelling a payment request (S-Cart PHP `PaymentRequestService::create`,
//! `update`, `cancel`): the reasons a request is refused, each tied to the form field it is about.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-story US-payment-request-owner-validation
// @aidlc-adr ADR-payment-request-module-and-money

use laravel::numeric::Decimal;
use laravel::time::Timestamp;

use super::currency::{CurrencyCatalog, max_amount, normalize_code, round_amount};
use super::model::{Direction, PaymentRequest};

/// Longest subject type / subject id (columns `varchar(64)`).
pub const SUBJECT_MAX: usize = 64;
/// Longest party name / e-mail (columns `varchar(191)`).
pub const PARTY_MAX: usize = 191;
/// Longest party phone (column `varchar(50)`).
pub const PHONE_MAX: usize = 50;
/// Longest description.
pub const DESCRIPTION_MAX: usize = 5000;
/// Longest free reference / note of a movement.
pub const REFERENCE_MAX: usize = 191;
/// Longest note of a movement.
pub const NOTE_MAX: usize = 2000;

/// Why something about a payment request is refused; `code()` names the translation `admin.payment_request.rule.<code>`.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PaymentRule {
    /// A value is needed.
    #[error("required")]
    Required,
    /// The text is too long.
    #[error("too_long")]
    TooLong,
    /// Direction is neither `in` nor `out`.
    #[error("unknown_direction")]
    UnknownDirection,
    /// No purpose has this key.
    #[error("unknown_purpose")]
    UnknownPurpose,
    /// The purpose is registered but its owner is not available for the store.
    #[error("purpose_unavailable")]
    PurposeUnavailable,
    /// The purpose does not allow this direction.
    #[error("direction_not_allowed")]
    DirectionNotAllowed,
    /// The currency is not one requests may use.
    #[error("unknown_currency")]
    UnknownCurrency,
    /// The amount is not a decimal number.
    #[error("invalid_amount")]
    InvalidAmount,
    /// The amount is zero or negative after rounding.
    #[error("amount_not_positive")]
    AmountNotPositive,
    /// The amount does not fit the columns.
    #[error("amount_too_large")]
    AmountTooLarge,
    /// The subject type is not one the purpose names.
    #[error("invalid_subject_type")]
    InvalidSubjectType,
    /// The due time is already past.
    #[error("due_in_past")]
    DueInPast,
    /// The date and time cannot be read.
    #[error("invalid_date")]
    InvalidDate,
    /// The field cannot change once money has moved.
    #[error("locked")]
    Locked,
    /// The request already holds money (cannot be cancelled).
    #[error("holds_money")]
    HoldsMoney,
    /// The request is cancelled or expired.
    #[error("no_longer_takes_money")]
    NoLongerTakesMoney,
    /// The amount is more than what is still owed.
    #[error("exceeds_outstanding")]
    ExceedsOutstanding,
    /// A refund would give back more than was collected.
    #[error("refund_exceeds_collected")]
    RefundExceedsCollected,
    /// The movement cannot be refunded through a gateway.
    #[error("not_refundable")]
    NotRefundable,
    /// The refund is more than what is still refundable.
    #[error("refund_too_large")]
    RefundTooLarge,
    /// The request cannot be paid through a link (not `in`, settled, closed…).
    #[error("not_payable")]
    NotPayable,
    /// The payment is not a refund source of the request.
    #[error("not_a_refund_source")]
    NotARefundSource,
    /// The gateway cannot do this, refused or failed.
    #[error("gateway_unavailable")]
    GatewayUnavailable,
    /// The purpose owner refused the request (its message says why).
    #[error("owner_refused")]
    OwnerRefused,
    /// The administrator may not move money out.
    #[error("settle_out_denied")]
    SettleOutDenied,
    /// The gateway reference already belongs to money of another gateway or request.
    #[error("reference_conflict")]
    ReferenceConflict,
    /// The movement does not settle the request's direction (it changed meanwhile).
    #[error("kind_mismatch")]
    KindMismatch,
    /// The payer was sent to a gateway lately; its confirmation is awaited.
    #[error("awaiting_confirmation")]
    AwaitingConfirmation,
}

impl PaymentRule {
    /// Stable code (also the translation key suffix).
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn code(self) -> String {
        self.to_string()
    }
}

/// A refused value of a form field.
///
/// AI-DLC: unit payment-request · story US-payment-request-owner-validation
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Field name as the form posts it.
    pub field: &'static str,
    /// Why.
    pub rule: PaymentRule,
    /// Message a purpose owner gave instead of the rule's own text.
    pub message: Option<String>,
}

impl Problem {
    /// A problem of `field`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn new(field: &'static str, rule: PaymentRule) -> Self {
        Self {
            field,
            rule,
            message: None,
        }
    }

    /// A refusal by a purpose owner with its own message.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
    pub fn owner(field: &'static str, message: String) -> Self {
        Self {
            field,
            rule: PaymentRule::OwnerRefused,
            message: Some(message),
        }
    }
}

/// A request as the form submits it (texts as typed).
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RequestDraft {
    /// `in` / `out`.
    pub direction: String,
    /// Purpose key.
    pub purpose: String,
    /// Amount as typed.
    pub amount: String,
    /// Currency code.
    pub currency: String,
    /// Subject type (when the purpose names subjects).
    pub subject_type: String,
    /// Subject id.
    pub subject_id: String,
    /// Party name.
    pub party_name: String,
    /// Party e-mail (format checked at the edge).
    pub party_email: String,
    /// Party phone.
    pub party_phone: String,
    /// Description.
    pub description: String,
    /// Due time.
    pub expires_at: Option<Timestamp>,
}

/// What a purpose allows, as the rules need it.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurposeTerms {
    /// Allowed directions.
    pub directions: Vec<Direction>,
    /// Subject types the purpose names (empty: free optional subject).
    pub subject_types: Vec<String>,
    /// Whether the purpose may take new requests and money for the store.
    pub available: bool,
}

/// A request that passed the field rules.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewedRequest {
    /// Direction.
    pub direction: Direction,
    /// Purpose key.
    pub purpose: String,
    /// Amount rounded to the currency precision.
    pub amount: Decimal,
    /// Upper-case currency code.
    pub currency: String,
    /// Subject type.
    pub subject_type: Option<String>,
    /// Subject id.
    pub subject_id: Option<String>,
    /// Party name.
    pub party_name: Option<String>,
    /// Party e-mail.
    pub party_email: Option<String>,
    /// Party phone.
    pub party_phone: Option<String>,
    /// Description.
    pub description: Option<String>,
    /// Due time.
    pub expires_at: Option<Timestamp>,
}

/// `text` trimmed, `None` when empty, refused when longer than `max` characters.
fn optional(text: &str, max: usize, field: &'static str, problems: &mut Vec<Problem>) -> Option<String> {
    let text = text.trim();
    if text.chars().count() > max {
        problems.push(Problem::new(field, PaymentRule::TooLong));
        return None;
    }
    (!text.is_empty()).then(|| text.to_string())
}

/// Parses and rounds `text`; refused when not a positive decimal that fits the columns.
///
/// # Errors
///
/// [`PaymentRule::InvalidAmount`], [`PaymentRule::AmountNotPositive`] or [`PaymentRule::AmountTooLarge`].
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn parse_amount(text: &str, precision: u32) -> Result<Decimal, PaymentRule> {
    let parsed: Decimal = text.trim().parse().map_err(|_| PaymentRule::InvalidAmount)?;
    let rounded = round_amount(&parsed, precision);
    if rounded <= Decimal::from(0) {
        return Err(PaymentRule::AmountNotPositive);
    }
    if rounded > max_amount() {
        return Err(PaymentRule::AmountTooLarge);
    }
    Ok(rounded)
}

/// Checks a new or changed request. `purpose` is `None` when no purpose has the key; `creating` also refuses a
/// purpose that is unavailable for the store and a due time already past.
///
/// # Errors
///
/// Every refused field.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn review_draft(
    draft: &RequestDraft,
    purpose: Option<&PurposeTerms>,
    currencies: &CurrencyCatalog,
    creating: bool,
    now: Timestamp,
) -> Result<ReviewedRequest, Vec<Problem>> {
    let mut problems = Vec::new();
    let direction = Direction::parse(&draft.direction);
    if direction.is_none() {
        problems.push(Problem::new("direction", PaymentRule::UnknownDirection));
    }
    match purpose {
        None => problems.push(Problem::new("purpose", PaymentRule::UnknownPurpose)),
        Some(terms) if creating && !terms.available => {
            problems.push(Problem::new("purpose", PaymentRule::PurposeUnavailable));
        }
        Some(terms) if direction.is_some_and(|d| !terms.directions.contains(&d)) => {
            problems.push(Problem::new("purpose", PaymentRule::DirectionNotAllowed));
        }
        Some(_) => {}
    }
    let currency = normalize_code(&draft.currency);
    if !currencies.accepts(&currency) {
        problems.push(Problem::new("currency", PaymentRule::UnknownCurrency));
    }
    let amount = parse_amount(&draft.amount, currencies.precision(&currency))
        .map_err(|rule| problems.push(Problem::new("amount", rule)))
        .ok();
    let (subject_type, subject_id) = review_subject(draft, purpose, &mut problems);
    let party_name = optional(&draft.party_name, PARTY_MAX, "party_name", &mut problems);
    let party_email = optional(&draft.party_email, PARTY_MAX, "party_email", &mut problems);
    let party_phone = optional(&draft.party_phone, PHONE_MAX, "party_phone", &mut problems);
    let description = optional(&draft.description, DESCRIPTION_MAX, "description", &mut problems);
    if creating && draft.expires_at.is_some_and(|due| due < now) {
        problems.push(Problem::new("expires_at", PaymentRule::DueInPast));
    }
    match (direction, amount) {
        (Some(direction), Some(amount)) if problems.is_empty() => Ok(ReviewedRequest {
            direction,
            purpose: draft.purpose.trim().to_string(),
            amount,
            currency,
            subject_type,
            subject_id,
            party_name,
            party_email,
            party_phone,
            description,
            expires_at: draft.expires_at,
        }),
        _ => Err(problems),
    }
}

/// Subject of a request: required and typed when the purpose names subject types, free and optional otherwise.
fn review_subject(
    draft: &RequestDraft,
    purpose: Option<&PurposeTerms>,
    problems: &mut Vec<Problem>,
) -> (Option<String>, Option<String>) {
    let mut subject_type = optional(&draft.subject_type, SUBJECT_MAX, "subject_type", problems);
    let subject_id = optional(&draft.subject_id, SUBJECT_MAX, "subject_id", problems);
    let named = purpose.map(|terms| terms.subject_types.as_slice()).unwrap_or_default();
    if named.is_empty() {
        return (subject_type, subject_id);
    }
    // WHY: a purpose naming one subject type fills it in, as the PHP form does.
    if subject_type.is_none() && named.len() == 1 {
        subject_type = named.first().cloned();
    }
    match &subject_type {
        Some(kind) if !named.contains(kind) => {
            problems.push(Problem::new("subject_type", PaymentRule::InvalidSubjectType))
        }
        None => problems.push(Problem::new("subject_type", PaymentRule::Required)),
        Some(_) => {}
    }
    if subject_id.is_none() {
        problems.push(Problem::new("subject_id", PaymentRule::Required));
    }
    (subject_type, subject_id)
}

/// Refuses changing direction, amount or currency of a request that holds money.
///
/// # Errors
///
/// The first locked field that would change.
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn check_locked(current: &PaymentRequest, changed: &ReviewedRequest, holds_money: bool) -> Result<(), Problem> {
    if !holds_money {
        return Ok(());
    }
    if changed.direction != current.direction {
        return Err(Problem::new("direction", PaymentRule::Locked));
    }
    if changed.amount != current.amount {
        return Err(Problem::new("amount", PaymentRule::Locked));
    }
    if changed.currency != current.currency {
        return Err(Problem::new("currency", PaymentRule::Locked));
    }
    // WHY: the owner booked the money where the purpose and subject said; moved elsewhere, giving it back would not be
    // told to that owner.
    if changed.purpose != current.purpose {
        return Err(Problem::new("purpose", PaymentRule::Locked));
    }
    // A type without an id names nothing: the form sends one all the same.
    let named = |id: &Option<String>| id.as_deref().is_some_and(|id| !id.trim().is_empty());
    let same_type = changed.subject_type == current.subject_type || !named(&current.subject_id);
    if !same_type || changed.subject_id.as_deref().unwrap_or("") != current.subject_id.as_deref().unwrap_or("") {
        return Err(Problem::new("subject_id", PaymentRule::Locked));
    }
    Ok(())
}

/// Refuses cancelling a request that holds money.
///
/// # Errors
///
/// [`PaymentRule::HoldsMoney`].
///
/// AI-DLC: unit payment-request · story US-payment-request-admin-screen
pub fn check_cancel(holds_money: bool) -> Result<(), PaymentRule> {
    if holds_money {
        Err(PaymentRule::HoldsMoney)
    } else {
        Ok(())
    }
}

/// Checks a free text of a movement (reference, note).
///
/// # Errors
///
/// [`PaymentRule::TooLong`].
///
/// AI-DLC: unit payment-request · story US-payment-request-generic-money-request
pub fn movement_text(text: &str, max: usize) -> Result<Option<String>, PaymentRule> {
    let text = text.trim();
    if text.chars().count() > max {
        return Err(PaymentRule::TooLong);
    }
    Ok((!text.is_empty()).then(|| text.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::payment_request::domain::model::RequestStatus;

    fn now() -> Timestamp {
        Timestamp::from_second(1_000).unwrap()
    }

    fn draft() -> RequestDraft {
        RequestDraft {
            direction: "in".into(),
            purpose: "free".into(),
            amount: "150000.4".into(),
            currency: "vnd".into(),
            party_name: " Ana ".into(),
            ..RequestDraft::default()
        }
    }

    fn free() -> PurposeTerms {
        PurposeTerms {
            directions: vec![Direction::In, Direction::Out],
            subject_types: vec![],
            available: true,
        }
    }

    fn vnd() -> CurrencyCatalog {
        CurrencyCatalog::new([("VND", 0), ("USD", 2)])
    }

    fn fields(problems: &[Problem]) -> Vec<(&str, PaymentRule)> {
        problems.iter().map(|p| (p.field, p.rule)).collect()
    }

    #[test]
    fn a_valid_draft_is_rounded_to_the_currency_precision() {
        let reviewed = review_draft(&draft(), Some(&free()), &vnd(), true, now()).unwrap();
        assert_eq!(reviewed.amount, "150000".parse().unwrap());
        assert_eq!(reviewed.currency, "VND");
        assert_eq!(reviewed.party_name.as_deref(), Some("Ana"));
        assert_eq!(reviewed.subject_type, None);
    }

    #[test]
    fn unknown_values_are_refused_on_their_field() {
        let bad = RequestDraft {
            direction: "up".into(),
            currency: "EUR".into(),
            amount: "1,5".into(),
            expires_at: Some(Timestamp::from_second(10).unwrap()),
            ..draft()
        };
        let problems = review_draft(&bad, None, &vnd(), true, now()).unwrap_err();
        assert_eq!(
            fields(&problems),
            vec![
                ("direction", PaymentRule::UnknownDirection),
                ("purpose", PaymentRule::UnknownPurpose),
                ("currency", PaymentRule::UnknownCurrency),
                ("amount", PaymentRule::InvalidAmount),
                ("expires_at", PaymentRule::DueInPast),
            ]
        );
        let tiny = RequestDraft {
            amount: "0.4".into(),
            ..draft()
        };
        assert_eq!(
            fields(&review_draft(&tiny, Some(&free()), &vnd(), true, now()).unwrap_err()),
            vec![("amount", PaymentRule::AmountNotPositive)]
        );
    }

    #[test]
    fn a_purpose_must_allow_the_direction_and_be_available_to_create() {
        let only_out = PurposeTerms {
            directions: vec![Direction::Out],
            ..free()
        };
        assert_eq!(
            fields(&review_draft(&draft(), Some(&only_out), &vnd(), true, now()).unwrap_err()),
            vec![("purpose", PaymentRule::DirectionNotAllowed)]
        );
        let gone = PurposeTerms {
            available: false,
            ..free()
        };
        assert_eq!(
            fields(&review_draft(&draft(), Some(&gone), &vnd(), true, now()).unwrap_err()),
            vec![("purpose", PaymentRule::PurposeUnavailable)]
        );
        assert!(review_draft(&draft(), Some(&gone), &vnd(), false, now()).is_ok());
    }

    #[test]
    fn a_purpose_naming_subjects_requires_one() {
        let orders = PurposeTerms {
            subject_types: vec!["shop_order".into()],
            ..free()
        };
        assert_eq!(
            fields(&review_draft(&draft(), Some(&orders), &vnd(), true, now()).unwrap_err()),
            vec![("subject_id", PaymentRule::Required)]
        );
        let given = RequestDraft {
            subject_id: "ORD-1".into(),
            ..draft()
        };
        let reviewed = review_draft(&given, Some(&orders), &vnd(), true, now()).unwrap();
        assert_eq!(reviewed.subject_type.as_deref(), Some("shop_order"));
        let wrong = RequestDraft {
            subject_type: "customer".into(),
            ..given
        };
        assert_eq!(
            fields(&review_draft(&wrong, Some(&orders), &vnd(), true, now()).unwrap_err()),
            vec![("subject_type", PaymentRule::InvalidSubjectType)]
        );
    }

    #[test]
    fn long_texts_are_refused() {
        let long = RequestDraft {
            party_phone: "9".repeat(PHONE_MAX + 1),
            ..draft()
        };
        assert_eq!(
            fields(&review_draft(&long, Some(&free()), &vnd(), true, now()).unwrap_err()),
            vec![("party_phone", PaymentRule::TooLong)]
        );
        assert_eq!(
            movement_text(&"x".repeat(REFERENCE_MAX + 1), REFERENCE_MAX),
            Err(PaymentRule::TooLong)
        );
        assert_eq!(movement_text("  ", REFERENCE_MAX), Ok(None));
    }

    #[test]
    fn money_locks_direction_amount_and_currency_and_blocks_cancelling() {
        let current = PaymentRequest {
            id: 1,
            direction: Direction::In,
            amount: "150000".parse().unwrap(),
            currency: "VND".into(),
            settled_amount: "1".parse().unwrap(),
            status: RequestStatus::PartiallySettled,
            purpose: "free".into(),
            subject_type: None,
            subject_id: None,
            store_id: "1".into(),
            gateway: None,
            gateway_ref: None,
            expires_at: None,
            cancelled_at: None,
        };
        let same = review_draft(&draft(), Some(&free()), &vnd(), false, now()).unwrap();
        assert_eq!(check_locked(&current, &same, true), Ok(()));
        let more = ReviewedRequest {
            amount: "200000".parse().unwrap(),
            ..same.clone()
        };
        assert_eq!(
            check_locked(&current, &more, true),
            Err(Problem::new("amount", PaymentRule::Locked))
        );
        assert_eq!(check_locked(&current, &more, false), Ok(()));
        assert_eq!(check_cancel(true), Err(PaymentRule::HoldsMoney));
        assert_eq!(check_cancel(false), Ok(()));
    }
}
