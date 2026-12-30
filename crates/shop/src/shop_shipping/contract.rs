//! Public contract of shipping providers: quoting rates is mandatory; booking, cancelling, documents, tracking and
//! carrier webhooks are optional capabilities, each a trait of its own reached through an accessor. Providers
//! register against [`ShippingCapability`] in the capability registry of the core — a bundled plugin (P4) with a
//! Rust implementation, or an external service (P2) through the shop's adapter speaking the shared OpenAPI
//! contract `shipping_v1`. Every value is plain data: providers never see database models.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-story US-shop-shipping-address-codes
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::sync::Arc;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::capabilities::{Capability, Readiness};
use gp247_core::plugin_manager::application::kinds::KindFuture;
use laravel::numeric::Decimal;
use serde::{Deserialize, Serialize};

pub use crate::shop_shipping::domain::status::ShipmentStatus;

/// A provider answer computed later.
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

/// Free-form, secret-free data a provider attaches (`image` of a rate, carrier ids of a shipment…).
pub type Meta = BTreeMap<String, serde_json::Value>;

/// Why a provider could not do what was asked. `message` is shown to administrators after cleaning (carrier
/// refusals such as "already picked up"); shoppers only ever see a generic text. It must not carry secrets.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
#[error("{code}: {message}")]
pub struct ProviderError {
    /// Stable code (`unavailable`, `refused`, `not_supported`…).
    pub code: String,
    /// Human text.
    #[serde(default)]
    pub message: String,
}

impl ProviderError {
    /// An error with a code and a message.
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

/// The `shipping` capability, version 1.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
#[derive(Debug, Clone, Copy)]
pub struct ShippingCapability;

impl Capability for ShippingCapability {
    const NAME: &'static str = "shipping";
    const VERSION: u32 = 1;
    type Provider = dyn ShippingProvider;

    fn readiness(provider: Arc<Self::Provider>, store: StoreId) -> KindFuture<'static, Readiness> {
        Box::pin(async move {
            provider
                .readiness(&store)
                .await
                .unwrap_or_else(|error| Readiness::Error(error.code))
        })
    }
}

/// An amount in a currency: a non-negative decimal (never floating point) and an upper-case ISO-4217 code.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-rate-snapshot
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Money {
    /// Amount; zero for anything negative.
    pub amount: Decimal,
    /// Currency code.
    pub currency: String,
}

impl Money {
    /// An amount (negative becomes zero) in `currency` (trimmed, upper case).
    pub fn new(amount: Decimal, currency: &str) -> Self {
        let zero = Decimal::from(0);
        Self {
            amount: if amount > zero { amount } else { zero },
            currency: currency.trim().to_ascii_uppercase(),
        }
    }

    /// Parses a decimal text; anything that is not a decimal is zero (S-Cart PHP `Money`).
    pub fn parse(amount: &str, currency: &str) -> Self {
        Self::new(
            Decimal::from_str(amount.trim()).unwrap_or_else(|_| Decimal::from(0)),
            currency,
        )
    }

    /// Zero in `currency`.
    pub fn zero(currency: &str) -> Self {
        Self::new(Decimal::from(0), currency)
    }
}

/// Catalogue codes of an address picked from an address provider (empty when typed by hand).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-address-codes
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressCodes {
    /// Address provider id (`AddressVN`).
    #[serde(default)]
    pub provider: String,
    /// Version of the provider's data.
    #[serde(default)]
    pub data_version: String,
    /// Component key (`province`, `ward`…) => code.
    #[serde(default)]
    pub components: BTreeMap<String, String>,
}

impl AddressCodes {
    /// Whether no code is known.
    pub fn is_empty(&self) -> bool {
        self.components.is_empty()
    }
}

/// A postal address as the shopper or shop wrote it, with catalogue codes when known.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-address-codes
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippingAddress {
    /// Recipient or sender name.
    #[serde(default)]
    pub name: String,
    /// Phone.
    #[serde(default)]
    pub phone: String,
    /// ISO-2 country.
    #[serde(default)]
    pub country: String,
    /// City / province name.
    #[serde(default)]
    pub province: String,
    /// District (three-level countries).
    #[serde(default)]
    pub district: String,
    /// Ward.
    #[serde(default)]
    pub ward: String,
    /// Street line.
    #[serde(default)]
    pub line1: String,
    /// Second line.
    #[serde(default)]
    pub line2: String,
    /// Postcode.
    #[serde(default)]
    pub postcode: String,
    /// E-mail.
    #[serde(default)]
    pub email: String,
    /// Company.
    #[serde(default)]
    pub company: String,
    /// Catalogue codes.
    #[serde(default)]
    pub codes: AddressCodes,
}

/// One line of goods: one unit's weight in grams and dimensions in centimetres, already converted.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippingItem {
    /// Name.
    pub name: String,
    /// Quantity (≥ 1).
    pub qty: u32,
    /// Weight of one unit in grams.
    pub weight_grams: u32,
    /// Value of one unit.
    pub unit_value: Money,
    /// SKU.
    #[serde(default)]
    pub sku: String,
    /// Length in cm (0 = unknown).
    #[serde(default)]
    pub length_cm: u32,
    /// Width in cm.
    #[serde(default)]
    pub width_cm: u32,
    /// Height in cm.
    #[serde(default)]
    pub height_cm: u32,
    /// Product id.
    #[serde(default)]
    pub product_id: String,
    /// Chosen options, readable (`Màu: Xanh, Size: M`).
    #[serde(default)]
    pub variant: String,
    /// EAN, else UPC, JAN, ISBN.
    #[serde(default)]
    pub barcode: String,
    /// Manufacturer part number.
    #[serde(default)]
    pub mpn: String,
    /// Brand name.
    #[serde(default)]
    pub brand: String,
    /// First category title.
    #[serde(default)]
    pub category: String,
    /// Image URL.
    #[serde(default)]
    pub image_url: String,
    /// Carrier-specific data added by item resolvers.
    #[serde(default)]
    pub meta: Meta,
}

impl ShippingItem {
    /// Weight of the whole line in grams.
    pub fn line_weight_grams(&self) -> u64 {
        u64::from(self.weight_grams) * u64::from(self.qty)
    }
}

/// A packed parcel the administrator measured.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parcel {
    /// Weight in grams.
    pub weight_grams: u32,
    /// Length in cm.
    pub length_cm: u32,
    /// Width in cm.
    pub width_cm: u32,
    /// Height in cm.
    pub height_cm: u32,
}

/// What a carrier needs to quote.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateRequest {
    /// Store.
    pub store_id: String,
    /// Pick-up address of the store.
    pub origin: ShippingAddress,
    /// Delivery address.
    pub destination: ShippingAddress,
    /// Goods (digital lines excluded).
    pub items: Vec<ShippingItem>,
    /// Value of the goods, in the base currency.
    pub declared_value: Money,
    /// Cash to collect on delivery, when the payment method is cash on delivery.
    #[serde(default)]
    pub cod_amount: Option<Money>,
    /// Payment method, when chosen.
    #[serde(default)]
    pub payment_method: String,
}

impl RateRequest {
    /// Weight of every line in grams.
    pub fn total_weight_grams(&self) -> u64 {
        self.items.iter().map(ShippingItem::line_weight_grams).sum()
    }
}

/// One service a carrier offers for a request, in the carrier's currency.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShippingRate {
    /// Service code (empty for a carrier with a single service).
    #[serde(default)]
    pub service_code: String,
    /// Title shown to shoppers.
    pub title: String,
    /// Price.
    pub amount: Money,
    /// Earliest delivery, in days.
    #[serde(default)]
    pub eta_min_days: Option<u32>,
    /// Latest delivery, in days.
    #[serde(default)]
    pub eta_max_days: Option<u32>,
    /// Unix second the quote stops being valid (`None` = quote time + 30 minutes).
    #[serde(default)]
    pub expires_at: Option<i64>,
    /// Extra data (`image` URL…), never secrets.
    #[serde(default)]
    pub meta: Meta,
}

/// A soft quoting problem (`origin_missing`, `address_unsupported`…).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateError {
    /// Code.
    pub code: String,
    /// Text for the log / administrators.
    #[serde(default)]
    pub message: String,
}

/// A carrier's answer to a request.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-checkout-rates
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateResult {
    /// Rates.
    #[serde(default)]
    pub rates: Vec<ShippingRate>,
    /// Soft problems.
    #[serde(default)]
    pub errors: Vec<RateError>,
}

/// What a carrier needs to book a shipment.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipmentRequest {
    /// Order id.
    pub order_id: String,
    /// Store.
    pub store_id: String,
    /// Reference the carrier must use for the booking: the order id, then `<order id>-<attempt>` after a cancel.
    pub booking_reference: String,
    /// Chosen service.
    #[serde(default)]
    pub service_code: String,
    /// Pick-up address.
    pub origin: ShippingAddress,
    /// Delivery address.
    pub destination: ShippingAddress,
    /// Goods.
    pub items: Vec<ShippingItem>,
    /// Value of the goods.
    pub declared_value: Money,
    /// Cash to collect (zero when none).
    pub cod_amount: Money,
    /// Note to the carrier.
    #[serde(default)]
    pub note: String,
    /// Values of the carrier's own form fields.
    #[serde(default)]
    pub extra: BTreeMap<String, String>,
    /// Measured parcel.
    #[serde(default)]
    pub parcel: Option<Parcel>,
}

impl ShipmentRequest {
    /// Weight of every line in grams.
    pub fn total_weight_grams(&self) -> u64 {
        self.items.iter().map(ShippingItem::line_weight_grams).sum()
    }
}

/// A booked shipment as the carrier reports it.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipmentResult {
    /// Tracking number.
    pub tracking_number: String,
    /// Status.
    #[serde(default)]
    pub status: ShipmentStatus,
    /// Fee the carrier charges.
    #[serde(default)]
    pub fee: Option<Money>,
    /// Public tracking page (`http(s)` only; anything else is dropped).
    #[serde(default)]
    pub tracking_url: String,
    /// Carrier's own id.
    #[serde(default)]
    pub provider_reference: String,
    /// Expected delivery, as text.
    #[serde(default)]
    pub eta_text: String,
    /// Extra data, never secrets.
    #[serde(default)]
    pub meta: Meta,
}

/// The shipment an operation is about.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipmentRef {
    /// Tracking number.
    pub tracking_number: String,
    /// Store owning the shipment.
    pub store_id: String,
    /// Carrier's own id.
    #[serde(default)]
    pub provider_reference: String,
}

/// Kind of shipping document.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentType {
    /// Shipping label.
    Label,
    /// Invoice.
    Invoice,
}

impl DocumentType {
    /// Parses `label` / `invoice`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "label" => Some(Self::Label),
            "invoice" => Some(Self::Invoice),
            _ => None,
        }
    }
}

/// A document streamed to the administrator (never stored).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShippingDocument {
    /// Bytes.
    pub content: Vec<u8>,
    /// Media type.
    pub mime: String,
    /// File name.
    pub filename: String,
}

/// A tracking event of a shipment.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackingEvent {
    /// Tracking number.
    pub tracking_number: String,
    /// Normalised status; `None` = informational (timeline only).
    #[serde(default)]
    pub status: Option<ShipmentStatus>,
    /// Carrier's own status code.
    #[serde(default)]
    pub provider_status: String,
    /// Unix second it happened (0 = now).
    #[serde(default)]
    pub occurred_at: i64,
    /// Text.
    #[serde(default)]
    pub message: String,
    /// Whether the carrier settled the cash it collected.
    #[serde(default)]
    pub cod_settled: bool,
    /// Cash the carrier reports as collected.
    #[serde(default)]
    pub cod_amount: Option<Money>,
    /// Fee update.
    #[serde(default)]
    pub fee: Option<Money>,
}

/// A carrier's HTTP call to the shop, as received (the provider authenticates it).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebhookRequest {
    /// HTTP method.
    pub method: String,
    /// Headers, names in lower case.
    pub headers: Vec<(String, String)>,
    /// Query string (without `?`).
    pub query: String,
    /// Raw body.
    pub body: Vec<u8>,
}

impl WebhookRequest {
    /// First value of header `name` (case-insensitive).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// What a provider made of a webhook call.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookResult {
    /// Whether the call is authentic; nothing is written otherwise.
    pub verified: bool,
    /// The store whose secret authenticated the call, when the carrier keeps one secret per store: events then only
    /// reach shipments of that store. `None` = one secret for every store.
    pub store: Option<String>,
    /// Events.
    pub events: Vec<TrackingEvent>,
    /// HTTP status answered to the carrier.
    pub http_status: u16,
}

impl WebhookResult {
    /// An authentic call carrying `events`.
    pub fn accepted(events: Vec<TrackingEvent>) -> Self {
        Self {
            verified: true,
            store: None,
            events,
            http_status: 200,
        }
    }

    /// An authentic call checked with the secret of `store`: its events only reach that store's shipments.
    pub fn accepted_for(store: impl Into<String>, events: Vec<TrackingEvent>) -> Self {
        Self {
            store: Some(store.into()),
            ..Self::accepted(events)
        }
    }

    /// A refused call (`403` unless the provider chose another 4xx).
    pub fn rejected(http_status: u16) -> Self {
        Self {
            verified: false,
            store: None,
            events: Vec::new(),
            http_status,
        }
    }
}

/// Kind of a carrier-specific booking field.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    /// One line of text.
    Text,
    /// One of the options.
    Select,
    /// On / off.
    Checkbox,
}

/// A choice of a select field.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldOption {
    /// Value.
    pub value: String,
    /// Label.
    pub label: String,
}

/// A carrier-specific field of the booking form.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipmentField {
    /// Name (`[a-z][a-z0-9_]*`), key of [`ShipmentRequest::extra`].
    pub name: String,
    /// Label.
    pub label: String,
    /// Kind.
    #[serde(rename = "type")]
    pub kind: FieldType,
    /// Whether a value is required.
    #[serde(default)]
    pub required: bool,
    /// Longest value.
    #[serde(default = "default_field_max")]
    pub max: usize,
    /// Choices of a select.
    #[serde(default)]
    pub options: Vec<FieldOption>,
}

fn default_field_max() -> usize {
    255
}

/// Looks up the store of a shipment by tracking number (providers keep one secret per store).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub trait ShipmentLookup: Send + Sync {
    /// Store owning `tracking_number` for this provider, `None` when unknown.
    fn store_of<'a>(&'a self, tracking_number: &'a str) -> Pin<Box<dyn Future<Output = Option<String>> + Send + 'a>>;
}

/// Books shipments.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub trait CreatesShipments: Send + Sync {
    /// Books `request`; a carrier reporting the booking reference already exists answers with that shipment.
    fn create<'a>(&'a self, request: &'a ShipmentRequest) -> ProviderFuture<'a, ShipmentResult>;

    /// Carrier-specific fields of the booking form.
    fn form_fields<'a>(&'a self, store: &'a StoreId) -> ProviderFuture<'a, Vec<ShipmentField>> {
        let _ = store;
        Box::pin(async { Ok(Vec::new()) })
    }
}

/// Cancels shipments at the carrier.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub trait CancelsShipments: Send + Sync {
    /// Cancels; a refusal (already picked up) is an error with the carrier's reason.
    fn cancel<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, ()>;
}

/// Provides labels and invoices.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub trait ProvidesShippingDocuments: Send + Sync {
    /// The document of `kind` for `shipment`.
    fn document<'a>(&'a self, shipment: &'a ShipmentRef, kind: DocumentType) -> ProviderFuture<'a, ShippingDocument>;
}

/// Reports tracking events on request.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub trait TracksShipments: Send + Sync {
    /// Current events of `shipment`.
    fn track<'a>(&'a self, shipment: &'a ShipmentRef) -> ProviderFuture<'a, Vec<TrackingEvent>>;
}

/// Receives carrier webhooks on `POST /shipping/webhook/{key}`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub trait HandlesShippingWebhooks: Send + Sync {
    /// Authenticates `request` (signature, secret or re-fetch from the carrier — money-moving events must come from
    /// a trusted source) and turns it into events.
    fn handle<'a>(
        &'a self,
        request: &'a WebhookRequest,
        lookup: &'a dyn ShipmentLookup,
    ) -> ProviderFuture<'a, WebhookResult>;
}

/// A carrier.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub trait ShippingProvider: Send + Sync {
    /// Rates for `request` (mandatory). A carrier that cannot quote answers no rate and an error, not `Err`.
    fn rates<'a>(&'a self, request: &'a RateRequest) -> ProviderFuture<'a, RateResult>;

    /// Whether the carrier collects cash on delivery.
    fn supports_cod(&self) -> bool {
        false
    }

    /// The booking capability, when implemented.
    fn shipments(&self) -> Option<&dyn CreatesShipments> {
        None
    }

    /// The cancel capability, when implemented.
    fn cancellation(&self) -> Option<&dyn CancelsShipments> {
        None
    }

    /// The document capability, when implemented.
    fn documents(&self) -> Option<&dyn ProvidesShippingDocuments> {
        None
    }

    /// The tracking capability, when implemented.
    fn tracking(&self) -> Option<&dyn TracksShipments> {
        None
    }

    /// The webhook capability, when implemented.
    fn webhooks(&self) -> Option<&dyn HandlesShippingWebhooks> {
        None
    }

    /// Admin path of the provider's own settings screen.
    fn settings_path(&self) -> Option<&str> {
        None
    }

    /// Conditions of the provider itself for `store` (credentials set…).
    fn readiness<'a>(&'a self, store: &'a StoreId) -> ProviderFuture<'a, Readiness> {
        let _ = store;
        Box::pin(async { Ok(Readiness::Ok) })
    }
}
