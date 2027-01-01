//! An order as the application that placed it reads it: where it stands and what was paid, never who ordered or where it goes.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-commerce-payment-status
// @aidlc-story US-api-commerce-cancel-unpaid-order

use gp247_core::compat_foundation::application::api::reading::json_number;
use gp247_core::kernel::StoreId;
use laravel::db;
use laravel::numeric::Decimal;
use serde_json::{Value, json};

use crate::shop_admin::application::order::purposes::{ORDER_CHECKOUT, SUBJECT_ORDER};
use crate::shop_admin::application::order::write::Channel;
use crate::shop_admin::domain::order::status::payment;

/// What is told of an order.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
#[derive(Debug, Clone, db::FromRow)]
pub struct ApiOrder {
    /// Id.
    pub id: String,
    /// Store.
    pub store_id: String,
    status: i32,
    payment_status: i32,
    total: Decimal,
    received: Decimal,
    balance: Decimal,
    currency: String,
}

impl ApiOrder {
    /// Order `id`, only when it is one of `customer` (`None`: whoever's).
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
    pub async fn find(id: &str, customer: Option<&str>) -> laravel::Result<Option<Self>> {
        let (any, customer) = (customer.is_none(), customer.unwrap_or_default());
        Ok(db::query!(
            "SELECT id, COALESCE(store_id, '1') AS store_id, status, payment_status, COALESCE(total, 0) AS total,
                    COALESCE(received, 0) AS received, COALESCE(balance, 0) AS balance, currency
             FROM gp247_shop_order WHERE id = {id} AND ({any} OR customer_id = {customer})"
        )
        .select_as::<Self>()
        .await?
        .into_iter()
        .next())
    }

    /// The order that one-time token `token` already made through the API, in any store.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-place-order
    pub async fn made_with(token: &str) -> laravel::Result<Option<Self>> {
        let stored = Channel::Api.token(token);
        let id = db::query!("SELECT id FROM gp247_shop_order WHERE checkout_token = {stored}")
            .scalar::<String>()
            .await?;
        match id {
            Some(id) => Self::find(&id, None).await,
            None => Ok(None),
        }
    }

    /// Store of the order.
    pub fn store(&self) -> StoreId {
        StoreId::parse(&self.store_id).unwrap_or_else(|_| StoreId::root())
    }

    /// Whether the order was to be paid at a gateway.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-hosted-payment
    pub async fn is_hosted(&self) -> laravel::Result<bool> {
        let id = self.id.as_str();
        Ok(db::query!(
            "SELECT EXISTS(SELECT 1 FROM gp247_payment_request
                           WHERE purpose = {ORDER_CHECKOUT} AND subject_type = {SUBJECT_ORDER} AND subject_id = {id})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or_default())
    }

    /// Where the money stands, as the shop recorded it.
    pub const fn payment(&self) -> &'static str {
        match self.payment_status {
            payment::PAID => "paid",
            payment::PARTIAL => "partially_paid",
            payment::REFUND => "refunded",
            _ => "unpaid",
        }
    }

    /// The order as JSON.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-payment-status
    pub fn told(&self) -> Value {
        json!({
            "id": self.id,
            "store_id": self.store_id,
            "status": self.status,
            "payment_status": self.payment_status,
            "total": json_number(&self.total),
            "received": json_number(&self.received),
            "balance": json_number(&self.balance),
            "currency": self.currency,
        })
    }
}
