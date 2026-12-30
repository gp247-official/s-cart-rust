//! The Shipping panel of an order (`shop::shipping/OrderShipment`, S-Cart PHP `OrderShipmentPanel`): the shipments
//! with their timeline, the booking form prefilled from the order, and the cancel / label / sync actions the carrier
//! supports. Until the order detail screen exists, the panel has a page of its own at `order/shipment/{id}`; the
//! order screen embeds the same component later. Behind the admin fence (path `order/shipment/*`), scoped to the
//! administrator's store.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-story US-shop-shipping-cod
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use laravel::auth::Auth;
use laravel::http::StatusCode;
use laravel::inertia::{self, Page, props};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::shop_shipping::application::events::sync;
use crate::shop_shipping::application::shipments::{
    self, BookingInput, OrderFacts, Shipment, ShipmentError, bookable, defaults, document, form_fields, of_order,
    order, timeline,
};
use crate::shop_shipping::contract::{DocumentType, ShipmentField};
use crate::shop_shipping::domain::status::order_locked;
use crate::shop_shipping::domain::tracking::cut_chars;

/// Admin path patterns of the panel (under `order/`, so order permissions written for S-Cart PHP apply).
pub const ADMIN_PATHS: [&str; 1] = ["order/shipment/*"];

/// A carrier the form offers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CarrierChoice {
    id: String,
    capabilities: crate::shop_shipping::application::providers::CapabilitySet,
    fields: Vec<ShipmentField>,
}

/// A shipment with its timeline.
#[derive(Debug, Serialize)]
struct ShipmentView {
    #[serde(flatten)]
    shipment: Shipment,
    timeline: Vec<shipments::TimelineEntry>,
}

/// The order of the path, in the administrator's store (another store's order is `404`).
async fn scoped_order(id: &str, store: &AdminStore) -> laravel::Result<OrderFacts> {
    order(id, None)
        .await?
        .filter(|o| store.may_touch(&o.store_id))
        .ok_or_else(|| laravel::abort(404))
}

/// Media types of carrier documents the browser receives as they are; anything else is a download of bytes.
const DOCUMENT_TYPES: [&str; 6] = [
    "application/pdf",
    "image/png",
    "image/jpeg",
    "image/gif",
    "text/plain",
    "application/zpl",
];

/// Largest carrier document streamed to the browser.
const DOCUMENT_MAX_BYTES: usize = 10 * 1024 * 1024;

/// A shipment of the order of the path.
async fn scoped_shipment(order: &OrderFacts, shipment_id: &str) -> laravel::Result<Shipment> {
    shipments::find(shipment_id)
        .await?
        .filter(|s| s.order_id == order.id)
        .ok_or_else(|| laravel::abort(404))
}

/// Id of the administrator, `0` when unknown.
async fn admin_id(auth: &Auth<AdminUser>) -> laravel::Result<String> {
    let user: Option<AdminUser> = auth.user().await?;
    Ok(user.map_or_else(|| "0".to_string(), |u| u.id))
}

/// `GET order/shipment/{id}` — the panel.
///
/// # Errors
///
/// `404` for an order of another store; database or container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn show(Params(id): Params<String>, store: AdminStore) -> laravel::Result<Page> {
    Ok(inertia::render(
        "shop::shipping/OrderShipment",
        panel(&id, &store).await?,
    ))
}

/// Props of the shipping panel of order `id` (`order`, `shipments`, `carriers`, `defaults`), for this page and for the
/// order detail screen that embeds the panel (B8b).
///
/// # Errors
///
/// `404` for an order of another store; database or container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn panel(id: &str, store: &AdminStore) -> laravel::Result<inertia::Props> {
    let order = scoped_order(id, store).await?;
    let locale = current_locale();
    let order_store =
        gp247_core::kernel::store_id::StoreId::parse(&order.store_id).unwrap_or_else(|_| store.store().clone());
    let mut carriers = Vec::new();
    for (entry, set) in bookable(&order_store).await? {
        let fields = if set.shipments {
            form_fields(&entry, &order_store).await
        } else {
            Vec::new()
        };
        carriers.push(CarrierChoice {
            id: entry.id,
            capabilities: set,
            fields,
        });
    }
    let mut views = Vec::new();
    for shipment in of_order(&order.id).await? {
        let timeline = timeline(&shipment.id).await?;
        views.push(ShipmentView { shipment, timeline });
    }
    let form = defaults(&order, locale.as_str()).await?;
    Ok(props! {
        "order" => serde_json::json!({
            "id": order.id,
            "currency": order.currency,
            "shippingStatus": order.shipping_status,
            "locked": order_locked(order.status),
        }),
        "shipments" => views,
        "carriers" => carriers,
        "defaults" => form,
    })
}

/// Posted booking form.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[laravel::input]
#[validate(authenticated)]
pub struct BookingForm {
    #[validate(required, max_length(100))]
    plugin_key: String,
    // WHY: the panel posts every box; an empty one arrives blank, which the framework reads as null.
    #[serde(default)]
    #[validate(max_length(100))]
    service_code: Option<String>,
    #[validate(required, max_length(200))]
    name: String,
    #[validate(required, max_length(30))]
    phone: String,
    #[validate(required, max_length(100))]
    province: String,
    #[serde(default)]
    #[validate(max_length(100))]
    district: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    ward: Option<String>,
    #[validate(required, max_length(255))]
    address: String,
    #[serde(default)]
    #[validate(max_length(255))]
    address2: Option<String>,
    #[validate(required, min_value(1), max_value(1_000_000))]
    weight_grams: u32,
    #[serde(default)]
    #[validate(min_value(0), max_value(1000))]
    length_cm: u32,
    #[serde(default)]
    #[validate(min_value(0), max_value(1000))]
    width_cm: u32,
    #[serde(default)]
    #[validate(min_value(0), max_value(1000))]
    height_cm: u32,
    #[validate(required, min_value(0), max_value(9_999_999_999_999))]
    declared_value: Decimal,
    #[validate(required, min_value(0), max_value(9_999_999_999_999))]
    cod_amount: Decimal,
    #[serde(default)]
    #[validate(max_length(500))]
    note: Option<String>,
    #[serde(default)]
    #[validate(max_items(30), each(max_length(255)))]
    extra: BTreeMap<String, Option<String>>,
}

/// The message of a refused operation (a carrier text is shown cleaned and short).
async fn refusal(error: ShipmentError) -> laravel::Result<String> {
    let labels = translator().await?;
    match error {
        ShipmentError::NotFound => Err(laravel::abort(404)),
        ShipmentError::Framework(error) => Err(error),
        ShipmentError::Carrier(e) => {
            let text: String = e.message.chars().filter(|c| !c.is_control()).collect();
            let text = if text.trim().is_empty() { e.code } else { text };
            Ok(labels.get("admin.shipment.carrier_refused", &[("reason", &cut_chars(&text, 300))]))
        }
        other => Ok(labels.get(other.message_key().unwrap_or("admin.shipment.failed"), &[])),
    }
}

/// `POST order/shipment/{id}/create` — books a shipment.
///
/// # Errors
///
/// Field errors; `404` for another store's order; failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn create(
    Params(id): Params<String>,
    store: AdminStore,
    auth: Auth<AdminUser>,
    Valid(form): Valid<BookingForm>,
) -> laravel::Result<Redirect> {
    let order = scoped_order(&id, &store).await?;
    let (declared_value, cod_amount) = (form.declared_value, form.cod_amount);
    let input = BookingInput {
        plugin_key: form.plugin_key,
        service_code: form.service_code.unwrap_or_default(),
        name: form.name,
        phone: form.phone,
        province: form.province,
        district: form.district.unwrap_or_default(),
        ward: form.ward.unwrap_or_default(),
        address: form.address,
        address2: form.address2.unwrap_or_default(),
        weight_grams: form.weight_grams,
        length_cm: form.length_cm,
        width_cm: form.width_cm,
        height_cm: form.height_cm,
        declared_value,
        cod_amount,
        note: form.note.unwrap_or_default(),
        extra: form
            .extra
            .into_iter()
            .map(|(k, v)| (k, v.unwrap_or_default()))
            .collect(),
    };
    let by = admin_id(&auth).await?;
    let labels = translator().await?;
    match shipments::create(&order, &input, &by, current_locale().as_str()).await {
        Ok(_) => inertia::flash(STATUS_FLASH, labels.get("admin.shipment.created", &[]))?,
        Err(error) => {
            let mut errors = InvalidInput::new();
            errors.add("plugin_key", refusal(error).await?);
            return Err(errors.into());
        }
    }
    Ok(Redirect::back())
}

/// Posted shipment action.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[laravel::input]
#[validate(authenticated)]
pub struct ShipmentAction {
    #[validate(required, max_length(36))]
    shipment: String,
}

/// `POST order/shipment/{id}/cancel` — cancels at the carrier.
///
/// # Errors
///
/// `404` for another store's order or shipment; a refusal as a field error; failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn cancel(
    Params(id): Params<String>,
    store: AdminStore,
    auth: Auth<AdminUser>,
    Valid(action): Valid<ShipmentAction>,
) -> laravel::Result<Redirect> {
    let order = scoped_order(&id, &store).await?;
    let shipment = scoped_shipment(&order, &action.shipment).await?;
    let by = admin_id(&auth).await?;
    match shipments::cancel(&shipment, order.status, &by, current_locale().as_str()).await {
        Ok(()) => inertia::flash(STATUS_FLASH, translator().await?.get("admin.shipment.cancelled", &[]))?,
        Err(error) => {
            let mut errors = InvalidInput::new();
            errors.add("shipment", refusal(error).await?);
            return Err(errors.into());
        }
    }
    Ok(Redirect::back())
}

/// `POST order/shipment/{id}/sync` — asks the carrier for news.
///
/// # Errors
///
/// As [`cancel`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn refresh(
    Params(id): Params<String>,
    store: AdminStore,
    Valid(action): Valid<ShipmentAction>,
) -> laravel::Result<Redirect> {
    let order = scoped_order(&id, &store).await?;
    let shipment = scoped_shipment(&order, &action.shipment).await?;
    match sync(&shipment, current_locale().as_str()).await {
        Ok(_) => inertia::flash(STATUS_FLASH, translator().await?.get("admin.shipment.synced", &[]))?,
        Err(error) => {
            let mut errors = InvalidInput::new();
            errors.add("shipment", refusal(error).await?);
            return Err(errors.into());
        }
    }
    Ok(Redirect::back())
}

/// Query of a document download.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[laravel::query]
pub struct DocumentQuery {
    shipment: String,
}

/// `GET order/shipment/{id}/document/{type}` — streams the carrier's document (the carrier token never reaches the
/// browser; nothing is stored).
///
/// # Errors
///
/// `404` for an unknown type, order or shipment; failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub async fn download(
    Params((id, kind)): Params<(String, String)>,
    store: AdminStore,
    Query(query): Query<DocumentQuery>,
) -> laravel::Result<Response> {
    let Some(kind) = DocumentType::parse(&kind) else {
        return Err(laravel::abort(404));
    };
    let order = scoped_order(&id, &store).await?;
    let shipment = scoped_shipment(&order, &query.shipment).await?;
    match document(&shipment, kind).await {
        Ok(doc) if doc.content.len() > DOCUMENT_MAX_BYTES => Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            translator().await?.get("admin.shipment.failed", &[]),
        )
            .into_response()),
        Ok(doc) => {
            let filename: String = doc
                .filename
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
                .take(100)
                .collect();
            let filename = if filename.is_empty() {
                "label.pdf".to_string()
            } else {
                filename
            };
            let wanted = doc.mime.trim().to_ascii_lowercase();
            let mime = DOCUMENT_TYPES
                .into_iter()
                .find(|t| *t == wanted)
                .unwrap_or("application/octet-stream");
            Ok((StatusCode::OK, doc.content)
                .into_response()
                .with_header("content-type", mime)
                .with_header("content-disposition", format!("attachment; filename=\"{filename}\""))
                .with_header("x-content-type-options", "nosniff")
                .with_header("content-security-policy", "sandbox")
                .with_header("cache-control", "no-store"))
        }
        Err(error) => {
            let message = refusal(error).await?;
            Ok((StatusCode::UNPROCESSABLE_ENTITY, message).into_response())
        }
    }
}
