//! Money through gateways (S-Cart PHP `issuePublicLink`, `startCollect`, `refundViaGateway`, `refundSources`,
//! `refundFromSource`): the payment link, opening a session for the payer, refunds through the gateway that
//! collected, refunds of payments the purpose owner holds.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-public-pay-link
// @aidlc-story US-payment-request-public-pay-page
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-story US-payment-request-refund-source
// @aidlc-adr ADR-payment-request-gateway-capability

use std::time::Duration;

use laravel::time::Timestamp;

use laravel::db;
use serde_json::{Map, Value};

use super::currency::catalog;
use super::digest::sha256_hex;
use super::gateways::GatewayEntry;
use super::guard::{Panicked, guarded};
use super::ledger::{MovementInput, record_movement};
use super::public_link::{LinkCipher, replace_token};
use super::records::{
    MovementRow, RequestRow, find_request, left_of_payment, lock_request, movements_of, now, parse_metadata,
};
use super::service::{Outcome, PaymentContext, store_of};
use crate::payment_request::contract::{
    CollectInput, CollectResult, GatewayError, RefundInput, RefundResult, RefundSource,
};
use crate::payment_request::domain::currency::round_amount;
use crate::payment_request::domain::link::{AWAITING_WINDOW, PayState, check_payable, pay_state};
use crate::payment_request::domain::model::{MANUAL_GATEWAY, MovementMethod, MovementType, PaymentMovement};
use crate::payment_request::domain::refund::{
    check_gateway_refund, check_source_refund, collect_key, refund_key, refundable, refunds_of, source_refund_key,
};
use crate::payment_request::domain::rules::{PaymentRule, Problem, REFERENCE_MAX, parse_amount};

/// Time an external payment service has to answer (ADR-payment-request-service-gateway: 15 s for collect and refund).
pub const SERVICE_TIMEOUT: Duration = Duration::from_secs(15);

/// Time limit of any gateway call.
///
/// WHY above [`SERVICE_TIMEOUT`]: a call cut off here is dropped before the core counts it, so a service that hangs
/// would never be hidden by its circuit breaker.
pub const GATEWAY_TIMEOUT: Duration = Duration::from_secs(16);

/// Issues (or re-issues) the payment link of `row`; returns the token.
///
/// # Errors
///
/// Outer: database failures, no secret key. Inner: [`PaymentRule::NotPayable`] / [`PaymentRule::PurposeUnavailable`].
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub async fn issue_link(
    context: &PaymentContext,
    cipher: &LinkCipher,
    row: &RequestRow,
    admin: &str,
) -> laravel::Result<Result<String, PaymentRule>> {
    let request = row.to_domain();
    let settleable = context
        .purposes
        .available(&request.purpose, &store_of(row), &context.snapshot)
        .await;
    if let Err(rule) = check_payable(&request, settleable, now()) {
        return Ok(Err(rule));
    }
    let token = replace_token(cipher, row.id).await?;
    tracing::info!(
        action = "admin.payment_request.issue_link",
        request = row.id,
        admin,
        "payment link issued"
    );
    Ok(Ok(token))
}

/// A gateway answer checked against the columns.
fn bounded(reference: &str) -> Option<String> {
    let reference = reference.trim();
    (!reference.is_empty() && reference.chars().count() <= REFERENCE_MAX).then(|| reference.to_string())
}

/// Runs a gateway call with the time limit; a panic or a timeout is "unavailable".
async fn call<T>(
    future: crate::payment_request::contract::PaymentFuture<'_, Result<T, GatewayError>>,
) -> Result<T, GatewayError> {
    match guarded(laravel::task::timeout(GATEWAY_TIMEOUT, future)).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(GatewayError::Unavailable("timed out".into())),
        Err(Panicked) => Err(GatewayError::Unavailable("panicked".into())),
    }
}

/// What a collection was started with, written before the gateway is called.
struct Started {
    /// The request as it was when it was locked.
    row: RequestRow,
    /// Key the gateway is given.
    key: String,
    /// Metadata written for this start.
    written: String,
}

/// Opens a session of gateway `gateway_key` for the payer of `row`; the payer comes back to `return_url`.
///
/// The gateway, the key it is given and the time are written under the lock of the request **before** the gateway is
/// called: a payer who comes back within the hour, or whose first try never got an answer, is sent again with the same
/// key and so to the same session — never to a second one that could be paid too.
///
/// # Errors
///
/// Outer: database failures. Inner: [`PaymentRule::NotPayable`], [`PaymentRule::PurposeUnavailable`],
/// [`PaymentRule::AwaitingConfirmation`] (the payer is at another gateway), [`PaymentRule::GatewayUnavailable`] (not
/// offered for the request, refused or failed — logged).
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-page
pub async fn start_collect(
    context: &PaymentContext,
    row: &RequestRow,
    gateway_key: &str,
    return_url: &str,
) -> laravel::Result<Result<CollectResult, PaymentRule>> {
    let request = row.to_domain();
    let payable = context
        .purposes
        .payable(&request, &store_of(row), &context.snapshot)
        .await;
    if let Err(rule) = check_payable(&request, payable, now()) {
        return Ok(Err(rule));
    }
    let offered = context.gateways.collect_gateways(&request, &context.snapshot).await;
    let Some(collector) = offered
        .iter()
        .find(|e| e.key == gateway_key && e.key != MANUAL_GATEWAY)
        .and_then(|e| e.gateway.collector())
    else {
        return Ok(Err(PaymentRule::GatewayUnavailable));
    };
    let precision = catalog().await?.precision(&request.currency);
    let started = match begin_collect(row.id, gateway_key, payable, precision).await? {
        Ok(started) => started,
        Err(rule) => return Ok(Err(rule)),
    };
    let request = started.row.to_domain();
    // WHY rounded again: stored amounts keep two decimals, the service expects the currency's own precision.
    let input = CollectInput {
        amount: round_amount(&request.outstanding(), precision),
        currency: request.currency.clone(),
        idempotency_key: started.key.clone(),
        return_url: return_url.to_string(),
    };
    let result = match call(collector.collect(&request, &input)).await {
        Ok(result) if result.redirect_url.starts_with("https://") && bounded(&result.session_ref).is_some() => result,
        Ok(_) => {
            tracing::error!(
                gateway = gateway_key,
                request = row.id,
                "payment gateway answered an unusable session"
            );
            return Ok(Err(PaymentRule::GatewayUnavailable));
        }
        Err(error) => {
            tracing::error!(%error, gateway = gateway_key, request = row.id, "payment gateway could not open a session");
            // WHY only a refusal: after a timeout a session may be open at the gateway, and another one could be paid too.
            // Taking an earlier start up again and being refused leaves that earlier one, with its own time.
            if matches!(error, GatewayError::Refused(_)) {
                undo_collect(&started.row, gateway_key, &started.written).await?;
            }
            return Ok(Err(PaymentRule::GatewayUnavailable));
        }
    };
    let (id, session, at) = (row.id, result.session_ref.trim().to_string(), now());
    // WHY only while open: a request paid or cancelled while the gateway answered keeps what it says then.
    let kept = db::query!(
        "UPDATE gp247_payment_request SET gateway_ref = {session}, updated_at = {at}
         WHERE id = {id} AND gateway = {gateway_key} AND status IN ('open', 'partially_settled')"
    )
    .update()
    .await?;
    if kept == 0 {
        return Ok(Err(PaymentRule::NotPayable));
    }
    tracing::info!(
        action = "admin.payment_request.start_collect",
        request = id,
        gateway = gateway_key,
        "payer sent to the gateway"
    );
    Ok(Ok(result))
}

/// Writes, under the lock of request `id`, that `gateway` is about to be asked for its money; the key is the one already
/// used when the payer was sent to the same gateway for the same amount within the hour.
async fn begin_collect(
    id: i64,
    gateway: &str,
    payable: bool,
    precision: u32,
) -> laravel::Result<Result<Started, PaymentRule>> {
    db::transaction(async |_| {
        let Some(row) = lock_request(id).await? else {
            return Ok(Err(PaymentRule::NotPayable));
        };
        let (request, at) = (row.to_domain(), now());
        if let Err(rule) = check_payable(&request, payable, at) {
            return Ok(Err(rule));
        }
        let sent_at = collect_started_at(row.metadata.as_deref());
        let same = row.gateway.as_deref() == Some(gateway);
        // WHY: while a gateway's confirmation is awaited, a session of another one would let the payer pay twice.
        if !same && pay_state(&request, payable, sent_at, at) == PayState::Awaiting {
            return Ok(Err(PaymentRule::AwaitingConfirmation));
        }
        let fresh = collect_key(id, &request.outstanding(), precision, &request.currency, at);
        let metadata = parse_metadata(row.metadata.as_deref());
        let key_at = time_of(row.metadata.as_deref(), COLLECT_KEY_AT).or(sent_at);
        let earlier = metadata.get(COLLECT_KEY).and_then(Value::as_str).filter(|earlier| {
            same && key_at.is_some_and(|made| within_window(made, at)) && same_but_hour(earlier, &fresh)
        });
        let again = earlier.is_some();
        let key = earlier.map_or(fresh, str::to_string);
        let metadata = with_collect_start(
            row.metadata.as_deref(),
            gateway,
            &key,
            if again { key_at } else { None }.unwrap_or(at),
            at,
        );
        db::query!(
            "UPDATE gp247_payment_request SET gateway = {gateway}, metadata = {metadata}, updated_at = {at},
                 gateway_ref = CASE WHEN {again} THEN gateway_ref END
             WHERE id = {id}"
        )
        .update()
        .await?;
        Ok(Ok(Started {
            row,
            key,
            written: metadata,
        }))
    })
    .await
}

/// Puts back what `row` said before `gateway` was asked: it refused, so the payer is not there and may choose another.
/// Nothing changes when the request moved on meanwhile.
async fn undo_collect(row: &RequestRow, gateway: &str, written: &str) -> laravel::Result<()> {
    let (id, at) = (row.id, now());
    let (before, reference, metadata) = (&row.gateway, &row.gateway_ref, &row.metadata);
    db::query!(
        "UPDATE gp247_payment_request SET gateway = {before}, gateway_ref = {reference}, metadata = {metadata},
             updated_at = {at}
         WHERE id = {id} AND gateway = {gateway} AND metadata = {written}
           AND (gateway_ref IS NULL OR gateway_ref = {reference})"
    )
    .update()
    .await?;
    Ok(())
}

/// Whether a payer sent at `sent` may still be at the gateway at `now`.
///
/// AI-DLC: unit payment-request · story US-LW-web-order-unpaid-gateway
pub fn within_window(sent: Timestamp, now: Timestamp) -> bool {
    now.duration_since(sent).as_secs() < i64::try_from(AWAITING_WINDOW.as_secs()).unwrap_or(i64::MAX)
}

/// Whether two collect keys are for the same request, amount and currency (they end with the hour they were made in).
fn same_but_hour(one: &str, other: &str) -> bool {
    let stem = |key: &str| key.rsplit_once('-').map(|(stem, _)| stem.to_string());
    stem(one).is_some() && stem(one) == stem(other)
}

/// Metadata key listing every gateway asked to collect a request (a late confirmation of any of them is accepted).
pub const COLLECT_GATEWAYS: &str = "collect_gateways";

/// Metadata key of the address of an application the payer goes to after the gateway.
const RETURN_URL: &str = "return_url";

/// Notes that the payer of request `id` goes to `address` after the gateway. Whoever sends them there checks it again.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-api-commerce-hosted-payment
pub async fn remember_return(id: i64, address: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(row) = lock_request(id).await? else {
            return Ok(());
        };
        let mut metadata = parse_metadata(row.metadata.as_deref());
        metadata.insert(RETURN_URL.into(), Value::String(address.to_owned()));
        let (metadata, at) = (Value::Object(metadata).to_string(), now());
        db::query!("UPDATE gp247_payment_request SET metadata = {metadata}, updated_at = {at} WHERE id = {id}")
            .update()
            .await?;
        Ok(())
    })
    .await
}

/// The address noted with [`remember_return`].
///
/// AI-DLC: unit payment-request · story US-api-commerce-hosted-payment
pub fn return_of(metadata: Option<&str>) -> Option<String> {
    parse_metadata(metadata)
        .get(RETURN_URL)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Metadata key of when the payer was last sent to a gateway.
pub const COLLECT_STARTED_AT: &str = "collect_started_at";

/// When the payer of a request with `metadata` was last sent to a gateway.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn collect_started_at(metadata: Option<&str>) -> Option<Timestamp> {
    time_of(metadata, COLLECT_STARTED_AT)
}

/// The time `key` of `metadata` holds.
fn time_of(metadata: Option<&str>, key: &str) -> Option<Timestamp> {
    parse_metadata(metadata)
        .get(key)
        .and_then(Value::as_str)
        .and_then(|at| at.parse().ok())
}

/// Metadata key of the idempotency key the gateway was given.
const COLLECT_KEY: &str = "collect_key";

/// Metadata key of when that key was made: it opens the same session for an hour, however often the payer goes back.
const COLLECT_KEY_AT: &str = "collect_key_at";

/// `metadata` with `gateway` added to [`COLLECT_GATEWAYS`], given `key` made at `key_at` and the payer sent at `at`.
fn with_collect_start(metadata: Option<&str>, gateway: &str, key: &str, key_at: Timestamp, at: Timestamp) -> String {
    let mut map = parse_metadata(metadata);
    map.insert(COLLECT_KEY_AT.into(), Value::String(key_at.to_string()));
    map.insert(COLLECT_STARTED_AT.into(), Value::String(at.to_string()));
    map.insert(COLLECT_KEY.into(), Value::String(key.to_string()));
    let mut asked: Vec<Value> = map
        .get(COLLECT_GATEWAYS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !asked.iter().any(|g| g.as_str() == Some(gateway)) {
        asked.push(Value::String(gateway.to_string()));
    }
    map.insert(COLLECT_GATEWAYS.into(), Value::Array(asked));
    Value::Object(map).to_string()
}

/// Whether `gateway` was asked to collect the request whose metadata is `metadata` or is its current gateway.
///
/// AI-DLC: unit payment-request · story US-payment-request-public-pay-link
pub fn asked_to_collect(current: Option<&str>, metadata: Option<&str>, gateway: &str) -> bool {
    current == Some(gateway)
        || parse_metadata(metadata)
            .get(COLLECT_GATEWAYS)
            .and_then(Value::as_array)
            .is_some_and(|asked| asked.iter().any(|g| g.as_str() == Some(gateway)))
}

/// Longest time a money-out operation holds its locks (gateway call included).
const MONEY_OUT_LOCK: Duration = Duration::from_secs(60);
/// How long a second money-out operation on the same request or payment waits for the first.
const MONEY_OUT_WAIT: Duration = Duration::from_secs(5);

/// Runs `work` while holding the money-out lock of request `id`, so two refunds of one request never pass their
/// checks at the same time (the gateway call happens outside the database transaction).
async fn money_out<T, F, Fut>(id: i64, work: F) -> laravel::Result<T>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = laravel::Result<T>>,
{
    let name = format!("payment_request:money_out:{id}");
    let lock = laravel::cache::lock(&name, MONEY_OUT_LOCK)?;
    lock.block(MONEY_OUT_WAIT).get(work).await
}

/// Runs `work` while nobody else gives money of the payment `gateway_ref` back: several requests may refund one payment, and
/// each would see the whole of it as still there. Always taken inside [`money_out`], so two locks never wait for each other.
async fn one_refund_of<T, F, Fut>(gateway_ref: &str, work: F) -> laravel::Result<T>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = laravel::Result<T>>,
{
    let name = format!("payment_request:refund_of:{}", sha256_hex(gateway_ref));
    let lock = laravel::cache::lock(&name, MONEY_OUT_LOCK)?;
    lock.block(MONEY_OUT_WAIT).get(work).await
}

/// The gateway entry of `key` that can refund for the store of `row`.
fn refunding_gateway(context: &PaymentContext, row: &RequestRow, key: &str) -> Option<GatewayEntry> {
    context
        .gateways
        .find(key, &store_of(row), &context.snapshot)
        .filter(|entry| entry.refunds && entry.key != MANUAL_GATEWAY && entry.gateway.refunder().is_some())
}

/// Asks `entry` to refund; `None` when it refused or failed (logged).
async fn ask_refund(entry: &GatewayEntry, row: &RequestRow, input: &RefundInput) -> Option<RefundResult> {
    let refunder = entry.gateway.refunder()?;
    match call(refunder.refund(&row.to_domain(), input)).await {
        Ok(result) if bounded(&result.refund_ref).is_some() => Some(result),
        Ok(_) => {
            tracing::error!(gateway = %entry.key, request = row.id, "payment gateway answered a refund without a reference");
            None
        }
        Err(error) => {
            tracing::error!(%error, gateway = %entry.key, request = row.id, "payment gateway refused or failed a refund");
            None
        }
    }
}

/// Refunds `amount` of collection `movement_id` of `row` through the gateway that collected it; the refund is
/// recorded as confirmed money and tells the purpose owner.
///
/// # Errors
///
/// Outer: database failures; a purpose owner refusing. Inner: `refund_amount` problems (nothing recorded, the
/// gateway not called unless the checks passed).
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub async fn refund_via_gateway(
    context: &PaymentContext,
    row: &RequestRow,
    movement_id: i64,
    amount: &str,
    admin: &str,
) -> laravel::Result<Outcome<MovementRow>> {
    let paid = movements_of(row.id).await?.into_iter().find(|m| m.id == movement_id);
    let gateway_ref = paid.and_then(|m| m.gateway_ref).unwrap_or_default();
    money_out(row.id, || {
        one_refund_of(&gateway_ref, || {
            refund_via_gateway_locked(context, row, movement_id, amount, admin)
        })
    })
    .await
}

/// [`refund_via_gateway`] under the money-out lock of the request.
async fn refund_via_gateway_locked(
    context: &PaymentContext,
    row: &RequestRow,
    movement_id: i64,
    amount: &str,
    admin: &str,
) -> laravel::Result<Outcome<MovementRow>> {
    let refuse = |rule| Ok(Err(vec![Problem::new("refund_amount", rule)]));
    let Some(current) = find_request(row.id, None).await? else {
        return refuse(PaymentRule::NotRefundable);
    };
    let row = &current;
    let movements: Vec<PaymentMovement> = movements_of(row.id).await?.iter().map(MovementRow::to_domain).collect();
    let Some(original) = movements.iter().find(|m| m.id == movement_id) else {
        return refuse(PaymentRule::NotRefundable);
    };
    let precision = catalog().await?.precision(&row.currency);
    let amount = match parse_amount(amount, precision) {
        Ok(amount) => amount,
        Err(rule) => return refuse(rule),
    };
    let entry = refunding_gateway(context, row, &original.gateway);
    let left = left_to_refund(context, row, original, &movements).await?;
    if let Err(rule) = check_gateway_refund(&row.to_domain(), original, &amount, &left, entry.is_some()) {
        return refuse(rule);
    }
    let (Some(entry), Some(collect_ref)) = (entry, original.gateway_ref.clone()) else {
        return refuse(PaymentRule::NotRefundable);
    };
    let input = RefundInput {
        collect_ref,
        amount: amount.clone(),
        currency: row.currency.clone(),
        idempotency_key: refund_key(original.id, refunds_of(original, &movements), &amount, precision),
    };
    let Some(result) = ask_refund(&entry, row, &input).await else {
        return refuse(PaymentRule::GatewayUnavailable);
    };
    let mut metadata = Map::new();
    if !result.completed {
        metadata.insert("pending".into(), Value::Bool(true));
    }
    let recorded = record_movement(
        context,
        row.id,
        &MovementInput {
            kind: Some(MovementType::Refund),
            amount,
            gateway: entry.key.clone(),
            gateway_ref: Some(result.refund_ref.trim().to_string()),
            method: MovementMethod::Gateway,
            reference: None,
            paid_at: None,
            admin_id: Some(admin.to_string()),
            note: None,
            metadata,
            confirmed: true,
            refund_of: Some(original.id),
        },
    )
    .await?;
    tracing::info!(action = "admin.payment_request.refund_via_gateway", request = row.id, original = original.id, admin,
        gateway = %entry.key, "refund through the gateway recorded");
    Ok(recorded.map_err(|rule| vec![Problem::new("refund_amount", rule)]))
}

/// What may still be refunded of collection `original` of `row`: what no request gave back of it yet, and no more than its
/// purpose owner still holds.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-refund
pub async fn left_to_refund(
    context: &PaymentContext,
    row: &RequestRow,
    original: &PaymentMovement,
    movements: &[PaymentMovement],
) -> laravel::Result<laravel::numeric::Decimal> {
    let mut left = refundable(original, movements);
    if let Some(reference) = original.gateway_ref.as_deref()
        && let Some(rest) = left_of_payment(reference).await?
    {
        left = left.min(rest);
    }
    let request = row.to_domain();
    if let Some(purpose) = context.purposes.purpose(&request.purpose) {
        // WHY an error: an owner that cannot say what it holds must not let money out.
        let room = guarded(purpose.refund_room(&request))
            .await
            .map_err(|_| laravel::Error::msg("the purpose owner panicked saying what may be refunded"))??;
        left = room.map_or(left.clone(), |room| left.min(room));
    }
    Ok(left)
}

/// Payments the purpose owner of `row` (a request `out`) holds that a running gateway can refund.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
pub async fn refund_sources(context: &PaymentContext, row: &RequestRow) -> laravel::Result<Vec<RefundSource>> {
    let request = row.to_domain();
    if request.direction != crate::payment_request::domain::model::Direction::Out {
        return Ok(Vec::new());
    }
    let Some(purpose) = context.purposes.purpose(&request.purpose) else {
        return Ok(Vec::new());
    };
    let Ok(sources) = guarded(purpose.refund_sources(&request)).await else {
        tracing::error!(purpose = %request.purpose, request = row.id, "payment purpose owner panicked listing refund sources");
        return Ok(Vec::new());
    };
    let zero = laravel::numeric::Decimal::from(0);
    let mut left = Vec::new();
    for mut source in sources {
        if source.gateway == MANUAL_GATEWAY
            || source.gateway_ref.trim().is_empty()
            || refunding_gateway(context, row, &source.gateway).is_none()
        {
            continue;
        }
        if let Some(rest) = left_of_payment(&source.gateway_ref).await? {
            source.refundable = source.refundable.min(rest);
        }
        if source.refundable > zero {
            left.push(source);
        }
    }
    Ok(left)
}

/// Refunds `amount` of source payment `gateway_ref` of gateway `gateway` for `row`; recorded as a confirmed payout
/// that tells the purpose owner.
///
/// # Errors
///
/// Outer: database failures; a purpose owner refusing. Inner: `source_amount` problems.
///
/// AI-DLC: unit payment-request · story US-payment-request-refund-source
pub async fn refund_from_source(
    context: &PaymentContext,
    row: &RequestRow,
    gateway: &str,
    gateway_ref: &str,
    amount: &str,
    admin: &str,
) -> laravel::Result<Outcome<MovementRow>> {
    money_out(row.id, || {
        one_refund_of(gateway_ref, || {
            refund_from_source_locked(context, row, gateway, gateway_ref, amount, admin)
        })
    })
    .await
}

/// [`refund_from_source`] under the money-out lock of the request.
async fn refund_from_source_locked(
    context: &PaymentContext,
    row: &RequestRow,
    gateway: &str,
    gateway_ref: &str,
    amount: &str,
    admin: &str,
) -> laravel::Result<Outcome<MovementRow>> {
    let refuse = |rule| Ok(Err(vec![Problem::new("source_amount", rule)]));
    // WHY read again: the cap depends on what the request still has to pay out, and money may have moved since the
    // caller loaded it; the gateway must not be asked for more.
    let Some(current) = find_request(row.id, None).await? else {
        return refuse(PaymentRule::NotPayable);
    };
    let row = &current;
    let sources = refund_sources(context, row).await?;
    let Some(source) = sources
        .iter()
        .find(|s| s.gateway == gateway && s.gateway_ref == gateway_ref)
    else {
        return refuse(PaymentRule::NotARefundSource);
    };
    let precision = catalog().await?.precision(&row.currency);
    let amount = match parse_amount(amount, precision) {
        Ok(amount) => amount,
        Err(rule) => return refuse(rule),
    };
    if let Err(rule) = check_source_refund(&row.to_domain(), &amount, &source.refundable, now()) {
        return refuse(rule);
    }
    let Some(entry) = refunding_gateway(context, row, gateway) else {
        return refuse(PaymentRule::GatewayUnavailable);
    };
    let earlier = movements_of(row.id)
        .await?
        .iter()
        .filter(|m| m.kind == MovementType::Payout.as_str())
        .count();
    let input = RefundInput {
        collect_ref: source.gateway_ref.clone(),
        amount: amount.clone(),
        currency: row.currency.clone(),
        idempotency_key: source_refund_key(row.id, &sha256_hex(&source.gateway_ref), earlier, &amount, precision),
    };
    let Some(result) = ask_refund(&entry, row, &input).await else {
        return refuse(PaymentRule::GatewayUnavailable);
    };
    let mut metadata = Map::new();
    metadata.insert("source_ref".into(), Value::String(source.gateway_ref.clone()));
    if !result.completed {
        metadata.insert("pending".into(), Value::Bool(true));
    }
    let recorded = record_movement(
        context,
        row.id,
        &MovementInput {
            kind: Some(MovementType::Payout),
            amount,
            gateway: entry.key.clone(),
            gateway_ref: Some(result.refund_ref.trim().to_string()),
            method: MovementMethod::Gateway,
            reference: None,
            paid_at: None,
            admin_id: Some(admin.to_string()),
            note: None,
            metadata,
            confirmed: true,
            refund_of: None,
        },
    )
    .await?;
    tracing::info!(action = "admin.payment_request.refund_from_source", request = row.id, admin, gateway = %entry.key,
        "refund of a source payment recorded");
    Ok(recorded.map_err(|rule| vec![Problem::new("source_amount", rule)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_gateway_asked_to_collect_is_remembered() {
        let at = Timestamp::from_second(1_800_000_000).unwrap();
        let later = Timestamp::from_second(1_800_000_600).unwrap();
        let once = with_collect_start(Some(r#"{"note":"kept"}"#), "PayA", "k1", at, at);
        let twice = with_collect_start(Some(&once), "PayB", "k2", at, at);
        let again = with_collect_start(Some(&twice), "PayA", "k3", at, later);
        assert_eq!(collect_started_at(Some(&again)), Some(later));
        assert_eq!(
            time_of(Some(&again), COLLECT_KEY_AT),
            Some(at),
            "the key keeps its own age"
        );
        assert_eq!(collect_started_at(None), None);
        assert_eq!(
            parse_metadata(Some(&again))[COLLECT_GATEWAYS],
            serde_json::json!(["PayA", "PayB"])
        );
        assert_eq!(parse_metadata(Some(&again))["note"], "kept");
        assert_eq!(parse_metadata(Some(&again))[COLLECT_KEY], "k3");
        assert!(asked_to_collect(Some("PayB"), Some(&again), "PayA"));
        assert!(asked_to_collect(Some("PayC"), None, "PayC"));
        assert!(!asked_to_collect(Some("PayB"), Some(&again), "PayZ"));
    }
}
