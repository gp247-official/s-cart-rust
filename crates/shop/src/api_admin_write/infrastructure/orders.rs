//! `/api/v2/core/order/{id}/…`: where an order stands, how it is sent, and notes about it — with the consequences the same change has on
//! the order screen.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-order-status
// @aidlc-story US-api-admin-write-order-shipping
// @aidlc-story US-api-admin-write-order-note

use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::api_sync::infrastructure::writing::{Key, only, sent, write_once};
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::detail;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Map, Value};

use super::fields::{Writer, text, whole, wrong};
use crate::compat_foundation::infrastructure::api::Orders;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::order::notes::add_note;
use crate::shop_admin::application::order::status::{change_shipping_status, change_status};
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_shipping::application::shipments::{self, ShipmentError, record_manual};

/// Table of the orders.
const TABLE: &str = "gp247_shop_order";
/// Longest tracking number, address and note.
const TRACKING_MAX: usize = 100;
const ADDRESS_MAX: usize = 500;
const NOTE_MAX: usize = 1000;

/// The refusal of `rule` about field `name`.
fn refused(name: &str, rule: &OrderRule) -> laravel::Error {
    match rule {
        OrderRule::UnknownStatus => wrong(name, "This is not one of the statuses of the site."),
        OrderRule::ReopenBlockedStock => {
            ApiFailure::new(409, rule.key(), "Not enough stock to take the order up again").into_error()
        }
        rule => ApiFailure::new(409, rule.key(), "The order cannot be changed this way").into_error(),
    }
}

/// `POST /order/{id}/status`. The status it has already changes nothing.
///
/// # Errors
///
/// `404`, field errors, `409` when the stock is not enough to take a canceled order up again, those of [`write_once`]; database
/// failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-status
pub async fn status(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Optional, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            only(&sent, &["status"])?;
            let status = whole(&sent, "status")?.ok_or_else(|| wrong("status", "This field is required."))?;
            if let Err(rule) = change_status(&context, &id, status, None).await? {
                return Err(refused("status", &rule));
            }
            detail::<Orders, true>(&request, &id).await
        })
    })
    .await
}

/// What is told about how an order is sent.
struct Sending {
    status: Option<i32>,
    tracking: Option<String>,
    address: String,
}

impl Sending {
    /// Reads `sent`.
    fn of(sent: &Map<String, Value>) -> laravel::Result<Self> {
        if sent.contains_key("payment_status") {
            return Err(wrong(
                "payment_status",
                "The payment status follows the payments of the order.",
            ));
        }
        only(sent, &["shipping_status", "tracking_number", "tracking_url"])?;
        let sending = Self {
            status: whole(sent, "shipping_status")?,
            tracking: text(sent, "tracking_number", TRACKING_MAX)?,
            address: text(sent, "tracking_url", ADDRESS_MAX)?.unwrap_or_default(),
        };
        let lower = sending.address.to_ascii_lowercase();
        if !sending.address.is_empty() && !lower.starts_with("https://") && !lower.starts_with("http://") {
            return Err(wrong("tracking_url", "This must be an http or https address."));
        }
        if sending.tracking.is_none() && !sending.address.is_empty() {
            return Err(wrong("tracking_number", "An address needs the tracking number."));
        }
        if sending.status.is_none() && sending.tracking.is_none() {
            return Err(wrong(
                "shipping_status",
                "Send shipping_status, tracking_number or both.",
            ));
        }
        Ok(sending)
    }

    /// Writes it on order `id`.
    async fn write(&self, context: &WriteContext, id: &str, admin: &str) -> laravel::Result<()> {
        if let Some(status) = self.status
            && let Err(rule) = change_shipping_status(context, id, status).await?
        {
            return Err(refused("shipping_status", &rule));
        }
        let Some(tracking) = &self.tracking else {
            return Ok(());
        };
        let order = shipments::order(id, Some(&context.store))
            .await?
            .ok_or_else(|| ApiFailure::NOT_FOUND.into_error())?;
        record_manual(&order, tracking, &self.address, admin, context.source)
            .await
            .map_err(not_sent)
    }
}

/// Why a tracking number is not taken.
fn not_sent(error: ShipmentError) -> laravel::Error {
    let (code, message) = match error {
        ShipmentError::Framework(error) => return error,
        ShipmentError::NotFound => return ApiFailure::NOT_FOUND.into_error(),
        ShipmentError::OrderLocked => ("admin.shipment.order_locked", "The order is closed"),
        ShipmentError::ActiveExists => (
            "admin.shipment.active_exists",
            "The order is sent with a carrier already",
        ),
        ShipmentError::NoProvider | ShipmentError::Carrier(_) => {
            ("tracking_taken", "Another order has this tracking number")
        }
    };
    ApiFailure::new(409, code, message).into_error()
}

/// `POST /order/{id}/shipping`: the shipping status, the tracking number, or both — all of it or nothing.
///
/// # Errors
///
/// `404`, field errors (`payment_status` is always one), `409` for a closed order, one a carrier took or a number of another order,
/// those of [`write_once`]; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-shipping
pub async fn shipping(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Optional, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            Sending::of(&sent)?.write(&context, &id, &writer.user.id).await?;
            detail::<Orders, true>(&request, &id).await
        })
    })
    .await
}

/// `POST /order/{id}/notes`: a line in the history of the order.
///
/// # Errors
///
/// `404`, field errors, those of [`write_once`]; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-note
pub async fn note(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Optional, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            only(&sent, &["content"])?;
            let content =
                text(&sent, "content", NOTE_MAX)?.ok_or_else(|| wrong("content", "This field is required."))?;
            add_note(&context, &id, &content).await?;
            detail::<Orders, true>(&request, &id).await
        })
    })
    .await
}
