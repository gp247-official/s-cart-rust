//! The one place that inserts an order, whoever makes it — an administrator or a shopper
//! (ADR-storefront-place-order-web decision 1). Inside the caller's transaction, in one fixed order of locks: the
//! customer, the order (its one-time token is unique, so the same form never makes two), the lines, the money computed
//! by the shared rules, the "New order" history line, and last the stock of everything the order needs — the rows other
//! orders wait for, so they are held for as short a time as possible.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-SADM-order-stock-parity
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-adr ADR-shop-admin-order-service-layer
// @aidlc-adr ADR-storefront-place-order-web

use std::collections::BTreeMap;

use gp247_core::kernel::{StoreId, UlidIdGenerator};
use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;

use super::events::OrderCreated;
use super::recompute::recompute;
use super::record::{LockedOrder, append_history_of, keep_order_status, lock_order};
use crate::compat_foundation::application::stock::{ShortLine, take_stock_of};
use crate::compat_foundation::domain::stock_policy::SaleSettings;
use crate::shop_address::domain::resolution::META_COLUMN as ADDRESS_META;
use crate::shop_admin::domain::order::OrderRule;
use crate::shop_admin::domain::order::history::NEW_ORDER;
use crate::shop_admin::domain::order::lines::OrderLine;
use crate::shop_admin::domain::order::status::CANCELED;

/// Prefix of order ids (S-Cart PHP `OD-`).
pub const ORDER_PREFIX: &str = "OD";

/// Where a shopper ordered.
///
/// AI-DLC: unit shop-admin · story US-api-commerce-place-order
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Channel {
    /// The pages of the site.
    #[default]
    Web,
    /// An application, through the REST API.
    Api,
}

impl Channel {
    /// `channel` of the order.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Api => "api",
        }
    }

    /// `checkout_token` of the order that the one-time `token` makes.
    pub fn token(self, token: &str) -> String {
        format!("{}:{token}", self.as_str())
    }
}

/// What an order placed on the storefront keeps about the request and the chosen rate.
///
/// AI-DLC: unit shop-admin · story US-LW-006
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebFacts {
    /// Where it was placed.
    pub channel: Channel,
    /// Host the order was placed on.
    pub domain: Option<String>,
    /// Address of the shopper.
    pub ip: Option<String>,
    /// Browser.
    pub user_agent: Option<String>,
    /// `desktop`, `mobile` or `tablet`.
    pub device_type: Option<String>,
    /// Service of the chosen carrier.
    pub shipping_service: Option<String>,
    /// The chosen rate, as JSON.
    pub shipping_rate: Option<String>,
}

/// Who makes the order.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Copy)]
pub enum Origin<'a> {
    /// An administrator, by id (`0` when unknown).
    Admin(&'a str),
    /// A shopper on the storefront.
    Web(&'a WebFacts),
}

impl Origin<'_> {
    /// `channel` of the order.
    fn channel(&self) -> &'static str {
        match self {
            Self::Admin(_) => "admin",
            Self::Web(web) => web.channel.as_str(),
        }
    }
}

/// An order ready to be written: everything checked, every figure made by the server.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
#[derive(Debug, Clone, Copy)]
pub struct OrderDraft<'a> {
    /// Who makes it.
    pub origin: Origin<'a>,
    /// Store.
    pub store: &'a StoreId,
    /// Customer (`None`: a guest).
    pub customer: Option<&'a str>,
    /// Name, contact and address columns.
    pub header: &'a BTreeMap<String, Option<String>>,
    /// Comment.
    pub comment: Option<&'a str>,
    /// Order status.
    pub status: i32,
    /// Currency code.
    pub currency: &'a str,
    /// Exchange rate of the currency.
    pub exchange_rate: &'a Decimal,
    /// Payment method key.
    pub payment_method: Option<&'a str>,
    /// Shipping method key.
    pub shipping_method: Option<&'a str>,
    /// Shipping fee.
    pub shipping: &'a Decimal,
    /// Discount.
    pub discount: &'a Decimal,
    /// Lines.
    pub lines: &'a [OrderLine],
    /// Decimals of the amounts.
    pub places: u32,
    /// One-time token of the form.
    pub token: Option<&'a str>,
    /// Stock rules of the store.
    pub sale: &'a SaleSettings,
}

/// What [`write_order`] did.
///
/// AI-DLC: unit shop-admin · story US-LW-checkout-idempotency
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// The new order, locked, with its money computed.
    New(Box<LockedOrder>),
    /// The token already made this order: nothing was written.
    Replayed(String),
}

/// Why an order was not written; the error of the caller's transaction, which rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteRefusal {
    /// The line at this place is short of stock.
    #[error("line {0} is out of stock")]
    OutOfStock(usize),
    /// The customer was deleted, or locked, while the order was being written.
    #[error("the customer can no longer order")]
    CustomerGone,
}

/// Writes `draft` inside the caller's transaction, taking its stock last.
///
/// # Errors
///
/// Database failures; [`WriteRefusal`] or [`OrderRule`] as the error, so the caller's transaction rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn write_order(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>) -> laravel::Result<Written> {
    let written = write_order_without_stock(tx, draft).await?;
    if matches!(written, Written::New(_)) {
        take_order_stock(draft).await?;
    }
    Ok(written)
}

/// Writes `draft` inside the caller's transaction but leaves its stock to [`take_order_stock`], which the caller runs as
/// the last write before the commit: the row of a product many shoppers buy is then held only for that update and the
/// commit, not for the money, the history and whatever the caller writes after the order.
///
/// # Errors
///
/// Database failures; [`WriteRefusal`] or [`OrderRule`] as the error, so the caller's transaction rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-003
pub async fn write_order_without_stock(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>) -> laravel::Result<Written> {
    if !keep_order_status(tx, draft.status).await? {
        return Err(laravel::Error::from(OrderRule::UnknownStatus));
    }
    if let Some(customer) = draft.customer {
        keep_customer(tx, draft, customer).await?;
    }
    let id = UlidIdGenerator
        .next(ORDER_PREFIX)
        .map_err(|e| laravel::Error::msg(e.to_string()))?
        .as_str()
        .to_string();
    if let Some(first) = insert_header(tx, draft, &id).await? {
        return Ok(Written::Replayed(first));
    }
    insert_lines(tx, draft, &id).await?;
    let order = locked(tx, draft, &id).await?;
    recompute(tx, &order).await?;
    let author = match draft.origin {
        Origin::Admin(admin) => (admin, "0"),
        Origin::Web(_) => ("0", draft.customer.unwrap_or("0")),
    };
    append_history_of(tx, &id, NEW_ORDER, author, draft.status).await?;
    OrderCreated {
        id: id.clone(),
        from_storefront: matches!(draft.origin, Origin::Web(_)),
    }
    .dispatch()
    .await?;
    Ok(Written::New(Box::new(locked(tx, draft, &id).await?)))
}

/// Takes the stock of every line of `draft` (nothing for a canceled order), in the transaction of the caller, after
/// [`write_order_without_stock`] wrote it.
///
/// # Errors
///
/// Database failures; [`WriteRefusal::OutOfStock`] as the error, so the caller's transaction rolls back.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-stock-parity
pub async fn take_order_stock(draft: &OrderDraft<'_>) -> laravel::Result<()> {
    if draft.status == CANCELED {
        return Ok(());
    }
    let goods: Vec<(String, Decimal)> = draft
        .lines
        .iter()
        .map(|line| (line.product_id.clone(), line.qty.clone()))
        .collect();
    let taken = take_stock_of(&goods, draft.sale).await?;
    if let Err(ShortLine(index)) = taken {
        return Err(laravel::Error::from(WriteRefusal::OutOfStock(index)));
    }
    Ok(())
}

/// The order just written, with its money.
async fn locked(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>, id: &str) -> laravel::Result<LockedOrder> {
    lock_order(tx, draft.store, id)
        .await?
        .ok_or_else(|| laravel::Error::msg("the order just written is not there"))
}

/// Holds the customer's row until the order is written: an order has no foreign key to its customer, and only a customer
/// without orders can be deleted. An administrator orders for customers of the store; a shopper may order in any store of
/// the site, but not once their account is locked.
async fn keep_customer(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>, customer: &str) -> laravel::Result<()> {
    let store = draft.store.as_str();
    let by_admin = matches!(draft.origin, Origin::Admin(_));
    let kept = db::query!(
        tx,
        "SELECT 1 FROM gp247_shop_customer
         WHERE id = {customer}::text AND (CASE WHEN {by_admin} THEN COALESCE(store_id, '1') = {store} ELSE status = 1 END)
         FOR KEY SHARE"
    )
    .scalar::<i32>()
    .await?;
    if kept.is_none() {
        return Err(laravel::Error::from(WriteRefusal::CustomerGone));
    }
    Ok(())
}

/// Inserts the order row; the id of the order the token already made, when it did.
async fn insert_header(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>, id: &str) -> laravel::Result<Option<String>> {
    let get = |key: &str| draft.header.get(key).cloned().flatten();
    let facts = match draft.origin {
        Origin::Admin(_) => WebFacts::default(),
        Origin::Web(facts) => facts.clone(),
    };
    let channel = draft.origin.channel();
    let token = draft.token.map(|token| format!("{channel}:{token}"));
    let (customer, store_id, canceled) = (
        draft.customer.unwrap_or("0"),
        draft.store.as_str(),
        draft.status == CANCELED,
    );
    let (currency, rate, status, comment) = (draft.currency, draft.exchange_rate, draft.status, draft.comment);
    let (payment, shipping_method, shipping, discount) = (
        draft.payment_method,
        draft.shipping_method,
        draft.shipping,
        draft.discount,
    );
    let (first, last, email, phone, company) = (
        get("first_name").unwrap_or_default(),
        get("last_name"),
        get("email"),
        get("phone"),
        get("company"),
    );
    let (first_kana, last_kana) = (get("first_name_kana"), get("last_name_kana"));
    let (city, district, ward) = (get("city"), get("district"), get("ward"));
    let (a1, a2, a3) = (get("address1"), get("address2"), get("address3"));
    let (country, postcode, meta) = (get("country"), get("postcode"), get(ADDRESS_META));
    let inserted = db::query!(
        tx,
        "INSERT INTO gp247_shop_order (id, customer_id, currency, exchange_rate, first_name, last_name, first_name_kana,
             last_name_kana, email, phone, company, city, district, ward, address1, address2, address3, country, postcode,
             address_meta, comment, payment_method, shipping_method, status, payment_status, shipping_status, shipping,
             discount, other_fee, subtotal, tax, total, received, balance, store_id, channel, checkout_token, domain, ip,
             user_agent, device_type, shipping_service, shipping_rate, stock_returned_at, created_at, updated_at)
         VALUES ({id}, {customer}, {currency}, {rate}, {first}, {last}, {first_kana}, {last_kana}, {email}, {phone},
             {company}, {city}, {district}, {ward}, {a1}, {a2}, {a3}, {country}, {postcode}, {meta}, {comment}, {payment},
             {shipping_method}, {status}, 1, 1, {shipping}, {discount}, 0, 0, 0, 0, 0, 0, {store_id}, {channel}, {token},
             {facts.domain}, {facts.ip}, {facts.user_agent}, {facts.device_type}, {facts.shipping_service},
             {facts.shipping_rate}, CASE WHEN {canceled} THEN (now() AT TIME ZONE 'UTC')::timestamp(0) END,
             (now() AT TIME ZONE 'UTC')::timestamp(0), (now() AT TIME ZONE 'UTC')::timestamp(0))
         ON CONFLICT (checkout_token) DO NOTHING RETURNING id"
    )
    .scalar::<String>()
    .await?;
    if inserted.is_some() {
        return Ok(None);
    }
    db::query!(
        tx,
        "SELECT id FROM gp247_shop_order WHERE checkout_token = {token} AND store_id = {store_id}"
    )
    .scalar::<String>()
    .await?
    .ok_or_else(|| laravel::abort(409))
    .map(Some)
}

/// Inserts the lines.
async fn insert_lines(tx: &mut Transaction<'_>, draft: &OrderDraft<'_>, id: &str) -> laravel::Result<()> {
    let (store_id, currency, rate) = (draft.store.as_str(), draft.currency, draft.exchange_rate);
    for line in draft.lines {
        let line_id = laravel::str::uuid7().to_string();
        let amount = line.subtotal(draft.places);
        let (product, name, sku, attribute) = (&line.product_id, &line.name, &line.sku, &line.attribute);
        let (qty, price, rate_pct) = (&line.qty, &line.price, &line.tax_rate);
        db::query!(
            tx,
            "INSERT INTO gp247_shop_order_detail (id, order_id, product_id, name, price, qty, store_id, total_price, discount,
                 tax, tax_rate, sku, currency, exchange_rate, attribute, created_at, updated_at)
             VALUES ({line_id}, {id}, {product}, {name}, {price}, {qty}, {store_id}, {amount}, 0, 0, {rate_pct}, {sku},
                 {currency}, {rate}, {attribute}, (now() AT TIME ZONE 'UTC')::timestamp(0),
                 (now() AT TIME ZONE 'UTC')::timestamp(0))"
        )
        .insert()
        .await?;
    }
    Ok(())
}
