//! `/api/v2/front/checkout`: the address, the delivery, the payment and what it all costs. The steps of the site's own checkout, one
//! call each.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-checkout-address
// @aidlc-story US-api-commerce-checkout-shipping-methods
// @aidlc-story US-api-commerce-checkout-payment-methods
// @aidlc-story US-api-commerce-checkout-totals
// @aidlc-story US-api-commerce-multi-store-checkout

use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::reading::json_number;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::pay::links_work;
use super::work::{Work, invalid};
use crate::api_commerce::application::kept::SHOWN_TOTAL;
use crate::compat_foundation::infrastructure::api::address::stored_codes;
use crate::compat_foundation::infrastructure::api::gates::NOT_VERIFIED;
use crate::compat_foundation::infrastructure::api::told::{asked, refused, sent};
use crate::payment_request::application::gateways::CheckoutMethod;
use crate::shop_address::domain::field::Context;
use crate::shop_admin::application::{customer, customer_address};
use crate::shop_shipping::domain::rate::RateSnapshot;
use crate::storefront::application::captcha::{CHECKOUT, captcha_for};
use crate::storefront::application::checkout::{AddressAnswer, Checkout, Place};
use crate::storefront::application::customer_auth::verification::must_confirm;
use crate::storefront::application::priced_cart::LineBlock;
use crate::storefront::application::visit::Visit;
use crate::storefront::domain::quote::Quote;
use crate::storefront::infrastructure::forms::Posted;
use crate::storefront::infrastructure::handlers::checkout::total_rows;
use crate::storefront::infrastructure::routes::RouteUrls;

/// Nothing of the store is in the cart.
const CART_EMPTY: ApiFailure = ApiFailure::new(422, "cart_empty", "There is nothing to check out in the cart");
/// A quantity the store does not sell.
pub const INVALID_QUANTITY: ApiFailure = ApiFailure::new(
    422,
    "invalid_quantity",
    "A line of the cart has a quantity that cannot be ordered",
);
/// The address step is not answered.
pub const ADDRESS_REQUIRED: ApiFailure = ApiFailure::new(422, "address_required", "Set the delivery address first");
/// Something in the cart is not sold as it is there.
pub const PRODUCT_UNAVAILABLE: ApiFailure = ApiFailure::new(
    422,
    "product_unavailable",
    "A product of the cart can no longer be ordered; read the cart again",
);
/// The delivery or payment asked for is not offered.
pub const METHOD_UNAVAILABLE: ApiFailure = ApiFailure::new(
    422,
    "method_unavailable",
    "This method is not available for this checkout",
);

/// Store named by `asked`, when it is the one of this domain. A store the cart holds nothing of has an empty cart.
fn wrong_store(work: &Work, asked: &str) -> bool {
    !asked.is_empty() && asked != work.store.as_str()
}

/// The checkout of `work` in `store`, blank for the only one there is.
///
/// # Errors
///
/// `422 cart_empty` or `invalid_quantity`, `403 email_not_verified`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-multi-store-checkout
pub async fn open(work: &Work, store: &str) -> laravel::Result<Checkout> {
    if let Some(account) = &work.customer
        && must_confirm(account, &work.store).await?
    {
        return Err(NOT_VERIFIED.into_error());
    }
    let at = Place {
        store: work.store.clone(),
        locale: work.locale.clone(),
        currency: work.currency.clone(),
    };
    let found = if wrong_store(work, store) {
        None
    } else {
        Checkout::open(&work.visit, at, work.customer.clone(), &RouteUrls).await?
    };
    let Some(checkout) = found else {
        return Err(CART_EMPTY.into_error());
    };
    if checkout.blocked.iter().any(|line| line.reason == LineBlock::Quantity) {
        return Err(INVALID_QUANTITY.into_error());
    }
    Ok(checkout)
}

/// `store_id` of the address of `request`.
fn store_asked(request: &Request) -> String {
    asked(request, "store_id").unwrap_or_default()
}

/// `store_id` sent in the body, or in the address, of `request`.
pub fn store_sent(request: &Request, posted: &Posted) -> String {
    Some(posted.text("store_id"))
        .filter(|store| !store.is_empty())
        .unwrap_or_else(|| store_asked(request))
}

/// `rate` as an application reads it.
fn rate_told(rate: &RateSnapshot) -> Value {
    json!({
        "id": rate.rate_id,
        "plugin_key": rate.plugin_key,
        "service_code": rate.service_code,
        "title": rate.title,
        "amount": json_number(&rate.display_amount),
        "currency": rate.display_currency,
        "eta_min_days": rate.eta_min_days,
        "eta_max_days": rate.eta_max_days,
    })
}

/// The answers given so far.
fn summary(checkout: &Checkout) -> Value {
    let draft = &checkout.draft;
    let address = draft.has_address().then(|| {
        let mut told: Map<String, Value> = draft
            .header
            .iter()
            .filter(|(name, _)| *name != "address_meta")
            .map(|(name, value)| (name.clone(), json!(value.clone().unwrap_or_default())))
            .collect();
        told.insert("comment".into(), json!(draft.comment));
        let meta = draft.header.get("address_meta").cloned().flatten();
        let meta = meta.and_then(|meta| serde_json::from_str::<Value>(&meta).ok());
        told.insert("address_meta".into(), meta.unwrap_or(Value::Null));
        told
    });
    json!({
        "store_id": checkout.at.store.as_str(),
        "address": address,
        "save_address": draft.save_address,
        "shipping_method": checkout.rate().map(rate_told),
        "payment_method": draft.payment,
        "promotions": [],
    })
}

/// `GET /checkout`: the answers given so far, and whether ordering asks for a captcha.
///
/// # Errors
///
/// Those of [`open`].
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-address
pub async fn show(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let mut told = summary(&open(&work, &store_asked(&request)).await?);
    let captcha = captcha_for(&work.store, CHECKOUT).await?;
    told["captcha"] = captcha.map_or(Value::Null, |captcha| json!({ "field": captcha.field() }));
    work.read(told).await
}

/// `posted` over the address `id` of the customer's book. A place that is not sent again keeps the code it was picked with, so the
/// whole address is checked as on the form.
async fn over_book(work: &Work, posted: Posted, id: &str) -> laravel::Result<Posted> {
    let not_found = || ApiFailure::NOT_FOUND.into_error();
    let account = work.customer.as_ref().ok_or_else(not_found)?;
    let record = customer::find(&account.id, &None).await?.ok_or_else(not_found)?;
    let row = customer_address::list(&record)
        .await?
        .into_iter()
        .find(|row| row.id == id)
        .ok_or_else(not_found)?;
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let mut fields = row.address();
    let (sent, country) = (posted.address(), text(&row.country));
    let moved = sent.get("country").is_some_and(|sent| sent.trim() != country.trim());
    if !moved {
        let meta = row.address_meta.as_deref();
        let codes = stored_codes(&work.store, &work.locale, Context::Checkout, &country, meta).await?;
        for (field, code) in codes {
            if !sent.contains_key(&field) {
                fields.insert(format!("{field}_code"), code);
            }
        }
    }
    fields.extend([
        ("first_name".to_owned(), row.first_name.clone()),
        ("last_name".to_owned(), text(&row.last_name)),
        ("first_name_kana".to_owned(), text(&row.first_name_kana)),
        ("last_name_kana".to_owned(), text(&row.last_name_kana)),
        ("phone".to_owned(), text(&row.phone)),
        ("email".to_owned(), text(&record.email)),
        ("company".to_owned(), text(&record.company)),
    ]);
    Ok(posted.over_all(fields))
}

/// `PUT /checkout/address`: an address typed, or one of the customer's book (`address_id`) with what is sent changed in it.
///
/// # Errors
///
/// Field errors, `404` for an address of somebody else, those of [`open`], `409 cart_conflict`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-address
pub async fn address(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let posted: Posted = sent(&request)?;
    let mut checkout = open(&work, &store_sent(&request, &posted)).await?;
    let id = posted.text("address_id");
    let posted = if id.is_empty() {
        posted
    } else {
        over_book(&work, posted, &id).await?
    };
    let answer = AddressAnswer {
        person: posted.profile(),
        address: posted.address(),
        comment: posted.text("comment"),
        from: Some(id).filter(|id| !id.is_empty()),
        save: work.customer.is_some() && posted.ticked("save_address"),
    };
    if let Err(problems) = checkout.answer_address(&answer).await? {
        return Err(refused(&problems).await?);
    }
    checkout.keep(&work.visit);
    let told = summary(&checkout);
    work.done(200, told).await
}

/// `GET /checkout/shipping-methods`: what the carriers ask for this cart and address.
///
/// # Errors
///
/// `422 address_required`, those of [`open`]; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-shipping-methods
pub async fn shipping_methods(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let checkout = open(&work, &store_asked(&request)).await?;
    if !checkout.needs().shipping {
        let none = json!({ "required": false, "rates": [], "unquotable": [], "selected": null });
        return work.read(none).await;
    }
    if !checkout.draft.has_address() {
        return Err(ADDRESS_REQUIRED.into_error());
    }
    let offers = checkout.offers(&work.visit).await?;
    let selected = checkout.rate().filter(|rate| offers.rate(&rate.rate_id).is_some());
    let told = json!({
        "required": true,
        "rates": offers.rates.iter().map(rate_told).collect::<Vec<_>>(),
        "unquotable": offers.errors.keys().collect::<Vec<_>>(),
        "selected": selected.map(|rate| rate.rate_id.as_str()),
    });
    work.read(told).await
}

/// The choice `field` of `posted`.
fn choice(posted: &Posted, field: &str) -> laravel::Result<String> {
    let chosen = posted.text(field);
    if chosen.is_empty() {
        return Err(invalid(field, "This field is required."));
    }
    Ok(chosen)
}

/// `PUT /checkout/shipping-method`: one of the deliveries just offered, at the price offered.
///
/// # Errors
///
/// `422 method_unavailable` (never a delivery for free), `409 cart_conflict`, those of [`open`]; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-shipping-methods
pub async fn select_shipping(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let posted = sent(&request)?;
    let mut checkout = open(&work, &store_sent(&request, &posted)).await?;
    let rate = choice(&posted, "rate_id")?;
    if !checkout.needs().shipping || !checkout.draft.has_address() {
        return Err(METHOD_UNAVAILABLE.into_error());
    }
    if checkout.answer_shipping(&work.visit, &rate).await?.is_err() {
        return Err(METHOD_UNAVAILABLE.into_error());
    }
    checkout.keep(&work.visit);
    let told = summary(&checkout);
    work.done(200, told).await
}

/// The ways to pay `checkout` offers an application. WHY without the gateways where the site cannot make payment links (it has no
/// secret key, or no storefront pages): a payer would have no page to come back to, and the order could never be paid.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-payment-methods
pub async fn payable(checkout: &Checkout) -> laravel::Result<Vec<CheckoutMethod>> {
    let mut methods = checkout.methods().await?;
    if methods.iter().any(|method| !method.offline) && !links_work().await? {
        tracing::warn!("online payment is not offered to applications: payment links need GP247_SECRET_KEY");
        methods.retain(|method| method.offline);
    }
    Ok(methods)
}

/// `method` as an application reads it: paid at a gateway's page (`hosted`), or not through one (`none`).
fn method_told(method: &CheckoutMethod, texts: &Translator) -> Value {
    json!({
        "key": method.key,
        "title": texts.get(&method.label_key, &[]),
        "note": method.note,
        "type": if method.offline { "none" } else { "hosted" },
    })
}

/// `GET /checkout/payment-methods`.
///
/// # Errors
///
/// Those of [`open`]; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-payment-methods
pub async fn payment_methods(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let checkout = open(&work, &store_asked(&request)).await?;
    let required = checkout.needs().payment;
    let methods = if required {
        payable(&checkout).await?
    } else {
        Vec::new()
    };
    let texts = translator().await?;
    let selected = checkout
        .draft
        .payment
        .as_deref()
        .filter(|key| methods.iter().any(|method| method.key == *key));
    let told = json!({
        "required": required,
        "methods": methods.iter().map(|method| method_told(method, &texts)).collect::<Vec<_>>(),
        "selected": selected,
    });
    work.read(told).await
}

/// `PUT /checkout/payment-method`.
///
/// # Errors
///
/// `422 method_unavailable`, `409 cart_conflict`, those of [`open`]; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-payment-methods
pub async fn select_payment(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let posted = sent(&request)?;
    let mut checkout = open(&work, &store_sent(&request, &posted)).await?;
    let key = choice(&posted, "key")?;
    let offered = checkout.needs().payment && payable(&checkout).await?.iter().any(|method| method.key == key);
    if !offered || checkout.answer_payment(&key).await?.is_err() {
        return Err(METHOD_UNAVAILABLE.into_error());
    }
    checkout.keep(&work.visit);
    let told = summary(&checkout);
    work.done(200, told).await
}

/// What is compared between the totals an application showed and those of the order.
fn total_mark(checkout: &Checkout, quote: &Quote) -> String {
    format!("{} {}", quote.total.normalized(), checkout.at.currency.code.as_str())
}

/// Asks the carrier again what the chosen delivery costs; `false` when it does not offer it any more, and nothing is chosen then.
///
/// # Errors
///
/// Database, cache or container failures.
pub async fn settle(checkout: &mut Checkout, visit: &dyn Visit) -> laravel::Result<bool> {
    let Some(chosen) = checkout.rate().cloned() else {
        return Ok(true);
    };
    checkout.draft.rate = checkout.settled_rate(visit, chosen).await?;
    checkout.keep(visit);
    Ok(checkout.draft.rate.is_some())
}

/// The totals of `checkout`, kept as the ones the shopper was told.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-totals
pub async fn totals_told(checkout: &Checkout, visit: &dyn Visit) -> laravel::Result<Value> {
    let quote = checkout.quote();
    visit.put(SHOWN_TOTAL, total_mark(checkout, &quote));
    let texts = translator().await?;
    let currency = &checkout.at.currency;
    let lines: Vec<Value> = total_rows(&quote, checkout.rate().is_some())
        .into_iter()
        .map(|(code, amount)| {
            json!({
                "code": code,
                "title": texts.get(&format!("order.totals.{code}"), &[]),
                "value": json_number(amount),
                "text": currency.format_converted(amount, false),
            })
        })
        .collect();
    Ok(json!({
        "store_id": checkout.at.store.as_str(),
        "lines": lines,
        "currency": currency.code.as_str(),
    }))
}

/// Whether the order costs what the shopper was told last.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-place-order
pub fn costs_what_was_told(checkout: &Checkout, visit: &dyn Visit) -> bool {
    visit.get::<String>(SHOWN_TOTAL).as_deref() == Some(total_mark(checkout, &checkout.quote()).as_str())
}

/// `GET /checkout/totals`.
///
/// # Errors
///
/// Those of [`open`], `422 product_unavailable` where the store hides its prices; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-checkout-totals
pub async fn totals(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let mut checkout = open(&work, &store_asked(&request)).await?;
    if !work.settings.sale.show_price {
        // WHY refused: the total of one thing is its price, which the store gives on request only; nothing can be ordered either.
        return Err(PRODUCT_UNAVAILABLE.into_error());
    }
    settle(&mut checkout, &work.visit).await?;
    let told = totals_told(&checkout, &work.visit).await?;
    work.read(told).await
}
