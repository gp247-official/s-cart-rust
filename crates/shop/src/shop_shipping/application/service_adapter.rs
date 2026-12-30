//! Shipping through an external service (P2): the adapter the shop registers for the `shipping` capability speaks
//! the shared OpenAPI contract `shipping_v1` over the core's signed client (HMAC `v1`, SSRF guard, time limits,
//! circuit breaker). Every capability accessor answers here; what a service really offers comes from the `features`
//! of its manifest (`providers::capabilities`), which every caller checks first. A quote leaves out who the shopper is;
//! only a booking sends the full recipient.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-external-adapter
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::service_client::{ServiceCall, ServiceCallError, ServiceResponse};
use gp247_core::plugin_manager::application::service_handle::ServiceHandle;
use gp247_core::plugin_manager::domain::base64;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::shop_shipping::application::guard::{service_limit, sync_limit};
use crate::shop_shipping::contract::{
    CancelsShipments, CreatesShipments, DocumentType, HandlesShippingWebhooks, ProviderError, ProviderFuture,
    ProvidesShippingDocuments, RateRequest, RateResult, ShipmentField, ShipmentRef, ShipmentRequest, ShipmentResult,
    ShippingDocument, ShippingProvider, TrackingEvent, TracksShipments,
};

/// Quote path.
pub const RATES_PATH: &str = "/shipping/rates";
/// Booking path.
pub const SHIPMENTS_PATH: &str = "/shipping/shipments";
/// Booking form fields path.
pub const FORM_FIELDS_PATH: &str = "/shipping/shipments/form-fields";
/// Cancel path.
pub const CANCEL_PATH: &str = "/shipping/shipments/cancel";
/// Document path.
pub const DOCUMENT_PATH: &str = "/shipping/shipments/document";
/// Tracking path.
pub const TRACK_PATH: &str = "/shipping/shipments/track";

/// Longest a quote or the booking form fields may take, in milliseconds.
const QUOTE_MS: u64 = 4500;
/// Longest a booking or a document may take.
const BOOKING_MS: u64 = 14000;
/// Longest a cancel may take.
const CANCEL_MS: u64 = 10000;
/// Longest a sync may take.
const TRACK_MS: u64 = 10000;
/// Largest document accepted from a service, in base64 characters (about 10 MB of bytes).
const DOCUMENT_MAX_BASE64: usize = 14 * 1024 * 1024;

/// A shipping service reached through the core's signed client.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
#[derive(Debug, Clone)]
pub struct ServiceShipping {
    handle: ServiceHandle,
}

impl ServiceShipping {
    /// The adapter of the service behind `handle`.
    pub fn new(handle: ServiceHandle) -> Self {
        Self { handle }
    }

    /// Sends `call` and reads the answer as `T`; `{"error": {code, message}}` is a refusal the administrator reads.
    async fn send<T: DeserializeOwned>(&self, call: ServiceCall) -> Result<T, ProviderError> {
        let response = self.handle.call(call).await.map_err(|e| failure(&e))?;
        read(response)
    }
}

/// Time limit of a call the shop guards with its provider limit (quote, form fields).
fn quote_limit() -> u64 {
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_provider_timeout_ms;
    service_limit(limit, QUOTE_MS)
}

/// Time limit of a call the shop guards with its booking limit (booking, document, cancel), at most `most_ms`.
fn booking_limit(most_ms: u64) -> u64 {
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    service_limit(limit, most_ms)
}

/// A transport failure as a provider error (codes only: never the service's body).
fn failure(error: &ServiceCallError) -> ProviderError {
    ProviderError::new(error.code(), error.to_string())
}

/// The body of `response` as `T`, or the service's own refusal.
fn read<T: DeserializeOwned>(response: ServiceResponse) -> Result<T, ProviderError> {
    #[derive(Deserialize)]
    struct Refusal {
        code: String,
        #[serde(default)]
        message: String,
    }
    if let Some(error) = response.body.get("error") {
        let refusal: Refusal = serde_json::from_value(error.clone())
            .map_err(|_| ProviderError::new("service_bad_response", "the service answered with an invalid error"))?;
        return Err(ProviderError::new(refusal.code, refusal.message));
    }
    serde_json::from_value(response.body)
        .map_err(|_| ProviderError::new("service_bad_response", "the service answered with an invalid body"))
}

/// The JSON of a contract value.
fn body<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// `request` without the shopper's contact details: the area is enough for a price, so the service learns who the
/// shopper is only when a shipment is booked. The keys stay, empty, as the contract says.
fn without_contact(request: &RateRequest) -> RateRequest {
    let mut asked = request.clone();
    let to = &mut asked.destination;
    for field in [&mut to.name, &mut to.phone, &mut to.email, &mut to.line1, &mut to.line2] {
        field.clear();
    }
    asked
}

impl ShippingProvider for ServiceShipping {
    fn rates<'a>(&'a self, request: &'a RateRequest) -> ProviderFuture<'a, RateResult> {
        Box::pin(
            self.send(
                ServiceCall::post(RATES_PATH, body(&without_contact(request)))
                    .timeout_ms(quote_limit())
                    .idempotent(),
            ),
        )
    }

    fn supports_cod(&self) -> bool {
        true
    }

    fn shipments(&self) -> Option<&dyn CreatesShipments> {
        Some(self)
    }

    fn cancellation(&self) -> Option<&dyn CancelsShipments> {
        Some(self)
    }

    fn documents(&self) -> Option<&dyn ProvidesShippingDocuments> {
        Some(self)
    }

    fn tracking(&self) -> Option<&dyn TracksShipments> {
        Some(self)
    }

    fn webhooks(&self) -> Option<&dyn HandlesShippingWebhooks> {
        // WHY: services push events signed `v1` to `/ext/{key}/webhook` (plugin-manager), never to the carrier route.
        None
    }
}

impl CreatesShipments for ServiceShipping {
    fn create<'a>(&'a self, request: &'a ShipmentRequest) -> ProviderFuture<'a, ShipmentResult> {
        // WHY not idempotent: a retried booking could book twice; the booking reference makes a deliberate retry safe.
        Box::pin(self.send(ServiceCall::post(SHIPMENTS_PATH, body(request)).timeout_ms(booking_limit(BOOKING_MS))))
    }

    fn form_fields<'a>(&'a self, _store: &'a StoreId) -> ProviderFuture<'a, Vec<ShipmentField>> {
        #[derive(Deserialize)]
        struct Fields {
            fields: Vec<ShipmentField>,
        }
        Box::pin(async move {
            let fields: Fields = self
                .send(
                    ServiceCall::get(FORM_FIELDS_PATH)
                        .timeout_ms(quote_limit())
                        .idempotent(),
                )
                .await?;
            Ok(fields.fields)
        })
    }
}

impl CancelsShipments for ServiceShipping {
    fn cancel<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, ()> {
        Box::pin(async move {
            let _: Value = self
                .send(
                    ServiceCall::post(CANCEL_PATH, body(shipment))
                        .timeout_ms(booking_limit(CANCEL_MS))
                        .idempotent(),
                )
                .await?;
            Ok(())
        })
    }
}

impl ProvidesShippingDocuments for ServiceShipping {
    fn document<'a>(&'a self, shipment: &'a ShipmentRef, kind: DocumentType) -> ProviderFuture<'a, ShippingDocument> {
        #[derive(Deserialize)]
        struct Document {
            #[serde(default = "default_filename")]
            filename: String,
            #[serde(default = "default_mime")]
            mime: String,
            content_base64: String,
        }
        Box::pin(async move {
            let mut payload = body(shipment);
            if let Value::Object(map) = &mut payload {
                map.insert("type".into(), json!(kind));
            }
            let doc: Document = self
                .send(
                    ServiceCall::post(DOCUMENT_PATH, payload)
                        .timeout_ms(booking_limit(BOOKING_MS))
                        .idempotent(),
                )
                .await?;
            if doc.content_base64.len() > DOCUMENT_MAX_BASE64 {
                return Err(ProviderError::new("document_too_large", "the document is too large"));
            }
            let content = base64::decode(&doc.content_base64)
                .ok_or_else(|| ProviderError::new("service_bad_response", "the document is not base64"))?;
            Ok(ShippingDocument {
                content,
                mime: doc.mime,
                filename: doc.filename,
            })
        })
    }
}

fn default_filename() -> String {
    "label.pdf".to_string()
}

fn default_mime() -> String {
    "application/pdf".to_string()
}

impl TracksShipments for ServiceShipping {
    fn track<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, Vec<TrackingEvent>> {
        #[derive(Deserialize)]
        struct Events {
            events: Vec<TrackingEvent>,
        }
        Box::pin(async move {
            let events: Events = self
                .send(
                    ServiceCall::post(TRACK_PATH, body(shipment))
                        .timeout_ms(service_limit(sync_limit(), TRACK_MS))
                        .idempotent(),
                )
                .await?;
            Ok(events.events)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_refusal_carries_its_code_and_message() {
        let response = ServiceResponse {
            status: 200,
            body: json!({"error": {"code": "picked_up", "message": "already picked up"}}),
        };
        let error = read::<RateResult>(response).unwrap_err();
        assert_eq!(
            (error.code.as_str(), error.message.as_str()),
            ("picked_up", "already picked up")
        );
    }

    #[test]
    fn a_malformed_body_is_a_bad_response() {
        let response = ServiceResponse {
            status: 200,
            body: json!({"rates": "nope"}),
        };
        assert_eq!(read::<RateResult>(response).unwrap_err().code, "service_bad_response");
    }
}
