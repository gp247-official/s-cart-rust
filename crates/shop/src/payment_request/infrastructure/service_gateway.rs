//! A payment gateway backed by an external service (P2) speaking `payment_v1.openapi.yaml`: signed calls through the
//! core client, money sent as decimal strings, idempotency keys from the core so calls may be retried.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-gateway-capability
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-payment-request-service-gateway

use gp247_core::plugin_manager::application::service_client::{ServiceCall, ServiceCallError};
use gp247_core::plugin_manager::application::service_handle::ServiceHandle;
use serde::Deserialize;
use serde_json::json;

use crate::payment_request::application::gateway_flow::SERVICE_TIMEOUT;
use crate::payment_request::contract::{
    CollectInput, CollectResult, Collects, GatewayError, PaymentFuture, PaymentGateway, PaymentRequest, RefundInput,
    RefundResult, Refunds,
};

/// Path of the collect operation.
pub const COLLECT_PATH: &str = "/payment/collect";
/// Path of the refund operation.
pub const REFUND_PATH: &str = "/payment/refund";

/// Answer of `/payment/collect`.
#[derive(Debug, Deserialize)]
struct CollectAnswer {
    redirect_url: String,
    session_ref: String,
}

/// Answer of `/payment/refund`.
#[derive(Debug, Deserialize)]
struct RefundAnswer {
    refund_ref: String,
    completed: bool,
}

/// The gateway of the service behind a handle; its key is the service key.
///
/// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
#[derive(Debug, Clone)]
pub struct ServicePaymentGateway {
    handle: ServiceHandle,
}

impl ServicePaymentGateway {
    /// The gateway of the service behind `handle`.
    ///
    /// AI-DLC: unit payment-request · story US-payment-request-gateway-capability
    pub fn new(handle: ServiceHandle) -> Self {
        Self { handle }
    }
}

/// Maps a failed call: a 4xx answer is a refusal, anything else unavailability.
fn failure(error: &ServiceCallError) -> GatewayError {
    match error {
        ServiceCallError::Status(status) if (400..500).contains(status) => GatewayError::Refused(error.code().into()),
        _ => GatewayError::Unavailable(error.code().into()),
    }
}

/// Timeout of a payment call in milliseconds.
fn timeout_ms() -> u64 {
    u64::try_from(SERVICE_TIMEOUT.as_millis()).unwrap_or(15_000)
}

impl PaymentGateway for ServicePaymentGateway {
    fn key(&self) -> &str {
        self.handle.key()
    }

    fn label_key(&self) -> &str {
        self.handle.key()
    }

    fn collector(&self) -> Option<&dyn Collects> {
        Some(self)
    }

    fn refunder(&self) -> Option<&dyn Refunds> {
        Some(self)
    }
}

impl Collects for ServicePaymentGateway {
    fn collect<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a CollectInput,
    ) -> PaymentFuture<'a, Result<CollectResult, GatewayError>> {
        Box::pin(async move {
            let body = json!({
                "request_id": request.id,
                "store_id": request.store_id,
                "amount": input.amount.to_string(),
                "currency": input.currency,
                "return_url": input.return_url,
                "idempotency_key": input.idempotency_key,
            });
            // WHY idempotent: the key makes a retried call return the first session.
            let call = ServiceCall::post(COLLECT_PATH, body)
                .timeout_ms(timeout_ms())
                .idempotent();
            let answer = self.handle.call(call).await.map_err(|e| failure(&e))?;
            let parsed: CollectAnswer = serde_json::from_value(answer.body)
                .map_err(|_| GatewayError::Unavailable("service_bad_response".into()))?;
            Ok(CollectResult {
                redirect_url: parsed.redirect_url,
                session_ref: parsed.session_ref,
            })
        })
    }
}

impl Refunds for ServicePaymentGateway {
    fn refund<'a>(
        &'a self,
        request: &'a PaymentRequest,
        input: &'a RefundInput,
    ) -> PaymentFuture<'a, Result<RefundResult, GatewayError>> {
        Box::pin(async move {
            let body = json!({
                "request_id": request.id,
                "store_id": request.store_id,
                "collect_ref": input.collect_ref,
                "amount": input.amount.to_string(),
                "currency": input.currency,
                "idempotency_key": input.idempotency_key,
            });
            let call = ServiceCall::post(REFUND_PATH, body)
                .timeout_ms(timeout_ms())
                .idempotent();
            let answer = self.handle.call(call).await.map_err(|e| failure(&e))?;
            let parsed: RefundAnswer = serde_json::from_value(answer.body)
                .map_err(|_| GatewayError::Unavailable("service_bad_response".into()))?;
            Ok(RefundResult {
                refund_ref: parsed.refund_ref,
                completed: parsed.completed,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::payment_request::application::gateway_flow::GATEWAY_TIMEOUT;

    #[test]
    fn a_client_error_is_a_refusal_and_the_rest_unavailability() {
        assert!(matches!(
            failure(&ServiceCallError::Status(422)),
            GatewayError::Refused(_)
        ));
        assert!(matches!(
            failure(&ServiceCallError::Status(503)),
            GatewayError::Unavailable(_)
        ));
        assert!(matches!(
            failure(&ServiceCallError::Unreachable),
            GatewayError::Unavailable(_)
        ));
    }

    #[test]
    fn a_service_runs_out_of_time_a_second_before_the_shop_gives_up() {
        assert_eq!(timeout_ms(), 15_000);
        assert!(GATEWAY_TIMEOUT >= SERVICE_TIMEOUT + Duration::from_secs(1));
    }
}
