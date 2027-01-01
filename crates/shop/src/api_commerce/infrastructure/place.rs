//! `POST /api/v2/front/checkout/place`: one order per `Idempotency-Key`, for what the shopper was told it costs. The order is made by
//! the checkout of the site; what differs is how the application learns of it.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-place-order
// @aidlc-story US-api-commerce-hosted-payment
// @aidlc-story US-api-commerce-checkout-switch

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::reading::json_number;
use laravel::cache;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Map, Value, json};

use super::checkout::{
    ADDRESS_REQUIRED, INVALID_QUANTITY, METHOD_UNAVAILABLE, PRODUCT_UNAVAILABLE, costs_what_was_told, open, payable,
    settle, store_sent, totals_told,
};
use super::pay;
use super::work::{CONFLICT, Work};
use crate::api_commerce::application::kept::ApiVisit;
use crate::api_commerce::application::orders::ApiOrder;
use crate::api_commerce::application::owner::{CartOwner, is_order_key, order_access};
use crate::compat_foundation::infrastructure::api::gates::must_be_open;
use crate::compat_foundation::infrastructure::api::member::check_captcha;
use crate::compat_foundation::infrastructure::api::told::sent;
use crate::shop_admin::application::order::place::Placed;
use crate::shop_admin::application::order::write::{Channel, WebFacts};
use crate::storefront::application::captcha::CHECKOUT;
use crate::storefront::application::cart;
use crate::storefront::application::checkout::Checkout;
use crate::storefront::application::checkout::draft::{Draft, kept};
use crate::storefront::application::checkout::place::{NotPlaced, complete, place, save_address};
use crate::storefront::application::priced_cart::{BlockedLine, LineBlock};
use crate::storefront::domain::cart::Cart;
use crate::storefront::domain::checkout::Step;
use crate::storefront::infrastructure::handlers::checkout::web_facts;

/// Header naming one wish to order: sent again, it gives the same order back.
const KEY: &str = "idempotency-key";
/// Seconds one order may hold its cart.
const LOCK_SECONDS: i64 = 30;
/// Seconds a second request for the same cart waits for the first.
const WAIT_SECONDS: i64 = 5;
/// Times what was ordered is taken out of a cart that changes meanwhile.
const TRIES: usize = 3;

/// No key, or one that cannot be.
const KEY_REQUIRED: ApiFailure = ApiFailure::new(
    400,
    "idempotency_key_required",
    "Send an Idempotency-Key header (8 to 255 printable characters)",
);
/// The key already made an order elsewhere.
const KEY_REUSED: ApiFailure = ApiFailure::new(
    409,
    "idempotency_key_reused",
    "This Idempotency-Key was used for an order of another store",
);
const SHIPPING_REQUIRED: ApiFailure =
    ApiFailure::new(422, "shipping_method_required", "Choose a delivery option first");
const PAYMENT_REQUIRED: ApiFailure = ApiFailure::new(422, "payment_method_required", "Choose a payment method first");
/// The carrier no longer delivers this.
const UNQUOTABLE: ApiFailure = ApiFailure::new(
    422,
    "shipping_unquotable",
    "The chosen delivery is no longer offered; choose another",
);
const INSUFFICIENT_STOCK: ApiFailure = ApiFailure::new(
    422,
    "insufficient_stock",
    "Not enough of a product of the cart is in stock",
);
const MINIMUM: ApiFailure = ApiFailure::new(422, "minimum_not_met", "Some products are below their minimum quantity");
/// It costs something else than what was shown.
const PRICE_CHANGED: ApiFailure = ApiFailure::new(
    409,
    "price_changed",
    "The price changed since the totals were shown; show the new totals and place the order again",
);

/// The order of the answer, or the refusal.
type Outcome = Result<(Placed, Draft), Response>;

/// What a request finds when its turn comes.
enum Turn {
    /// It orders, or is refused.
    Ours(Box<Outcome>),
    /// The order its key made while it waited.
    Again(ApiOrder),
}

/// Why lines cannot be ordered, as one answer: the first reason names it.
fn blocked(work: &Work, lines: &[BlockedLine]) -> Response {
    let Some(first) = lines.first() else {
        return PRODUCT_UNAVAILABLE.into_response();
    };
    match &first.reason {
        LineBlock::Gone | LineBlock::NotForSale => PRODUCT_UNAVAILABLE.into_response(),
        LineBlock::Quantity => INVALID_QUANTITY.into_response(),
        LineBlock::OverStock => INSUFFICIENT_STOCK.into_response(),
        LineBlock::BelowMinimum(_) => {
            let cart = cart::load(&work.visit);
            let minimums: Map<String, Value> = lines
                .iter()
                .filter_map(|line| match &line.reason {
                    LineBlock::BelowMinimum(least) => {
                        Some((cart.lines.get(&line.key)?.product_id.clone(), json_number(least)))
                    }
                    _ => None,
                })
                .collect();
            MINIMUM.into_response_with(json!({ "minimums": minimums }))
        }
    }
}

/// The step still to answer before `checkout` can be ordered.
fn missing(checkout: &Checkout) -> Option<ApiFailure> {
    match checkout.step(Step::Confirm) {
        Step::Address => Some(ADDRESS_REQUIRED),
        Step::Shipping => Some(SHIPPING_REQUIRED),
        Step::Payment => Some(PAYMENT_REQUIRED),
        Step::Confirm => None,
    }
}

/// Keeps what changed while the cart is still the one read; the answer to give when somebody changed it first.
async fn keep(work: &mut Work) -> laravel::Result<Option<Response>> {
    Ok(work
        .visit
        .save_unmoved()
        .await?
        .is_err()
        .then(|| CONFLICT.into_response()))
}

/// Whether the way to pay that was chosen is still one for applications.
async fn can_be_paid(checkout: &Checkout) -> laravel::Result<bool> {
    let chosen = checkout.draft.payment.as_deref();
    Ok(!checkout.needs().payment
        || payable(checkout)
            .await?
            .iter()
            .any(|method| chosen == Some(method.key.as_str())))
}

/// Orders the cart of `work` under the one-time `token`, or tells why not. `captcha` is asked last: an answer to one counts once, and
/// a shopper who is told a new price must not lose theirs.
async fn order(
    work: &mut Work,
    store: &str,
    token: &str,
    web: WebFacts,
    captcha: impl Future<Output = laravel::Result<()>>,
) -> laravel::Result<Outcome> {
    let mut checkout = open(work, store).await?;
    if let Some(step) = missing(&checkout) {
        return Ok(Err(step.into_response()));
    }
    if !checkout.blocked.is_empty() {
        return Ok(Err(blocked(work, &checkout.blocked)));
    }
    if !can_be_paid(&checkout).await? {
        return Ok(Err(METHOD_UNAVAILABLE.into_response()));
    }
    token.clone_into(&mut checkout.draft.token);
    checkout.keep(&work.visit);
    let offered = settle(&mut checkout, &work.visit).await?;
    let as_told = offered && costs_what_was_told(&checkout, &work.visit);
    let totals = if as_told {
        Value::Null
    } else {
        totals_told(&checkout, &work.visit).await?
    };
    // WHY kept before the order: when this server stops right after it, the next request with this key knows which cart to clear.
    if let Some(conflict) = keep(work).await? {
        return Ok(Err(conflict));
    }
    if !offered {
        return Ok(Err(UNQUOTABLE.into_response()));
    }
    if !as_told {
        return Ok(Err(PRICE_CHANGED.into_response_with(json!({ "totals": totals }))));
    }
    captcha.await?;
    let ordered = Cart {
        lines: checkout
            .goods
            .lines
            .iter()
            .map(|priced| (priced.key.clone(), priced.line.clone()))
            .collect(),
        ..Cart::default()
    };
    let mark = checkout.quote_mark()?;
    let refused = match place(&work.visit, &mut checkout, &mark, web).await? {
        Ok(placed) => {
            let draft = checkout.draft.clone();
            clear(work, &draft, Some(&ordered), &placed.id).await;
            return Ok(Ok((placed, draft)));
        }
        Err(refused) => refused,
    };
    let answer = match refused {
        NotPlaced::Blocked(lines) => blocked(work, &lines),
        NotPlaced::Step(Step::Shipping, _) => UNQUOTABLE.into_response(),
        NotPlaced::Step(..) => METHOD_UNAVAILABLE.into_response(),
        NotPlaced::Changed => {
            let totals = totals_told(&checkout, &work.visit).await?;
            PRICE_CHANGED.into_response_with(json!({ "totals": totals }))
        }
        NotPlaced::CustomerGone => ApiFailure::UNAUTHENTICATED.into_response(),
    };
    if let Some(conflict) = keep(work).await? {
        return Ok(Err(conflict));
    }
    Ok(Err(answer))
}

/// Takes what was ordered out of the cart as it is now and ends the checkout. The order is made: a failure is reported, and the
/// next request with the same key tries again.
async fn clear(work: &Work, draft: &Draft, ordered: Option<&Cart>, id: &str) {
    for _ in 0..TRIES {
        let cleared = async {
            let mut visit = ApiVisit::open(work.sender.clone(), &work.store).await?;
            complete(&visit, &work.store, draft, ordered, id)?;
            visit.save().await
        };
        match cleared.await {
            Ok(Ok(_)) => return,
            Ok(Err(_changed)) => {}
            Err(error) => return laravel::report(error),
        }
    }
    tracing::warn!(order = id, "what was ordered is still in the cart");
}

/// Ends a checkout whose order was made but whose cart was left behind: the server stopped in between. WHY before another order: the
/// goods would be ordered again under the next key.
async fn finish_earlier(work: &mut Work) -> laravel::Result<()> {
    let Some(draft) = kept(&work.visit, &work.store) else {
        return Ok(());
    };
    if let Some(earlier) = ApiOrder::made_with(&draft.token).await? {
        clear(work, &draft, None, &earlier.id).await;
        work.read_again().await?;
    }
    Ok(())
}

/// The order, how to pay it and, for a guest, the code that reads it later.
async fn told(owner: &CartOwner, order: &ApiOrder, return_url: &str) -> laravel::Result<Value> {
    let mut told = json!({ "order": order.told(), "payment": pay::how(order, return_url).await? });
    if owner.is_guest() {
        told["access_token"] = json!(order_access(&order.id)?);
    }
    Ok(told)
}

/// `POST /checkout/place`.
///
/// # Errors
///
/// `400 idempotency_key_required`, `409 idempotency_key_reused`, `price_changed` or `cart_conflict`, `422` for what is missing or
/// cannot be ordered; database, cache or container failures (nothing is ordered then).
///
/// AI-DLC: unit api-commerce · story US-api-commerce-place-order
pub async fn place_order(request: Request) -> laravel::Result<Response> {
    let key = request.header(KEY).unwrap_or_default();
    if !is_order_key(key) {
        return Err(KEY_REQUIRED.into_error());
    }
    let mut work = Work::open(&request).await?;
    let posted = sent(&request)?;
    let (store, return_url) = (store_sent(&request, &posted), posted.text("return_url"));
    let Some(owner) = work.sender.clone() else {
        // A guest without a cart has nothing to order; the checkout says so.
        return Err(open(&work, &store).await.err().unwrap_or_else(|| CONFLICT.into_error()));
    };
    let token = owner.order_token(key);
    if let Some(order) = ApiOrder::made_with(&token).await? {
        return again(&work, &owner, &order, &store, &return_url, &token).await;
    }
    // WHY per cart and not per key: two taps that made two keys must not order the same goods twice.
    let lock = cache::lock(
        &format!("gp247-api-checkout:{}", owner.identifier()),
        LOCK_SECONDS.seconds(),
    )?;
    if lock.block(WAIT_SECONDS.seconds()).await.is_err() {
        return Err(CONFLICT.into_error());
    }
    let outcome = async {
        // WHY asked again: a request that waited for the first one with its key finds the order that one made.
        if let Some(order) = ApiOrder::made_with(&token).await? {
            return Ok(Turn::Again(order));
        }
        must_be_open().await?;
        work.read_again().await?;
        finish_earlier(&mut work).await?;
        let web = WebFacts {
            channel: Channel::Api,
            ..web_facts(&request)
        };
        order(
            &mut work,
            &store,
            &token,
            web,
            check_captcha(CHECKOUT, &posted, &request),
        )
        .await
        .map(|ours| Turn::Ours(Box::new(ours)))
    }
    .await;
    if let Err(error) = lock.release().await {
        laravel::report(error);
    }
    let (placed, draft) = match outcome? {
        Turn::Ours(ours) => match *ours {
            Ok(made) => made,
            Err(refused) => return Ok(refused),
        },
        Turn::Again(order) => return again(&work, &owner, &order, &store, &return_url, &token).await,
    };
    if !placed.replayed
        && let Some(account) = &work.customer
    {
        save_address(&account.id, &draft, &work.locale).await;
    }
    let order = ApiOrder::find(&placed.id, None)
        .await?
        .ok_or_else(|| laravel::Error::msg("the order just made is not there"))?;
    let status = if placed.replayed { 200 } else { 201 };
    let data = told(&owner, &order, &return_url).await?;
    Ok(Json(json!({ "data": data })).into_response().with_status(status))
}

/// The answer to a request sent again: the order its key made, with a fresh page to pay it on.
async fn again(
    work: &Work,
    owner: &CartOwner,
    order: &ApiOrder,
    store: &str,
    return_url: &str,
    token: &str,
) -> laravel::Result<Response> {
    if !store.is_empty() && store != order.store_id {
        return Err(KEY_REUSED.into_error());
    }
    if let Some(draft) = kept(&work.visit, &work.store).filter(|draft| draft.token == token) {
        // The first request stopped between the order and its cart.
        clear(work, &draft, None, &order.id).await;
    }
    let data = told(owner, order, return_url).await?;
    Ok(Json(json!({ "data": data })).into_response())
}
