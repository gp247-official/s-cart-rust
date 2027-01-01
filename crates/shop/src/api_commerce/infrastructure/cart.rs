//! `/api/v2/front/cart`: what is in the cart, at the prices of now, and what an application changes in it.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-cart-view
// @aidlc-story US-api-commerce-cart-items
// @aidlc-story US-api-commerce-guest-cart-token

use std::collections::{BTreeMap, HashMap, HashSet};

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::reading::json_number;
use gp247_core::kernel::{Currency, round_half_away};
use gp247_front::seo::application::head::absolute;
use laravel::db;
use laravel::http::Response;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::work::{Work, invalid};
use crate::api_commerce::application::kept::MAX_LINES;
use crate::compat_foundation::application::api::products::NO_IMAGE;
use crate::compat_foundation::infrastructure::api::told::refused_field;
use crate::payment_request::application::digest::sha256_hex;
use crate::shop_admin::domain::order::money::places_of;
use crate::storefront::application::cart::{self, CartError};
use crate::storefront::application::priced_cart::{LineBlock, PricedLine, names_of, price_cart};
use crate::storefront::domain::cart::{CartRule, ChosenOptions};
use crate::storefront::domain::quote::QuotedLine;
use crate::storefront::infrastructure::routes::RouteUrls;

/// Longest id of a product.
const ID_MAX: usize = 36;
/// Length of a line's id.
const LINE_ID_LENGTH: usize = 32;

/// The cart has no room for another line.
const LINE_LIMIT: ApiFailure = ApiFailure::new(422, "cart_line_limit", "The cart holds at most 100 lines");
/// The product is listed but cannot be bought now.
const NOT_FOR_SALE: ApiFailure = ApiFailure::new(422, "product_not_for_sale", "This product cannot be bought now");
/// Less is left than asked for.
const INSUFFICIENT_STOCK: ApiFailure =
    ApiFailure::new(422, "insufficient_stock", "Not enough of this product is in stock");

/// Id of the line `key` for applications. WHY not the key: it has characters an address would have to escape.
fn line_id(key: &str) -> String {
    sha256_hex(key).chars().take(LINE_ID_LENGTH).collect()
}

/// Full address of the picture at `path`.
fn picture(path: &str) -> Option<String> {
    absolute(if path.trim().is_empty() { NO_IMAGE } else { path })
}

/// A line that can be priced. `shown`: the store tells its prices; `sold`: it can be bought now.
fn priced_line(priced: &PricedLine, figures: &QuotedLine, currency: &Currency, shown: bool, sold: bool) -> Value {
    let amount = |amount: &Decimal| if shown { json_number(amount) } else { Value::Null };
    json!({
        "id": line_id(&priced.key),
        "product_id": priced.card.id,
        "sku": priced.card.sku,
        "name": priced.card.name,
        "image": picture(&priced.card.thumb_url),
        "qty": json_number(&priced.line.qty),
        "options": priced
            .options
            .iter()
            .map(|option| {
                let add = round_half_away(&currency.convert(&option.add_price), places_of(currency.precision));
                json!({ "group_id": option.group_id, "name": option.name, "add_price": amount(&add) })
            })
            .collect::<Vec<_>>(),
        "unit_price": amount(&figures.price),
        "line_total": amount(&figures.amount),
        "purchasable": sold,
        "reason": (!sold).then_some("not_for_sale"),
    })
}

/// The cart of `work` as JSON, by store: every line in it, also those that cannot be bought any more, each with the reason.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
pub async fn told(work: &Work) -> laravel::Result<Value> {
    let cart = cart::load(&work.visit);
    let priced = price_cart(
        &cart,
        &work.store,
        &work.locale,
        &work.currency,
        &work.settings,
        &RouteUrls,
    )
    .await?;
    let quote = priced.quote(&work.currency, &Decimal::from(0));
    let unsold: HashSet<String> = priced
        .blocked(&work.settings, &work.currency)
        .into_iter()
        .filter(|line| line.reason == LineBlock::NotForSale)
        .map(|line| line.key)
        .collect();
    let shown = work.settings.sale.show_price;
    let mut subtotal = Decimal::from(0);
    let mut lines: BTreeMap<&str, Value> = BTreeMap::new();
    for (line, figures) in priced.lines.iter().zip(&quote.lines) {
        let sold = !unsold.contains(&line.key);
        if sold {
            subtotal += &figures.amount;
        }
        lines.insert(&line.key, priced_line(line, figures, &work.currency, shown, sold));
    }
    for gone in names_of(&cart, &priced.gone, &work.locale).await? {
        let (Some((key, _)), Some(line)) = (cart.lines.get_key_value(&gone.key), cart.lines.get(&gone.key)) else {
            continue;
        };
        let reason = if priced.unanswered.contains(key) {
            "missing_options"
        } else {
            "not_for_sale"
        };
        lines.insert(
            key,
            json!({
                "id": line_id(key), "product_id": line.product_id, "sku": null, "name": gone.name, "image": null,
                "qty": json_number(&line.qty), "options": [], "unit_price": null, "line_total": null,
                "purchasable": false, "reason": reason,
            }),
        );
    }
    let count: Decimal = cart
        .lines
        .values()
        .filter(|line| line.store_id == work.store.as_str())
        .map(|line| line.qty.clone())
        .sum();
    let line_count = lines.len();
    let stores = if lines.is_empty() {
        json!([])
    } else {
        json!([{
            "store_id": work.store.as_str(),
            "lines": lines.into_values().collect::<Vec<_>>(),
            "subtotal": json_number(&subtotal),
        }])
    };
    Ok(json!({
        "stores": stores,
        "line_count": line_count,
        "item_count": json_number(&count),
        "currency": work.currency.code.as_str(),
    }))
}

/// A quantity sent as a number or a text.
fn quantity(sent: Option<&Value>) -> laravel::Result<Decimal> {
    let text = match sent {
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.trim().to_owned(),
        _ => String::new(),
    };
    text.parse()
        .map_err(|_| invalid("qty", "The quantity must be a number."))
}

/// Why the cart refused, as the answer to an application.
async fn refusal(error: CartError) -> laravel::Result<laravel::Error> {
    let key = error.message_key();
    Ok(match error {
        CartError::Rule(CartRule::InvalidQuantity | CartRule::WholeNumberRequired) => refused_field("qty", key).await?,
        CartError::Rule(CartRule::UnknownOption | CartRule::MissingOption) => refused_field("options", key).await?,
        CartError::Rule(CartRule::TooManyLines) => LINE_LIMIT.into_error(),
        CartError::Rule(CartRule::UnknownLine) | CartError::UnknownProduct => ApiFailure::NOT_FOUND.into_error(),
        CartError::NotForSale => NOT_FOR_SALE.into_error(),
        CartError::OverStock => INSUFFICIENT_STOCK.into_error(),
    })
}

/// The options of `product` named by `sent` (`group id → name`, as the product's own data lists them). A name the product has not
/// stands for no option, so the cart refuses it.
async fn chosen(product: &str, sent: Option<&Value>) -> laravel::Result<ChosenOptions> {
    let sent = match sent {
        None | Some(Value::Null) => return Ok(ChosenOptions::new()),
        // WHY: an empty object is an empty list to languages with one kind of collection.
        Some(Value::Array(items)) if items.is_empty() => return Ok(ChosenOptions::new()),
        Some(Value::Object(sent)) if sent.len() <= MAX_LINES => sent,
        Some(_) => {
            return Err(invalid(
                "options",
                "The options must be an object of group ids and values.",
            ));
        }
    };
    if sent.is_empty() {
        return Ok(ChosenOptions::new());
    }
    let rows: Vec<(String, String, String)> = db::query!(
        "SELECT attribute_group_id::text, name, id::text FROM gp247_shop_product_attribute
         WHERE product_id = {product} AND status = 1 ORDER BY id DESC"
    )
    .select_as()
    .await?;
    // The first of two options with one name wins: it is written last.
    let ids: HashMap<(String, String), String> =
        rows.into_iter().map(|(group, name, id)| ((group, name), id)).collect();
    Ok(sent
        .iter()
        .map(|(group, name)| {
            let name = name.as_str().unwrap_or_default().to_owned();
            let id = ids.get(&(group.clone(), name)).cloned().unwrap_or_default();
            (group.clone(), id)
        })
        .collect())
}

/// `GET /cart`.
///
/// # Errors
///
/// Those of [`Work::open`]; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
pub async fn show(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let cart = told(&work).await?;
    work.read(cart).await
}

/// `POST /cart/items`: the same product with the same options raises its line.
///
/// # Errors
///
/// Field errors, `404`, `422 product_not_for_sale`, `insufficient_stock` or `cart_line_limit`, `409 cart_conflict`; database
/// failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
pub async fn add(request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let sent: Map<String, Value> = request.parse()?;
    let product = sent.get("product_id").and_then(Value::as_str).unwrap_or_default();
    if product.is_empty() || product.len() > ID_MAX {
        return Err(invalid("product_id", "The product id is required."));
    }
    let qty = quantity(sent.get("qty"))?;
    let options = chosen(product, sent.get("options")).await?;
    let before = cart::load(&work.visit).lines.len();
    let added = cart::add(
        &work.visit,
        &work.store,
        &work.locale,
        &work.settings,
        product,
        &qty,
        &options,
    )
    .await?;
    if let Err(error) = added {
        return Err(refusal(error).await?);
    }
    // WHY after: whether it is a new line is the cart's to say. Nothing is kept yet.
    let lines = cart::load(&work.visit).lines.len();
    if lines > before && lines > MAX_LINES {
        return Err(LINE_LIMIT.into_error());
    }
    let cart = told(&work).await?;
    work.done(201, cart).await
}

/// The key of the line `id` of the cart.
fn key_of(work: &Work, id: &str) -> laravel::Result<String> {
    cart::load(&work.visit)
        .lines
        .iter()
        .find(|(key, line)| line.store_id == work.store.as_str() && line_id(key) == id)
        .map(|(key, _)| key.clone())
        .ok_or_else(|| ApiFailure::NOT_FOUND.into_error())
}

/// `PATCH /cart/items/{id}`: zero or less removes the line.
///
/// # Errors
///
/// Field errors, `404`, `422 insufficient_stock`, `409 cart_conflict`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
pub async fn update(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let sent: Map<String, Value> = request.parse()?;
    let key = key_of(&work, &id)?;
    let qty = quantity(sent.get("qty"))?;
    if let Err(error) = cart::update(&work.visit, &work.store, &work.settings, &key, &qty).await? {
        return Err(refusal(error).await?);
    }
    let cart = told(&work).await?;
    work.done(200, cart).await
}

/// `DELETE /cart/items/{id}`.
///
/// # Errors
///
/// `404`, `409 cart_conflict`; database failures.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
pub async fn remove(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    let work = Work::open(&request).await?;
    let key = key_of(&work, &id)?;
    cart::remove(&work.visit, &key);
    let cart = told(&work).await?;
    work.done(200, cart).await
}
