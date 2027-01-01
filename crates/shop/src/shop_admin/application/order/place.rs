//! Placing an order of the storefront (ADR-storefront-place-order-web): what the shopper confirmed, already checked and
//! priced by the server, becomes an order in one transaction — the customer held, the order with its one-time token, the
//! lines, the money, the history, the payment request of a gateway, the row that follows its messages and, last, the
//! stock. The figures stored are compared with the ones the shopper confirmed before anything is kept. Reads neither session nor
//! request: the checkout pages and a later API call it alike.
// @aidlc-unit storefront
// @aidlc-story US-LW-006
// @aidlc-story US-LW-checkout-idempotency
// @aidlc-story US-LW-checkout-total-freshness
// @aidlc-story US-LW-web-order-unpaid-gateway
// @aidlc-adr ADR-storefront-place-order-web
// @aidlc-adr ADR-storefront-checkout-payment-methods

use std::collections::BTreeMap;

use gp247_core::kernel::{Currency, Locale, StoreId};
use laravel::db::{self, AfterCommitError};
use laravel::numeric::Decimal;

use super::placed::{self, Departure};
use super::purposes::{ORDER_CHECKOUT, SUBJECT_ORDER};
use super::write::{
    Channel, OrderDraft, Origin, WebFacts, WriteRefusal, Written, take_order_stock, write_order_without_stock,
};
use crate::compat_foundation::domain::stock_policy::SaleSettings;
use crate::payment_request::application::service::{PaymentContext, create};
use crate::payment_request::domain::rules::{PARTY_MAX, RequestDraft};
use crate::shop_admin::domain::order::lines::OrderLine;
use crate::shop_admin::domain::order::money::places_of;
use crate::shop_admin::domain::order::status::NEW;
use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::storefront::domain::quote::Quote;

/// Tries of the whole transaction when the database cancels it for a deadlock.
const ATTEMPTS: u32 = 3;

/// The way the order is paid.
///
/// AI-DLC: unit storefront · story US-LW-checkout-payment-note
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenPayment {
    /// Gateway key.
    pub key: String,
    /// The order is complete once placed.
    pub offline: bool,
}

/// An order a shopper confirmed. There is no field for a price sent by a browser: the lines and the quote come from the
/// catalog.
///
/// AI-DLC: unit storefront · story US-LW-006
#[derive(Debug, Clone)]
pub struct PlaceOrder<'a> {
    /// Store.
    pub store: &'a StoreId,
    /// Signed-in customer (`None`: a guest).
    pub customer: Option<&'a str>,
    /// Name, contact and address columns, checked.
    pub header: &'a BTreeMap<String, Option<String>>,
    /// Comment.
    pub comment: Option<&'a str>,
    /// Currency of the order.
    pub currency: &'a Currency,
    /// Lines, priced by `quote`.
    pub lines: &'a [OrderLine],
    /// The figures confirmed.
    pub quote: &'a Quote,
    /// Stock rules of the store.
    pub sale: &'a SaleSettings,
    /// How it is paid (`None` when the store asks for no method).
    pub payment: Option<&'a ChosenPayment>,
    /// The delivery chosen (`None` when nothing is delivered).
    pub shipping: Option<&'a RateSnapshot>,
    /// Facts of the request.
    pub web: WebFacts,
    /// One-time token of this checkout.
    pub token: &'a str,
    /// Language of the shopper.
    pub locale: &'a Locale,
}

/// The order placed.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    /// Order id.
    pub id: String,
    /// The token had already made it: nothing was written, taken or sent this time.
    pub replayed: bool,
    /// Payment request to send the shopper to a gateway with.
    pub request: Option<i64>,
}

/// Why nothing was placed.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceRefusal {
    /// The line at this place is short of stock.
    OutOfStock(usize),
    /// The customer was locked or deleted meanwhile.
    CustomerGone,
}

/// The order token `token` already made through `channel` in `store`, if any.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-idempotency
pub async fn order_of_token(channel: Channel, store: &StoreId, token: &str) -> laravel::Result<Option<String>> {
    let (stored, store) = (channel.token(token), store.as_str());
    db::query!("SELECT id FROM gp247_shop_order WHERE checkout_token = {stored} AND store_id = {store}")
        .scalar::<String>()
        .await
}

/// Places `input`.
///
/// # Errors
///
/// Outer: database failures, or an order whose stored total is not the confirmed one (nothing kept). Inner: the
/// [`PlaceRefusal`] (nothing kept).
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn place_order(input: &PlaceOrder<'_>) -> laravel::Result<Result<Placed, PlaceRefusal>> {
    let context = PaymentContext::load().await?;
    let mut web = input.web.clone();
    if let Some(rate) = input.shipping {
        web.shipping_service = Some(rate.service_code.clone()).filter(|code| !code.is_empty());
        web.shipping_rate = Some(rate.to_order_json());
    }
    let draft = OrderDraft {
        origin: Origin::Web(&web),
        store: input.store,
        customer: input.customer,
        header: input.header,
        comment: input.comment,
        status: NEW,
        currency: input.currency.code.as_str(),
        exchange_rate: input.currency.exchange_rate.value(),
        payment_method: input.payment.map(|payment| payment.key.as_str()),
        shipping_method: input.shipping.map(|rate| rate.plugin_key.as_str()),
        shipping: &input.quote.shipping,
        discount: &input.quote.discount,
        lines: input.lines,
        places: places_of(input.currency.precision),
        token: Some(input.token),
        sale: input.sale,
    };
    // WHY nothing to collect: a gateway refuses to collect zero; an order that costs nothing is complete once placed.
    let gateway = input
        .payment
        .filter(|payment| !payment.offline && input.quote.total > Decimal::from(0));
    let (context, draft) = (&context, &draft);
    let result = db::transaction_with_attempts(ATTEMPTS, async |tx| {
        let order = match write_order_without_stock(tx, draft).await? {
            Written::New(order) => order,
            Written::Replayed(id) => {
                return Ok(Placed {
                    id,
                    replayed: true,
                    request: None,
                });
            }
        };
        if order.total != input.quote.total {
            // WHY an error, not a refusal: both figures come from the same rules; a difference is a fault of the shop,
            // and an order nobody confirmed must not exist.
            return Err(laravel::Error::msg(format!(
                "the order would cost {} instead of the {} confirmed",
                order.total, input.quote.total
            )));
        }
        let request = match gateway {
            Some(payment) => Some(request_money(context, input, &order.id, &payment.key).await?),
            None => None,
        };
        let departure = if gateway.is_some() {
            Departure::WhenPaid
        } else {
            Departure::Now
        };
        placed::record(tx, &order.id, input.store, input.locale, departure).await?;
        // WHY last: the stock rows are what concurrent orders of the same product queue for (NFR-PERF-checkout-concurrency);
        // taken here they are held for one update and the commit. A refusal still rolls everything above back.
        take_order_stock(draft).await?;
        Ok(Placed {
            id: order.id,
            replayed: false,
            request,
        })
    })
    .await;
    let error = match result {
        Ok(placed) => return Ok(Ok(placed)),
        Err(error) => error,
    };
    if let Some(refusal) = error.downcast_ref::<WriteRefusal>() {
        return Ok(Err(match refusal {
            WriteRefusal::OutOfStock(index) => PlaceRefusal::OutOfStock(*index),
            WriteRefusal::CustomerGone => PlaceRefusal::CustomerGone,
        }));
    }
    if error.downcast_ref::<AfterCommitError>().is_some()
        && let Some(id) = order_of_token(input.web.channel, input.store, input.token).await?
    {
        // WHY placed: the order is saved and its stock taken; only handing its messages over failed, and the scheduler
        // starts those.
        laravel::report(error);
        let request = open_request(&id).await?;
        return Ok(Ok(Placed {
            id,
            replayed: false,
            request,
        }));
    }
    Err(error)
}

/// `name` as a payment request keeps it. Two long names together may exceed what it holds, and an order must not be
/// refused for that.
fn party_name(name: &str) -> String {
    name.trim().chars().take(PARTY_MAX).collect()
}

/// The purpose refused to ask for the money again.
#[derive(Debug, thiserror::Error)]
#[error("the payment request of the order was refused")]
struct NotAskedAgain;

/// Asks for the money of order `id` through gateway `gateway`, inside the order's transaction.
async fn request_money(
    context: &PaymentContext,
    input: &PlaceOrder<'_>,
    id: &str,
    gateway: &str,
) -> laravel::Result<i64> {
    let get = |key: &str| input.header.get(key).cloned().flatten().unwrap_or_default();
    let draft = RequestDraft {
        direction: "in".into(),
        purpose: ORDER_CHECKOUT.into(),
        amount: input.quote.total.to_string(),
        currency: input.currency.code.as_str().to_string(),
        subject_type: SUBJECT_ORDER.into(),
        subject_id: id.to_string(),
        party_name: party_name(&format!("{} {}", get("first_name"), get("last_name"))),
        party_email: get("email"),
        party_phone: get("phone"),
        description: format!("#{id}"),
        expires_at: None,
    };
    create(context, input.store, &draft, None).await?.map_err(|problems| {
        tracing::error!(
            order = id,
            gateway,
            ?problems,
            "the payment request of an order was refused"
        );
        laravel::Error::msg("the payment request of the order was refused")
    })
}

/// The open checkout request of order `id`, if any.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn open_request(id: &str) -> laravel::Result<Option<i64>> {
    db::query!(
        "SELECT id FROM gp247_payment_request
         WHERE purpose = {ORDER_CHECKOUT} AND subject_type = {SUBJECT_ORDER} AND subject_id = {id}
           AND status IN ('open', 'partially_settled') ORDER BY id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await
}

/// Asks for what order `id` still owes again, after its earlier request was closed or asks for another amount: the open
/// one when it asks for exactly `owed`, else a new one.
///
/// # Errors
///
/// Outer: database failures. Inner: nothing can be asked (the purpose refused it).
///
/// AI-DLC: unit storefront · story US-LW-web-order-unpaid-gateway
pub async fn request_again(
    context: &PaymentContext,
    store: &StoreId,
    order: &crate::storefront::application::order_view::OrderView,
) -> laravel::Result<Result<i64, ()>> {
    use crate::payment_request::application::records::find_request;
    use crate::payment_request::application::service::cancel;

    let order_id = order.id.as_str();
    let draft = RequestDraft {
        direction: "in".into(),
        purpose: ORDER_CHECKOUT.into(),
        amount: order.owed.to_string(),
        currency: order.currency.clone(),
        subject_type: SUBJECT_ORDER.into(),
        subject_id: order.id.clone(),
        party_name: party_name(&order.address.name),
        party_email: order.address.email.clone(),
        party_phone: order.address.phone.clone(),
        description: format!("#{}", order.id),
        expires_at: None,
    };
    let asked = db::transaction(async |tx| {
        // WHY this lock: nothing unique says an order has one open request; two presses of the button would each make
        // one, and both could be paid. Held alone and first, it cannot wait in a circle with any other.
        db::query!(
            tx,
            "SELECT pg_advisory_xact_lock(hashtextextended('gp247-order-checkout:' || {order_id}::text, 0))"
        )
        .select()
        .await?;
        if let Some(id) = open_request(order_id).await?
            && let Some(row) = find_request(id, None).await?
        {
            if row.to_domain().outstanding() == order.owed {
                return Ok(id);
            }
            // WHY ignored: money recorded meanwhile keeps the request; the new one then asks for the rest.
            let _ = cancel(&row, None).await?;
        }
        create(context, store, &draft, None).await?.map_err(|problems| {
            tracing::warn!(order = order_id, ?problems, "an order cannot be paid again");
            // WHY an error: the request just closed must come back, or nothing would ever cancel the unpaid order.
            laravel::Error::from(NotAskedAgain)
        })
    })
    .await;
    match asked {
        Ok(id) => Ok(Ok(id)),
        Err(error) if error.downcast_ref::<NotAskedAgain>().is_some() => Ok(Err(())),
        Err(error) => Err(error),
    }
}
