//! Shipments of an order (S-Cart PHP `ShipmentService`): book with the carrier — at most one active shipment, a
//! repeated booking returns the existing one, a booking the shop cannot save is cancelled at the carrier — cancel
//! once the carrier confirms, stream documents, record hand-written tracking, and read shipments with their timeline.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-story US-shop-shipping-cod
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use std::time::Duration;

use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::time::ExactDuration;
use serde::Serialize;

use super::events::{apply_to_order, history, record_event, trans};
use super::guard::guarded;
use super::items::{ProductLine, from_product, pieces_of};
use super::providers::{CapabilitySet, ShippingProviderEntry, ShippingProviders, capabilities};
use super::rate_service::exchange_rates;
use super::settings::{StoreSettings, cod_methods, codes_from_meta};
use crate::shop_admin::domain::order::history::through;
use crate::shop_shipping::contract::{
    DocumentType, Money, Parcel, ProviderError, ShipmentField, ShipmentRef, ShipmentRequest, ShipmentStatus,
    ShippingAddress, ShippingDocument, ShippingItem, TrackingEvent,
};
use crate::shop_shipping::domain::cod::{cod_prefill, convert_money};
use crate::shop_shipping::domain::item::rescale;
use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::shop_shipping::domain::status::order_locked;
use crate::shop_shipping::domain::tracking::{
    booking_reference, cut_chars, escape_html, log_text, safe_tracking_url, storable,
};

/// Provider key of hand-written tracking.
pub const MANUAL: &str = "manual";
/// How long one booking holds its order, at most (the carrier call is bounded well below).
const BOOKING_LOCK_SECONDS: u64 = 120;
/// Event source: an administrator.
pub const SOURCE_ADMIN: &str = "admin";
/// Longest note to the carrier.
const NOTE_MAX: usize = 500;

/// Why a shipment operation did not happen (translation keys of S-Cart PHP).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, thiserror::Error)]
pub enum ShipmentError {
    /// The order or shipment does not exist (in this store).
    #[error("not found")]
    NotFound,
    /// The order is cancelled, done or refunded.
    #[error("admin.shipment.order_locked")]
    OrderLocked,
    /// The order already has an active shipment.
    #[error("admin.shipment.active_exists")]
    ActiveExists,
    /// The carrier is not running for the store or cannot do this.
    #[error("admin.shipment.no_provider")]
    NoProvider,
    /// The carrier refused or failed.
    #[error("{0}")]
    Carrier(ProviderError),
    /// Database or container failure.
    #[error("{0}")]
    Framework(laravel::Error),
}

impl From<laravel::Error> for ShipmentError {
    fn from(error: laravel::Error) -> Self {
        Self::Framework(error)
    }
}

impl ShipmentError {
    /// Translation key of the message shown to the administrator, `None` for a carrier text or a failure.
    pub fn message_key(&self) -> Option<&'static str> {
        match self {
            Self::OrderLocked => Some("admin.shipment.order_locked"),
            Self::ActiveExists => Some("admin.shipment.active_exists"),
            Self::NoProvider => Some("admin.shipment.no_provider"),
            Self::NotFound | Self::Carrier(_) | Self::Framework(_) => None,
        }
    }
}

/// A stored shipment.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Shipment {
    /// Id.
    pub id: String,
    /// Order.
    pub order_id: String,
    /// Store.
    pub store_id: String,
    /// Provider id.
    pub plugin_key: String,
    /// Service.
    pub service_code: String,
    /// Tracking number.
    pub tracking_number: String,
    /// Public tracking page.
    pub tracking_url: String,
    /// Carrier's own id.
    pub provider_reference: String,
    /// Status text.
    pub status: String,
    /// Carrier status code.
    pub provider_status: String,
    /// Carrier fee.
    pub fee: Decimal,
    /// Cash to collect.
    pub cod_amount: Decimal,
    /// Carrier currency.
    pub currency: String,
    /// Weight booked.
    pub weight_grams: i32,
    /// JSON meta (`last_event_at`, `eta`…).
    pub meta: String,
    /// Last sync, `YYYY-MM-DD HH:MM:SS` UTC.
    pub last_synced_at: Option<String>,
    /// Cancellation time.
    pub cancelled_at: Option<String>,
    /// Creation time.
    pub created_at: Option<String>,
}

impl Shipment {
    /// Status.
    pub fn shipment_status(&self) -> ShipmentStatus {
        ShipmentStatus::from_stored(&self.status)
    }

    /// Whether it still counts (not cancelled).
    pub fn is_active(&self) -> bool {
        self.status != ShipmentStatus::Cancelled.as_str()
    }

    /// The reference the carrier operations take.
    pub fn reference(&self) -> ShipmentRef {
        ShipmentRef {
            tracking_number: self.tracking_number.clone(),
            store_id: self.store_id.clone(),
            provider_reference: self.provider_reference.clone(),
        }
    }

    /// `meta.last_event_at` (0 when none).
    pub fn last_event_at(&self) -> i64 {
        serde_json::from_str::<serde_json::Value>(&self.meta)
            .ok()
            .and_then(|m| m.get("last_event_at").and_then(serde_json::Value::as_i64))
            .unwrap_or(0)
    }
}

/// Shipments matching every given filter, newest first.
async fn select(id: Option<&str>, order_id: Option<&str>, by: Option<(&str, &str)>) -> laravel::Result<Vec<Shipment>> {
    let (plugin_key, tracking) = (by.map(|b| b.0), by.map(|b| b.1));
    db::query!(
        "SELECT id, order_id, store_id, plugin_key, COALESCE(service_code, '') AS service_code, COALESCE(tracking_number, '') AS tracking_number, COALESCE(tracking_url, '') AS tracking_url, COALESCE(provider_reference, '') AS provider_reference, status, COALESCE(provider_status, '') AS provider_status, fee, cod_amount, COALESCE(currency, '') AS currency, weight_grams, COALESCE(meta, '') AS meta, to_char(last_synced_at, 'YYYY-MM-DD HH24:MI:SS') AS last_synced_at, to_char(cancelled_at, 'YYYY-MM-DD HH24:MI:SS') AS cancelled_at, to_char(created_at, 'YYYY-MM-DD HH24:MI:SS') AS created_at FROM gp247_shop_shipment WHERE ({id}::text IS NULL OR id = {id}::text) AND ({order_id}::text IS NULL OR order_id = {order_id}::text) AND ({plugin_key}::text IS NULL OR plugin_key = {plugin_key}::text) AND ({tracking}::text IS NULL OR tracking_number = {tracking}::text) ORDER BY created_at DESC, id DESC"
    )
    .select_as()
    .await
}

/// The shipment `id`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn find(id: &str) -> laravel::Result<Option<Shipment>> {
    Ok(select(Some(id), None, None).await?.into_iter().next())
}

/// Shipments of `order_id`, newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn of_order(order_id: &str) -> laravel::Result<Vec<Shipment>> {
    select(None, Some(order_id), None).await
}

/// The active shipment of `order_id` (hand-written ones count), newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn active(order_id: &str) -> laravel::Result<Option<Shipment>> {
    Ok(of_order(order_id).await?.into_iter().find(Shipment::is_active))
}

/// A timeline entry.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct TimelineEntry {
    /// Status (empty for informational events).
    pub status: String,
    /// Carrier status.
    pub provider_status: String,
    /// When, `YYYY-MM-DD HH:MM:SS` UTC.
    pub occurred_at: Option<String>,
    /// Text.
    pub message: String,
    /// `webhook`, `sync` or `admin`.
    pub source: String,
}

/// Timeline of shipment `id`, oldest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn timeline(id: &str) -> laravel::Result<Vec<TimelineEntry>> {
    db::query!(
        "SELECT COALESCE(status, '') AS status, COALESCE(provider_status, '') AS provider_status, to_char(occurred_at, 'YYYY-MM-DD HH24:MI:SS') AS occurred_at, COALESCE(message, '') AS message, source FROM gp247_shop_shipment_event WHERE shipment_id = {id} ORDER BY occurred_at, id"
    )
    .select_as()
    .await
}

/// An order as the shipping screens read it.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct OrderFacts {
    /// Id.
    pub id: String,
    /// Store.
    pub store_id: String,
    /// Order status.
    pub status: i32,
    /// Shipping status.
    pub shipping_status: i32,
    /// Payment method.
    pub payment_method: String,
    /// Still owed.
    pub balance: Decimal,
    /// Goods value.
    pub subtotal: Decimal,
    /// Currency.
    pub currency: String,
    /// Recipient first name.
    pub first_name: String,
    /// Recipient last name.
    pub last_name: String,
    /// Phone.
    pub phone: String,
    /// E-mail.
    pub email: String,
    /// Country.
    pub country: String,
    /// Province / city.
    pub city: String,
    /// District.
    pub district: String,
    /// Ward.
    pub ward: String,
    /// Street.
    pub address1: String,
    /// Line 2.
    pub address2: String,
    /// Line 3.
    pub address3: String,
    /// Postcode.
    pub postcode: String,
    /// Address codes.
    pub address_meta: String,
    /// Chosen rate snapshot.
    pub shipping_rate: String,
    /// Shipping method (provider id).
    pub shipping_method: String,
    /// Service.
    pub shipping_service: String,
}

/// The order `id` of `store` (`None` for another store's order).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn order(id: &str, store: Option<&StoreId>) -> laravel::Result<Option<OrderFacts>> {
    let rows: Vec<OrderFacts> = db::query!(
        "SELECT id, COALESCE(store_id, '1') AS store_id, status, shipping_status, COALESCE(payment_method, '') AS payment_method, COALESCE(balance, 0) AS balance, COALESCE(subtotal, 0) AS subtotal, currency, first_name, COALESCE(last_name, '') AS last_name, COALESCE(phone, '') AS phone, COALESCE(email, '') AS email, COALESCE(country, '') AS country, COALESCE(city, '') AS city, COALESCE(district, '') AS district, COALESCE(ward, '') AS ward, COALESCE(address1, '') AS address1, COALESCE(address2, '') AS address2, COALESCE(address3, '') AS address3, COALESCE(postcode, '') AS postcode, COALESCE(address_meta, '') AS address_meta, COALESCE(shipping_rate, '') AS shipping_rate, COALESCE(shipping_method, '') AS shipping_method, COALESCE(shipping_service, '') AS shipping_service FROM gp247_shop_order WHERE id = {id}"
    )
    .select_as()
    .await?;
    Ok(rows
        .into_iter()
        .next()
        .filter(|o| store.is_none_or(|s| s.as_str() == o.store_id)))
}

/// What the administrator submits to book.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct BookingInput {
    /// Carrier.
    pub plugin_key: String,
    /// Service.
    pub service_code: String,
    /// Recipient.
    pub name: String,
    /// Phone.
    pub phone: String,
    /// Province.
    pub province: String,
    /// District.
    pub district: String,
    /// Ward.
    pub ward: String,
    /// Street.
    pub address: String,
    /// Second line.
    pub address2: String,
    /// Parcel weight (0 = from the lines).
    pub weight_grams: u32,
    /// Parcel length.
    pub length_cm: u32,
    /// Parcel width.
    pub width_cm: u32,
    /// Parcel height.
    pub height_cm: u32,
    /// Declared value, order currency.
    pub declared_value: Decimal,
    /// Cash to collect, order currency.
    pub cod_amount: Decimal,
    /// Note.
    pub note: String,
    /// Carrier fields.
    pub extra: BTreeMap<String, String>,
}

/// The carriers of a store that can book, with what each can do.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn bookable(store: &StoreId) -> laravel::Result<Vec<(ShippingProviderEntry, CapabilitySet)>> {
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let providers = laravel::resolve::<ShippingProviders>().await?;
    Ok(providers
        .running(store, &snapshot)
        .into_iter()
        .map(|entry| {
            let set = capabilities(&entry, &snapshot);
            (entry, set)
        })
        .collect())
}

/// The running carrier `key` of `store` with its capabilities.
pub(crate) async fn carrier(
    store: &StoreId,
    key: &str,
) -> laravel::Result<Option<(ShippingProviderEntry, CapabilitySet)>> {
    Ok(bookable(store).await?.into_iter().find(|(entry, _)| entry.id == key))
}

/// Prefilled booking form of `order` (provider of the chosen rate, recipient, weight of the lines, COD balance).
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn defaults(order: &OrderFacts, locale: &str) -> laravel::Result<BookingInput> {
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    let snapshot = RateSnapshot::from_json(&order.shipping_rate);
    let capable: Vec<String> = bookable(&store)
        .await?
        .into_iter()
        .filter(|(_, set)| set.shipments)
        .map(|(entry, _)| entry.id)
        .collect();
    let wanted = snapshot
        .as_ref()
        .map_or(order.shipping_method.clone(), |s| s.plugin_key.clone());
    let plugin_key = if capable.contains(&wanted) {
        wanted
    } else {
        capable.first().cloned().unwrap_or_default()
    };
    let service_code = match snapshot.as_ref().filter(|s| s.plugin_key == plugin_key) {
        Some(s) => s.service_code.clone(),
        None => order.shipping_service.clone(),
    };
    let settings = StoreSettings::load(&store).await?;
    let items = order_items(order, locale, settings.default_weight_grams()).await?;
    let weight: u64 = items.iter().map(ShippingItem::line_weight_grams).sum();
    let weight = if weight == 0 {
        u64::from(settings.default_weight_grams())
    } else {
        weight
    };
    Ok(BookingInput {
        plugin_key,
        service_code,
        name: format!("{} {}", order.first_name, order.last_name).trim().to_string(),
        phone: order.phone.clone(),
        province: order.city.clone(),
        district: order.district.clone(),
        ward: order.ward.clone(),
        address: order.address1.clone(),
        address2: format!("{} {}", order.address2, order.address3).trim().to_string(),
        weight_grams: u32::try_from(weight).unwrap_or(u32::MAX),
        length_cm: 0,
        width_cm: 0,
        height_cm: 0,
        declared_value: order.subtotal.clone(),
        cod_amount: cod_prefill(&order.payment_method, &cod_methods(), &order.balance),
        note: String::new(),
        extra: BTreeMap::new(),
    })
}

/// A line of the order.
#[derive(Debug, Clone, db::FromRow)]
struct DetailRow {
    product_id: String,
    name: String,
    price: Decimal,
    qty: Decimal,
    sku: String,
    attribute: String,
}

/// Goods of `order` through the shipping profile; a product that no longer exists ships with the default weight.
async fn order_items(order: &OrderFacts, locale: &str, default_grams: u32) -> laravel::Result<Vec<ShippingItem>> {
    let id = order.id.as_str();
    let rows: Vec<DetailRow> = db::query!(
        "SELECT COALESCE(product_id, '') AS product_id, COALESCE(name, '') AS name, COALESCE(price, 0) AS price, COALESCE(qty, 1) AS qty, COALESCE(sku, '') AS sku, COALESCE(attribute, '') AS attribute FROM gp247_shop_order_detail WHERE order_id = {id} ORDER BY id"
    )
    .select_as()
    .await?;
    let mut items = Vec::new();
    for row in rows {
        let value = Money::new(row.price.clone(), &order.currency);
        let line = ProductLine {
            product_id: row.product_id.clone(),
            qty: row.qty.clone(),
            options: row.attribute.clone(),
            unit_value: value.clone(),
            name: row.name.clone(),
        };
        let exists: Vec<String> = {
            let product_id = row.product_id.as_str();
            db::query!("SELECT id FROM gp247_shop_product WHERE id = {product_id}")
                .select_as()
                .await?
        };
        if exists.is_empty() {
            let (qty, weight_grams, unit_value) = pieces_of(&row.qty, default_grams, &value);
            items.push(ShippingItem {
                name: row.name,
                qty,
                weight_grams,
                unit_value,
                sku: row.sku,
                length_cm: 0,
                width_cm: 0,
                height_cm: 0,
                product_id: row.product_id,
                variant: String::new(),
                barcode: String::new(),
                mpn: String::new(),
                brand: String::new(),
                category: String::new(),
                image_url: String::new(),
                meta: Default::default(),
            });
        } else if let Some(item) = from_product(&line, locale, default_grams).await? {
            items.push(item);
        }
    }
    Ok(items)
}

/// The booking request of `order` with the administrator's `input`.
async fn booking_request(
    order: &OrderFacts,
    input: &BookingInput,
    fields: &[ShipmentField],
    attempt: u32,
    locale: &str,
) -> laravel::Result<ShipmentRequest> {
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    let settings = StoreSettings::load(&store).await?;
    let items = rescale(
        &order_items(order, locale, settings.default_weight_grams()).await?,
        u64::from(input.weight_grams),
    );
    let names: BTreeSet<&str> = fields.iter().map(|f| f.name.as_str()).collect();
    let extra = input
        .extra
        .iter()
        .filter(|(k, _)| names.contains(k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let line_weight: u64 = items.iter().map(ShippingItem::line_weight_grams).sum();
    let parcel_weight = if input.weight_grams > 0 {
        u64::from(input.weight_grams)
    } else {
        line_weight
    };
    let country = if order.country.trim().is_empty() {
        settings.origin().country
    } else {
        order.country.trim().to_ascii_uppercase()
    };
    Ok(ShipmentRequest {
        order_id: order.id.clone(),
        store_id: order.store_id.clone(),
        booking_reference: booking_reference(&order.id, attempt),
        service_code: input.service_code.clone(),
        origin: settings.origin(),
        destination: ShippingAddress {
            name: input.name.clone(),
            phone: input.phone.clone(),
            country,
            province: input.province.clone(),
            district: input.district.clone(),
            ward: input.ward.clone(),
            line1: input.address.clone(),
            line2: input.address2.clone(),
            postcode: order.postcode.clone(),
            email: order.email.clone(),
            company: String::new(),
            codes: codes_from_meta(&order.address_meta),
        },
        items,
        declared_value: Money::new(input.declared_value.clone(), &order.currency),
        cod_amount: Money::new(input.cod_amount.clone(), &order.currency),
        note: cut_chars(&input.note, NOTE_MAX),
        extra,
        parcel: Some(Parcel {
            weight_grams: u32::try_from(parcel_weight).unwrap_or(u32::MAX),
            length_cm: input.length_cm,
            width_cm: input.width_cm,
            height_cm: input.height_cm,
        }),
    })
}

/// Books a shipment of `order` with the carrier the administrator chose.
///
/// # Errors
///
/// [`ShipmentError`] when the order is locked, already shipping, the carrier cannot book or refuses; failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn create(
    order: &OrderFacts,
    input: &BookingInput,
    admin_id: &str,
    locale: &str,
) -> Result<Shipment, ShipmentError> {
    if order_locked(order.status) {
        return Err(ShipmentError::OrderLocked);
    }
    // WHY: two submissions of one order (double click, two staff) must not both book with the carrier.
    let lock = format!("gp247:shipping:booking:{}", order.id);
    let ttl = ExactDuration::from(Duration::from_secs(BOOKING_LOCK_SECONDS));
    if !laravel::cache::add(&lock, true, ttl).await? {
        return Err(ShipmentError::ActiveExists);
    }
    let booked = book(order, input, admin_id, locale).await;
    if let Err(error) = laravel::cache::forget(&lock).await {
        tracing::warn!(%error, "booking lock not released; it expires on its own");
    }
    booked
}

/// Books under the per-order lock of [`create`].
async fn book(
    order: &OrderFacts,
    input: &BookingInput,
    admin_id: &str,
    locale: &str,
) -> Result<Shipment, ShipmentError> {
    if active(&order.id).await?.is_some() {
        return Err(ShipmentError::ActiveExists);
    }
    let store = StoreId::parse(&order.store_id).unwrap_or_else(|_| StoreId::root());
    let Some((entry, set)) = carrier(&store, &input.plugin_key).await? else {
        return Err(ShipmentError::NoProvider);
    };
    if !set.shipments || entry.provider.shipments().is_none() {
        return Err(ShipmentError::NoProvider);
    }
    let fields = form_fields(&entry, &store).await;
    let attempt = u32::try_from(of_order(&order.id).await?.len()).unwrap_or(u32::MAX - 1) + 1;
    let request = booking_request(order, input, &fields, attempt, locale).await?;
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    let provider = Arc::clone(&entry.provider);
    let call = request.clone();
    let result = guarded(limit, async move {
        match provider.shipments() {
            Some(booking) => booking.create(&call).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await
    .map_err(ShipmentError::Carrier)?;
    if result.tracking_number.trim().is_empty() {
        return Err(ShipmentError::Carrier(ProviderError::new(
            "bad_answer",
            "no tracking number",
        )));
    }
    if let Some(existing) = by_tracking(&entry.id, &result.tracking_number).await? {
        return if existing.is_active() && existing.order_id == order.id {
            Ok(existing)
        } else if existing.order_id == order.id {
            Err(ShipmentError::ActiveExists)
        } else {
            Err(ShipmentError::Carrier(ProviderError::new(
                "tracking_taken",
                "the carrier answered with the tracking number of another order",
            )))
        };
    }
    let currency = result
        .fee
        .as_ref()
        .map_or(request.cod_amount.currency.clone(), |f| f.currency.clone());
    let cod = convert_money(&request.cod_amount, &currency, &exchange_rates().await?, 2);
    let Some(cod) = cod else {
        // WHY: amount and currency of a shipment must match; a COD the shop cannot convert is not booked.
        cancel_orphan(&entry, &result.tracking_number, &order.store_id).await;
        return Err(ShipmentError::Carrier(ProviderError::new(
            "currency_unknown",
            "the carrier answered in a currency the shop does not have",
        )));
    };
    let saved = save_booking(order, &entry.id, &request, &result, &cod, admin_id, locale).await;
    match saved {
        Ok(Some(shipment)) => Ok(shipment),
        Ok(None) => {
            cancel_orphan(&entry, &result.tracking_number, &order.store_id).await;
            Err(ShipmentError::ActiveExists)
        }
        Err(error) => {
            cancel_orphan(&entry, &result.tracking_number, &order.store_id).await;
            Err(error.into())
        }
    }
}

/// Carrier fields of the booking form (none when the carrier fails to list them).
pub(crate) async fn form_fields(entry: &ShippingProviderEntry, store: &StoreId) -> Vec<ShipmentField> {
    let provider = Arc::clone(&entry.provider);
    let store = store.clone();
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_provider_timeout_ms;
    guarded(limit, async move {
        match provider.shipments() {
            Some(booking) => booking.form_fields(&store).await,
            None => Ok(Vec::new()),
        }
    })
    .await
    .unwrap_or_default()
}

/// The shipment of carrier `plugin_key` with `tracking`.
pub(crate) async fn by_tracking(plugin_key: &str, tracking: &str) -> laravel::Result<Option<Shipment>> {
    Ok(select(None, None, Some((plugin_key, tracking)))
        .await?
        .into_iter()
        .next())
}

/// Writes a booking (shipment, first event, history, order status) in one transaction; `None` when the order got an
/// active shipment meanwhile (checked under the order's row lock).
async fn save_booking(
    order: &OrderFacts,
    plugin_key: &str,
    request: &ShipmentRequest,
    result: &crate::shop_shipping::contract::ShipmentResult,
    cod: &Money,
    admin_id: &str,
    locale: &str,
) -> laravel::Result<Option<Shipment>> {
    let currency = cod.currency.clone();
    let id = laravel::str::uuid7().to_string();
    let now = laravel::now().timestamp().as_second();
    let mut meta = carrier_meta(&result.meta);
    if !result.eta_text.is_empty() {
        meta.insert("eta".into(), serde_json::Value::String(result.eta_text.clone()));
    }
    meta.insert("last_event_at".into(), serde_json::Value::from(now));
    let meta = serde_json::to_string(&meta).unwrap_or_default();
    let fee = storable(result.fee.clone());
    if fee.is_none() && result.fee.is_some() {
        // WHY kept without its fee: the carrier already booked it; the fee is information only.
        tracing::warn!(provider = plugin_key, "carrier fee the shop cannot store; dropped");
    }
    let fee = fee.map_or_else(|| Decimal::from(0), |f| f.amount);
    let request_json = serde_json::to_string(request).unwrap_or_default();
    let parcel = request
        .parcel
        .map_or(request.total_weight_grams(), |p| u64::from(p.weight_grams));
    let weight = i32::try_from(parcel).unwrap_or(i32::MAX);
    let (tracking, url) = (result.tracking_number.clone(), safe_tracking_url(&result.tracking_url));
    let status = result.status.as_str();
    let (order_id, store_id, service_code) = (
        order.id.as_str(),
        order.store_id.as_str(),
        request.service_code.as_str(),
    );
    let (reference, cod_amount) = (result.provider_reference.as_str(), cod.amount.clone());
    let saved = db::transaction(async |tx| {
        let actives: Vec<(Option<String>,)> = db::query!(
            tx,
            "SELECT s.id FROM gp247_shop_order o LEFT JOIN gp247_shop_shipment s ON s.order_id = o.id AND s.status <> 'cancelled' WHERE o.id = {order_id} FOR UPDATE OF o"
        )
        .select_as()
        .await?;
        if actives.iter().any(|(s,)| s.is_some()) {
            return Ok(false);
        }
        db::query!(
            tx,
            "INSERT INTO gp247_shop_shipment (id, order_id, store_id, plugin_key, service_code, tracking_number, tracking_url, provider_reference, status, fee, cod_amount, currency, weight_grams, request, meta, last_synced_at, created_at, updated_at) VALUES ({id}, {order_id}, {store_id}, {plugin_key}, {service_code}, {tracking}, {url}, {reference}, {status}, {fee}, {cod_amount}, {currency}, {weight}, {request_json}, {meta}, (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))"
        )
        .insert()
        .await?;
        let first = TrackingEvent {
            tracking_number: tracking.clone(),
            status: Some(result.status),
            provider_status: "created".into(),
            occurred_at: now,
            message: String::new(),
            cod_settled: false,
            cod_amount: None,
            fee: None,
        };
        record_event(tx, &id, plugin_key, &first, SOURCE_ADMIN, now).await?;
        let content = trans(
            locale,
            "admin.shipment.history_created",
            &[("carrier", &escape_html(plugin_key)), ("tracking", &escape_html(&tracking))],
        )
        .await;
        history(tx, order_id, &content, admin_id, order.status).await?;
        apply_to_order(tx, order_id, plugin_key, &tracking, result.status, "", admin_id, locale).await?;
        Ok(true)
    })
    .await?;
    if !saved {
        return Ok(None);
    }
    Ok(Some(find(&id).await?.ok_or_else(|| laravel::abort(500))?))
}

/// Keys of shipment meta the shop owns; a carrier cannot set them.
const RESERVED_META: [&str; 3] = ["last_event_at", "eta", "cod_settled_at"];
/// Most carrier meta entries kept.
const META_MAX_KEYS: usize = 20;
/// Longest carrier meta value kept, as JSON.
const META_MAX_VALUE: usize = 1000;

/// Carrier meta the shop keeps: non-empty values (S-Cart PHP `array_filter`), no reserved key, bounded in size.
fn carrier_meta(meta: &crate::shop_shipping::contract::Meta) -> BTreeMap<String, serde_json::Value> {
    meta.iter()
        .filter(|(k, v)| !is_falsy(v) && !RESERVED_META.contains(&k.as_str()) && k.len() <= 64)
        .filter(|(_, v)| v.to_string().len() <= META_MAX_VALUE)
        .take(META_MAX_KEYS)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Whether a carrier meta value is empty (S-Cart PHP `array_filter` drops it).
fn is_falsy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::Bool(b) => !b,
        serde_json::Value::String(s) => s.is_empty() || s == "0",
        serde_json::Value::Number(n) => n.as_f64() == Some(0.0),
        serde_json::Value::Array(a) => a.is_empty(),
        serde_json::Value::Object(o) => o.is_empty(),
    }
}

/// Cancels at the carrier a booking the shop could not save (logged when that fails too).
async fn cancel_orphan(entry: &ShippingProviderEntry, tracking: &str, store: &str) {
    let provider = Arc::clone(&entry.provider);
    let shipment = ShipmentRef {
        tracking_number: tracking.to_string(),
        store_id: store.to_string(),
        provider_reference: String::new(),
    };
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    let cancelled = guarded(limit, async move {
        match provider.cancellation() {
            Some(cancel) => cancel.cancel(&shipment).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await;
    if let Err(error) = cancelled {
        let code = log_text(&error.code);
        tracing::error!(provider = %entry.id, code = code.as_str(), "a booking the shop could not save is still open at the carrier");
    }
}

/// Cancels `shipment` once the carrier confirms.
///
/// # Errors
///
/// [`ShipmentError::NoProvider`] when the carrier cannot cancel; the carrier's refusal; failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn cancel(shipment: &Shipment, order_status: i32, admin_id: &str, locale: &str) -> Result<(), ShipmentError> {
    if order_locked(order_status) {
        return Err(ShipmentError::OrderLocked);
    }
    let store = StoreId::parse(&shipment.store_id).unwrap_or_else(|_| StoreId::root());
    let Some((entry, set)) = carrier(&store, &shipment.plugin_key).await? else {
        return Err(ShipmentError::NoProvider);
    };
    if !set.cancel || entry.provider.cancellation().is_none() {
        return Err(ShipmentError::NoProvider);
    }
    if !shipment.is_active() {
        return Ok(());
    }
    let provider = Arc::clone(&entry.provider);
    let reference = shipment.reference();
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    guarded(limit, async move {
        match provider.cancellation() {
            Some(cancel) => cancel.cancel(&reference).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await
    .map_err(ShipmentError::Carrier)?;
    let now = laravel::now().timestamp().as_second();
    // WHY: a cancel the carrier confirmed always applies, even after a tracking event stamped later than now.
    let at = now.max(shipment.last_event_at());
    let event = TrackingEvent {
        tracking_number: shipment.tracking_number.clone(),
        status: Some(ShipmentStatus::Cancelled),
        provider_status: "cancelled".into(),
        occurred_at: at,
        message: String::new(),
        cod_settled: false,
        cod_amount: None,
        fee: None,
    };
    if let Err(error) = super::events::apply_one(shipment, &event, SOURCE_ADMIN, admin_id, locale, now).await {
        tracing::error!(provider = %shipment.plugin_key, %error, "cancelled at the carrier but not recorded; sync the shipment");
        return Err(error.into());
    }
    Ok(())
}

/// The `kind` document of `shipment`, streamed from the carrier (never stored).
///
/// # Errors
///
/// [`ShipmentError::NoProvider`] when the carrier has no documents; the carrier's failure.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn document(shipment: &Shipment, kind: DocumentType) -> Result<ShippingDocument, ShipmentError> {
    let store = StoreId::parse(&shipment.store_id).unwrap_or_else(|_| StoreId::root());
    let Some((entry, set)) = carrier(&store, &shipment.plugin_key).await? else {
        return Err(ShipmentError::NoProvider);
    };
    if !set.documents || entry.provider.documents().is_none() {
        return Err(ShipmentError::NoProvider);
    }
    let provider = Arc::clone(&entry.provider);
    let reference = shipment.reference();
    let limit = laravel::config()
        .section::<crate::ShopConfig>()
        .shipping_booking_timeout_ms;
    guarded(limit, async move {
        match provider.documents() {
            Some(documents) => documents.document(&reference, kind).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await
    .map_err(ShipmentError::Carrier)
}

/// Records tracking written by hand (carrier `manual`) through `source` (blank for the screens): it counts as the active shipment and
/// blocks booking. Refused for a closed order, an order shipping with a carrier, or a number already used by another order — as they
/// are while the order is held. The number the order has already changes nothing unless it comes with another address.
///
/// # Errors
///
/// [`ShipmentError`] for those refusals; database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn record_manual(
    order: &OrderFacts,
    tracking: &str,
    url: &str,
    admin_id: &str,
    source: &str,
) -> Result<(), ShipmentError> {
    let url = safe_tracking_url(url);
    let content = through(format!("Tracking: {}", escape_html(tracking)), source, "");
    let saved = db::transaction(async |tx| write_manual(tx, order, tracking, &url, admin_id, &content).await).await;
    match saved {
        Ok(outcome) => outcome,
        // WHY: another order took the number between the look and the write.
        Err(error) if db::is_unique_violation(&error) => Err(tracking_taken()),
        Err(error) => Err(error.into()),
    }
}

/// The refusal of a number another order has.
fn tracking_taken() -> ShipmentError {
    ShipmentError::Carrier(ProviderError::new("tracking_taken", ""))
}

/// [`record_manual`] inside its transaction.
async fn write_manual(
    tx: &mut Transaction<'_>,
    order: &OrderFacts,
    tracking: &str,
    url: &str,
    admin_id: &str,
    content: &str,
) -> laravel::Result<Result<(), ShipmentError>> {
    let (order_id, store_id, currency) = (order.id.as_str(), order.store_id.as_str(), order.currency.as_str());
    let status: Option<i32> = db::query!(
        tx,
        "SELECT status::int4 FROM gp247_shop_order WHERE id = {order_id} FOR UPDATE"
    )
    .scalar()
    .await?;
    let Some(status) = status else {
        return Ok(Err(ShipmentError::NotFound));
    };
    if order_locked(status) {
        return Ok(Err(ShipmentError::OrderLocked));
    }
    let current = active(order_id).await?;
    if current.as_ref().is_some_and(|shipment| shipment.plugin_key != MANUAL) {
        return Ok(Err(ShipmentError::ActiveExists));
    }
    if by_tracking(MANUAL, tracking)
        .await?
        .is_some_and(|other| other.order_id != order.id)
    {
        return Ok(Err(tracking_taken()));
    }
    if let Some(current) = current {
        if current.tracking_number == tracking && (url.is_empty() || current.tracking_url == url) {
            return Ok(Ok(()));
        }
        let id = current.id.as_str();
        db::query!(
            tx,
            "UPDATE gp247_shop_shipment SET tracking_number = {tracking}, tracking_url = {url}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {id}"
        )
        .update()
        .await?;
    } else {
        let id = laravel::str::uuid7().to_string();
        db::query!(
            tx,
            "INSERT INTO gp247_shop_shipment (id, order_id, store_id, plugin_key, status, currency, tracking_number, tracking_url, created_at, updated_at) VALUES ({id}, {order_id}, {store_id}, 'manual', 'pending', {currency}, {tracking}, {url}, (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))"
        )
        .insert()
        .await?;
    }
    history(tx, order_id, content, admin_id, status).await?;
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_carrier_meta_is_dropped_like_php() {
        use serde_json::json;
        assert!(is_falsy(&json!(0)) && is_falsy(&json!("0")) && is_falsy(&json!("")) && is_falsy(&json!([])));
        assert!(!is_falsy(&json!("x")) && !is_falsy(&json!(1)) && !is_falsy(&json!(true)));
        assert_eq!(
            ShipmentError::OrderLocked.message_key(),
            Some("admin.shipment.order_locked")
        );
        assert_eq!(ShipmentError::NotFound.message_key(), None);
    }
}
