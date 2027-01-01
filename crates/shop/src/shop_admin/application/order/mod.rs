//! Order services of the shop admin, shared by the admin screens, the checkout and the API
//! (ADR-shop-admin-order-service-layer decision 2): each operation is one database transaction that locks the order
//! row first; business refusals come back as an [`OrderRule`], never as a panic or a server error.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-adr ADR-shop-admin-order-service-layer

pub mod create;
pub mod edit;
pub mod effects;
pub mod events;
pub mod hooks;
pub mod ledger;
pub mod notes;
pub mod place;
pub mod placed;
pub mod purposes;
pub mod queries;
pub mod recompute;
pub mod record;
pub mod remove;
pub mod settings;
pub mod status;
pub mod status_catalog;
pub mod write;

use crate::shop_admin::domain::order::OrderRule;

/// Outcome of an order operation: its result, or the business rule that refused it (nothing was written).
pub type OrderOutcome<T> = Result<T, OrderRule>;

/// Turns the error of a transaction back into its business refusal, when it was one.
///
/// # Errors
///
/// `error` itself when it is not an [`OrderRule`].
pub fn refusal<T>(error: laravel::Error) -> laravel::Result<OrderOutcome<T>> {
    match error.downcast_ref::<OrderRule>() {
        Some(rule) => Ok(Err(rule.clone())),
        None => Err(error),
    }
}
