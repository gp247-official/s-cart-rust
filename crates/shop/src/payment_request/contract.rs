//! Public contract of payment requests for gateways and purpose owners (`gp247_shop::payment`): the `payment`
//! capability (version 1) a gateway provides — collect, refund, pay out, each optional — and the purposes a package
//! registers to be told, in the same database transaction, when money of its requests moves.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-payment-request-purpose-registry
// @aidlc-story US-payment-request-owner-validation
// @aidlc-story US-payment-request-refund-source
// @aidlc-adr ADR-payment-request-gateway-capability
// @aidlc-adr ADR-payment-request-purpose-registry

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gp247_core::plugin_manager::application::capabilities::{Capability, ProviderOwner};
use laravel::config::Config;
use laravel::numeric::Decimal;
use serde::Serialize;

pub use super::domain::model::{
    Direction, MANUAL_GATEWAY, MovementMethod, MovementType, PaymentMovement, PaymentRequest, RequestStatus,
};
pub use super::domain::readiness::{Check as ReadinessCheck, CheckState, Fix as ReadinessFix};

/// A future the contract returns (boxed so the traits stay object safe).
pub type PaymentFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The `payment` capability, version 1 (service specification `payment_v1.openapi.yaml`).
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Debug, Clone, Copy)]
pub struct PaymentCapability;

impl Capability for PaymentCapability {
    const NAME: &'static str = "payment";
    const VERSION: u32 = 1;
    type Provider = dyn PaymentGateway;
}

/// Why a gateway did not do what was asked (logged; payers and administrators see a generic message). It must not
/// carry card data, secrets or whole upstream bodies.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GatewayError {
    /// The gateway refused (business answer, not retried).
    #[error("gateway refused: {0}")]
    Refused(String),
    /// The gateway could not be reached or answered badly.
    #[error("gateway unavailable: {0}")]
    Unavailable(String),
}

/// What a collect session is opened for.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectInput {
    /// What is still owed, in the request currency.
    pub amount: Decimal,
    /// Upper-case currency code.
    pub currency: String,
    /// Idempotency key the core gives (one per request, amount, currency and hour).
    pub idempotency_key: String,
    /// Payment link page the payer comes back to.
    pub return_url: String,
}

/// A session the payer is sent to.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CollectResult {
    /// `https` page of the gateway.
    pub redirect_url: String,
    /// Reference of the session (at most 191 characters).
    pub session_ref: String,
}

/// A refund asked of a gateway.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundInput {
    /// Gateway reference of the collection given back.
    pub collect_ref: String,
    /// Amount, in the request currency.
    pub amount: Decimal,
    /// Upper-case currency code.
    pub currency: String,
    /// Idempotency key the core gives.
    pub idempotency_key: String,
}

/// A refund a gateway accepted.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundResult {
    /// Unique reference of the refund at the gateway (at most 191 characters).
    pub refund_ref: String,
    /// `false` when the gateway settles it later.
    pub completed: bool,
}

/// A gateway that opens hosted payment sessions.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
pub trait Collects: Send + Sync {
    /// Opens a session to pay `input.amount` of `request`.
    fn collect<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a CollectInput,
    ) -> PaymentFuture<'a, Result<CollectResult, GatewayError>>;
}

/// A gateway that gives back money it collected.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub trait Refunds: Send + Sync {
    /// Refunds `input.amount` of collection `input.collect_ref` of `request`.
    fn refund<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a RefundInput,
    ) -> PaymentFuture<'a, Result<RefundResult, GatewayError>>;
}

/// A gateway that pays third parties (declared for the contract; no gateway does it yet, no screen offers it).
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
pub trait Payouts: Send + Sync {
    /// Pays `amount` of request `request` out.
    fn payout<'a>(
        &'a self,
        request: &'a PaymentRequest,
        amount: &'a Decimal,
    ) -> PaymentFuture<'a, Result<RefundResult, GatewayError>>;
}

/// What a checkout says about the order being paid.
///
/// AI-DLC: unit payment-request · story US-LW-checkout-payment-note
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckoutFacts {
    /// Store of the order.
    pub store_id: String,
    /// Upper-case currency code.
    pub currency: String,
    /// What the goods, taxes and delivery come to.
    pub total: Decimal,
    /// Country the order goes to (blank when unknown).
    pub country: String,
}

/// What a checkout shows beside the name of a gateway.
///
/// AI-DLC: unit payment-request · story US-LW-checkout-payment-note
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckoutInfo {
    /// Instructions for the shopper, as plain text.
    pub note: String,
    /// Image (blank when none).
    pub image_url: String,
}

/// A payment gateway. Its key is stored on requests and movements (`manual`, or the extension `configKey`, at most
/// 32 characters); only what its accessors return is offered.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
pub trait PaymentGateway: Send + Sync {
    /// Gateway key.
    fn key(&self) -> &str;
    /// Translation key of its name.
    fn label_key(&self) -> &str;
    /// Whether the store of `request` can use it (credentials set…); `true` by default.
    fn available_for<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, bool> {
        let _ = request;
        Box::pin(async { true })
    }
    /// Whether an order paid this way is complete once placed, its money coming later outside the site (cash on
    /// delivery, bank transfer); `false` by default.
    fn settles_offline(&self) -> bool {
        false
    }
    /// What a checkout shows for `store`; nothing by default.
    fn checkout_info<'a>(&'a self, store: &'a str) -> PaymentFuture<'a, CheckoutInfo> {
        let _ = store;
        Box::pin(async { CheckoutInfo::default() })
    }
    /// Whether a checkout of `facts` may offer it (an amount or a country it does not serve); `true` by default.
    fn offered_at_checkout<'a>(&'a self, facts: &'a CheckoutFacts) -> PaymentFuture<'a, bool> {
        let _ = facts;
        Box::pin(async { true })
    }
    /// Collect capability.
    fn collector(&self) -> Option<&dyn Collects> {
        None
    }
    /// Refund capability.
    fn refunder(&self) -> Option<&dyn Refunds> {
        None
    }
    /// Payout capability.
    fn payouts(&self) -> Option<&dyn Payouts> {
        None
    }
}

/// A request as a purpose owner checks it before it is saved.
///
/// AI-DLC: unit payment-request · story US-payment-request-owner-validation
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestToCheck {
    /// Id when an existing request changes.
    pub id: Option<i64>,
    /// Store of the request.
    pub store_id: String,
    /// Direction.
    pub direction: Direction,
    /// Purpose key.
    pub purpose: String,
    /// Amount, rounded.
    pub amount: Decimal,
    /// Currency.
    pub currency: String,
    /// Subject type.
    pub subject_type: Option<String>,
    /// Subject id.
    pub subject_id: Option<String>,
}

/// A refusal by a purpose owner, tied to the form field it is about (`None`: the amount).
///
/// AI-DLC: unit payment-request · story US-payment-request-owner-validation
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Rejected {
    /// Field (`subject_id`, `subject_type`, `amount`, `currency`…).
    pub field: Option<&'static str>,
    /// Translation key or text shown under the field.
    pub message: String,
}

/// The subject field a purpose asks for.
///
/// AI-DLC: unit payment-request · story US-payment-request-owner-validation
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubjectSpec {
    /// Subject types with the translation key of their name.
    pub types: Vec<(String, String)>,
    /// Translation key of the field label (e.g. "Order id").
    pub label_key: String,
    /// Translation key of the hint telling where to find the id.
    pub help_key: Option<String>,
}

/// How a purpose owner shows the subject of a request.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubjectView {
    /// Text.
    pub label: String,
    /// Admin link.
    pub url: Option<String>,
    /// Amount the owner suggests.
    pub suggested_amount: Option<Decimal>,
}

/// A payment the owner holds outside the request that a gateway can refund.
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefundSource {
    /// Gateway key.
    pub gateway: String,
    /// Reference of the payment at the gateway.
    pub gateway_ref: String,
    /// What is left to refund.
    pub refundable: Decimal,
    /// Text shown on the button.
    pub label: String,
}

/// A purpose: the business that owns some requests and records their money in its own ledger.
///
/// `on_settled` / `on_reversed` run inside the database transaction that records the movement: their queries join it
/// on their own, an error rolls the movement back. They must be idempotent and must not write from `task::spawn`.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
pub trait PaymentPurpose: Send + Sync + 'static {
    /// Key (at most 64 characters), stored on requests.
    fn key(&self) -> &str;
    /// Translation key of its name.
    fn label_key(&self) -> &str;
    /// Directions it allows.
    fn directions(&self) -> &[Direction];
    /// Whether it accepts more than the requested amount.
    fn allow_over(&self) -> bool {
        false
    }
    /// The subject field it asks for (`None`: free, optional subject).
    fn subject(&self) -> Option<SubjectSpec> {
        None
    }
    /// Whether its owner is ready (its tables exist…); `true` by default.
    fn available(&self) -> PaymentFuture<'_, bool> {
        Box::pin(async { true })
    }
    /// Whether an administrator may create such a request by hand; `true` by default.
    fn offered_by_hand(&self) -> bool {
        true
    }
    /// Whether `request` may still be paid now — asked before a payer is sent to a gateway, so the owner can stop money
    /// for something cancelled or already paid another way; `true` by default.
    fn still_payable<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, bool> {
        let _ = request;
        Box::pin(async { true })
    }
    /// Most that may still be given back of what `request` collected, when the owner knows of money returned in another way
    /// (in cash, through another request); `None`, the default, sets no limit of its own.
    fn refund_room<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, laravel::Result<Option<Decimal>>> {
        let _ = request;
        Box::pin(async { Ok(None) })
    }
    /// Checks a request before it is saved.
    fn validate_request<'a>(&'a self, request: &'a RequestToCheck) -> PaymentFuture<'a, Result<(), Rejected>> {
        let _ = request;
        Box::pin(async { Ok(()) })
    }
    /// Shows the subject of `request`.
    fn describe_subject<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Option<SubjectView>> {
        let _ = request;
        Box::pin(async { None })
    }
    /// Payments the owner holds for `request` (a request `out`) that a gateway can refund.
    fn refund_sources<'a>(&'a self, request: &'a PaymentRequest) -> PaymentFuture<'a, Vec<RefundSource>> {
        let _ = request;
        Box::pin(async { Vec::new() })
    }
    /// Records a collection or payout in the owner's ledger.
    fn on_settled<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>>;
    /// Records a refund in the owner's ledger.
    fn on_reversed<'a>(
        &'a self,
        request: &'a PaymentRequest,
        movement: &'a PaymentMovement,
    ) -> PaymentFuture<'a, laravel::Result<()>>;
}

/// A purpose with the extension that brings it.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Clone)]
pub struct RegisteredPurpose {
    /// Who brings it (`Core` or an extension, on where it runs).
    pub owner: ProviderOwner,
    /// The purpose.
    pub purpose: Arc<dyn PaymentPurpose>,
}

/// Purposes declared by the crates, kept in the configuration until the shop locks them at boot.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Clone, Default)]
pub struct DeclaredPurposes(pub Vec<RegisteredPurpose>);

/// Why a purpose was not registered.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PurposeError {
    /// Another purpose has the key.
    #[error("payment purpose {0} is registered twice")]
    Duplicate(String),
    /// The key is empty or longer than 64 characters.
    #[error("payment purpose key {0:?} must be 1 to 64 characters")]
    InvalidKey(String),
}

/// Registers `purpose` from a provider's `config` hook.
///
/// # Errors
///
/// [`PurposeError`]; the caller logs it and decides whether its crate can start.
///
/// AI-DLC: unit payment-request · story US-payment-request-purpose-registry
pub fn register_purpose(
    config: &mut Config,
    owner: ProviderOwner,
    purpose: Arc<dyn PaymentPurpose>,
) -> Result<(), PurposeError> {
    let key = purpose.key().to_string();
    if key.is_empty() || key.chars().count() > 64 {
        return Err(PurposeError::InvalidKey(key));
    }
    if config.get::<DeclaredPurposes>().is_none() {
        config.set(DeclaredPurposes::default());
    }
    let Some(declared) = config.get_mut::<DeclaredPurposes>() else {
        return Ok(());
    };
    if declared.0.iter().any(|p| p.purpose.key() == key) {
        return Err(PurposeError::Duplicate(key));
    }
    declared.0.push(RegisteredPurpose { owner, purpose });
    Ok(())
}
