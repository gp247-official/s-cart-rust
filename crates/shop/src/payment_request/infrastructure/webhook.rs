//! Money an external payment service confirms through the signed webhook (`payment.collected`, `payment.refunded`):
//! recorded once through the movement seam, only for requests that service was asked to collect, in their currency.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-confirmed-money
// @aidlc-story US-payment-request-gateway-refund
// @aidlc-adr ADR-payment-request-service-gateway

use gp247_core::plugin_manager::application::events::ServiceWebhookReceived;
use laravel::event::{Event, listener};
use laravel::numeric::Decimal;
use laravel::time::Timestamp;
use serde::Deserialize;
use serde_json::Map;

use crate::payment_request::application::gateway_flow::asked_to_collect;
use crate::payment_request::application::ledger::{MovementInput, record_movement};
use crate::payment_request::application::records::{find_request, gateway_collect};
use crate::payment_request::application::service::PaymentContext;
use crate::payment_request::contract::PaymentCapability;
use crate::payment_request::domain::currency::max_amount;
use crate::payment_request::domain::model::{MovementMethod, MovementType};
use crate::payment_request::domain::rules::REFERENCE_MAX;
use gp247_core::plugin_manager::application::capabilities::Capability;

/// Event of a collection.
pub const COLLECTED: &str = "payment.collected";
/// Event of a refund.
pub const REFUNDED: &str = "payment.refunded";

/// `data` of both events.
#[derive(Debug, Deserialize)]
struct MoneyEvent {
    request_id: i64,
    gateway_ref: String,
    #[serde(default)]
    collect_ref: Option<String>,
    amount: Decimal,
    currency: String,
    #[serde(default)]
    reference: Option<String>,
    #[serde(default)]
    paid_at: Option<Timestamp>,
}

/// Why an event is acknowledged without recording money (logged, never retried).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ignored {
    Malformed,
    UnknownRequest,
    NotThisGateway,
    CurrencyMismatch,
    UnknownCollection,
    Refused,
}

/// Records the money of a `payment` webhook; other capabilities are left to their owners.
///
/// # Errors
///
/// Database failures (the queue retries; the gateway reference keeps it idempotent).
///
/// AI-DLC: unit payment-request · story US-payment-request-confirmed-money
#[listener]
pub async fn payment_service_webhook(event: Event<ServiceWebhookReceived>) -> laravel::Result<()> {
    if event.capability != PaymentCapability::NAME {
        return Ok(());
    }
    let kind = match event.event.as_str() {
        COLLECTED => MovementType::Collect,
        REFUNDED => MovementType::Refund,
        other => {
            tracing::debug!(service = %event.key, event = %other.chars().take(64).collect::<String>(), "payment event ignored");
            return Ok(());
        }
    };
    let outcome = record(&event.key, kind, &event.payload).await?;
    if let Err(why) = outcome {
        tracing::warn!(service = %event.key, event = %event.event, nonce = %event.nonce, why = ?why,
            "payment webhook acknowledged without recording money");
    }
    Ok(())
}

/// Records one event of service `service`.
async fn record(service: &str, kind: MovementType, payload: &str) -> laravel::Result<Result<(), Ignored>> {
    let Ok(data) = serde_json::from_str::<MoneyEvent>(payload) else {
        return Ok(Err(Ignored::Malformed));
    };
    let reference = data.gateway_ref.trim();
    if reference.is_empty()
        || reference.chars().count() > REFERENCE_MAX
        || data.amount <= Decimal::from(0)
        || data.amount > max_amount()
    {
        return Ok(Err(Ignored::Malformed));
    }
    let Some(row) = find_request(data.request_id, None).await? else {
        return Ok(Err(Ignored::UnknownRequest));
    };
    // WHY: a service records money only for requests it was asked to collect (the current gateway or an earlier one),
    // so a leaked key of one service cannot mark another gateway's requests as paid.
    if !asked_to_collect(row.gateway.as_deref(), row.metadata.as_deref(), service) {
        return Ok(Err(Ignored::NotThisGateway));
    }
    if !data.currency.trim().eq_ignore_ascii_case(&row.currency) {
        return Ok(Err(Ignored::CurrencyMismatch));
    }
    let refund_of = if kind == MovementType::Refund {
        let collect = data.collect_ref.as_deref().map(str::trim).unwrap_or_default();
        match gateway_collect(row.id, service, collect).await? {
            Some(original) => Some(original.id),
            None => return Ok(Err(Ignored::UnknownCollection)),
        }
    } else {
        None
    };
    let context = PaymentContext::load().await?;
    let input = MovementInput {
        kind: Some(kind),
        amount: data.amount,
        gateway: service.to_string(),
        gateway_ref: Some(reference.to_string()),
        method: MovementMethod::Gateway,
        reference: data
            .reference
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty() && r.chars().count() <= REFERENCE_MAX)
            .map(str::to_string),
        paid_at: data.paid_at,
        admin_id: None,
        note: None,
        metadata: Map::new(),
        confirmed: true,
        refund_of,
    };
    let recorded = record_movement(&context, row.id, &input).await?;
    Ok(recorded.map(|_| ()).map_err(|_| Ignored::Refused))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_carry_money_as_decimal_strings() {
        let parsed: MoneyEvent = serde_json::from_str(
            r#"{"request_id": 4, "gateway_ref": "cap_1", "amount": "150000", "currency": "VND", "extra": true}"#,
        )
        .unwrap();
        assert_eq!(parsed.amount, "150000".parse().unwrap());
        assert!(parsed.collect_ref.is_none());
        assert!(serde_json::from_str::<MoneyEvent>(r#"{"request_id": "x"}"#).is_err());
    }
}
