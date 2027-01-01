//! The shopper's cart, kept in the session as product, options and quantity only; names, prices and stock are read
//! again from the database at every view, and lines no longer for sale are dropped and reported
//! (ADR-storefront-session-cart, ADR-storefront-effective-price-and-cart-line).
// @aidlc-unit storefront
// @aidlc-story US-LW-004
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-attribute-slug-order
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-storefront-session-cart
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

use std::collections::BTreeMap;

use gp247_core::kernel::{Currency, Locale, StoreId};
use laravel::db;
use laravel::numeric::Decimal;
use serde::Serialize;

use super::catalog_read::{CatalogUrls, catalog_now, parse_time};
use super::display_currency::shown;
use super::priced_cart::price_cart;
pub use super::priced_cart::{CartItemView, OptionView};
use super::settings::StorefrontSettings;
use super::visit::Visit;
use crate::compat_foundation::domain::stock_policy::{ProductForSale, ProductKind, is_for_sale};
use crate::storefront::domain::cart::{
    CART_VERSION, Cart, CartLine, CartRule, ChosenOptions, ProductOptions, canonicalize, check_quantity,
};
use crate::storefront::domain::quote::amount_text;

/// Session key of the cart (PHP `cart.default`).
pub const CART_SESSION_KEY: &str = "gp247_cart";
/// Session key of commerce events kept for the next page (`add_to_cart` after a plain form).
pub const EVENTS_SESSION_KEY: &str = "gp247_commerce_events";

/// Why a cart change was refused; each maps to a translation key.
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CartError {
    /// A cart rule (quantity, options, size).
    #[error(transparent)]
    Rule(#[from] CartRule),
    /// The product is unknown in this store or not shown.
    #[error("the product is not available")]
    UnknownProduct,
    /// The product cannot be bought now (price hidden, not yet available, out of stock).
    #[error("the product cannot be bought now")]
    NotForSale,
    /// More than the stock.
    #[error("not enough stock")]
    OverStock,
}

impl CartError {
    /// Translation key of the message shown to the shopper.
    pub fn message_key(&self) -> &'static str {
        match self {
            Self::Rule(CartRule::InvalidQuantity | CartRule::WholeNumberRequired) => "cart.qty_invalid",
            Self::Rule(CartRule::UnknownOption | CartRule::MissingOption) => "cart.please_select_attribute",
            Self::Rule(CartRule::TooManyLines) => "cart.cart_full",
            Self::Rule(CartRule::UnknownLine) | Self::UnknownProduct => "cart.item_not_found",
            Self::NotForSale => "product.dont_allow_sale",
            Self::OverStock => "cart.item_over_qty",
        }
    }
}

/// Reads the cart of the session; another layout version is dropped.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn load(visit: &dyn Visit) -> Cart {
    visit
        .get::<Cart>(CART_SESSION_KEY)
        .filter(|cart| cart.version == CART_VERSION)
        .unwrap_or_default()
}

/// Keeps `cart` in the session.
pub(super) fn save(visit: &dyn Visit, cart: &Cart) {
    visit.put(CART_SESSION_KEY, cart);
}

#[derive(Debug, Clone, db::FromRow)]
struct SaleRow {
    status: i16,
    kind: i16,
    stock: String,
    date_available: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct OptionRow {
    group_id: String,
    id: String,
}

/// What a cart change reads of the product.
async fn product_facts(
    store: &StoreId,
    lang: &str,
    product: &str,
) -> laravel::Result<Option<(SaleRow, ProductOptions)>> {
    let (store, lang, id) = (store.as_str().to_string(), lang.to_string(), product.to_string());
    let Some(row) = db::query!(
        "SELECT p.status, COALESCE(p.kind, 0) AS kind, COALESCE(p.stock, 0)::text AS stock,
                COALESCE(p.date_available::text, '') AS date_available
         FROM gp247_shop_product p
         WHERE p.id = {id} AND p.store_id = {store} AND p.status = 1 AND p.approve = 1
           AND EXISTS (SELECT 1 FROM gp247_shop_product_description d WHERE d.product_id = p.id AND d.lang = {lang})"
    )
    .select_as::<SaleRow>()
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    let options = db::query!(
        "SELECT a.attribute_group_id::text AS group_id, a.id::text AS id FROM gp247_shop_product_attribute a
         JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id AND g.status = 1
         WHERE a.product_id = {id} AND a.status = 1 ORDER BY a.id"
    )
    .select_as::<OptionRow>()
    .await?;
    let mut grouped: ProductOptions = BTreeMap::new();
    for option in options {
        grouped.entry(option.group_id).or_default().push(option.id);
    }
    Ok(Some((row, grouped)))
}

/// Adds `qty` of `product` with `chosen` options; returns the line key.
///
/// # Errors
///
/// [`CartError`] when a rule refuses the change; database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn add(
    visit: &dyn Visit,
    store: &StoreId,
    locale: &Locale,
    settings: &StorefrontSettings,
    product: &str,
    qty: &Decimal,
    chosen: &ChosenOptions,
) -> laravel::Result<Result<String, CartError>> {
    if let Err(rule) = check_quantity(qty, settings.decimal_quantities) {
        return Ok(Err(rule.into()));
    }
    let Some((row, options)) = product_facts(store, locale.as_str(), product).await? else {
        return Ok(Err(CartError::UnknownProduct));
    };
    let stock: Decimal = row.stock.parse().unwrap_or_else(|_| Decimal::from(0));
    let for_sale = ProductForSale {
        active: row.status == 1,
        stock: stock.clone(),
        kind: ProductKind::from_stored(row.kind),
        available_from: parse_time(&row.date_available),
    };
    if !is_for_sale(&settings.sale, &for_sale, catalog_now()) {
        return Ok(Err(CartError::NotForSale));
    }
    let options = match canonicalize(&options, chosen) {
        Ok(options) => options,
        Err(rule) => return Ok(Err(rule.into())),
    };
    let mut cart = load(visit);
    let line = CartLine {
        product_id: product.to_string(),
        options,
        qty: qty.clone(),
        store_id: store.as_str().to_string(),
    };
    let in_cart: Decimal = cart
        .lines
        .values()
        .filter(|l| l.product_id == product)
        .map(|l| l.qty.clone())
        .sum();
    if settings.sale.enforces_stock(qty) && in_cart + qty > stock {
        return Ok(Err(CartError::OverStock));
    }
    match cart.add(line) {
        Ok(key) => {
            save(visit, &cart);
            Ok(Ok(key))
        }
        Err(rule) => Ok(Err(rule.into())),
    }
}

/// Sets the quantity of line `key` (zero or less removes it).
///
/// # Errors
///
/// [`CartError`] when a rule refuses the change; database failures.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
pub async fn update(
    visit: &dyn Visit,
    store: &StoreId,
    settings: &StorefrontSettings,
    key: &str,
    qty: &Decimal,
) -> laravel::Result<Result<(), CartError>> {
    let mut cart = load(visit);
    let Some(line) = cart.lines.get(key).cloned() else {
        return Ok(Err(CartRule::UnknownLine.into()));
    };
    if *qty > Decimal::from(0) {
        if let Err(rule) = check_quantity(qty, settings.decimal_quantities) {
            return Ok(Err(rule.into()));
        }
        let id = line.product_id.clone();
        let store = store.as_str().to_string();
        let stock = db::query!(
            "SELECT COALESCE(stock, 0)::text FROM gp247_shop_product WHERE id = {id} AND store_id = {store}"
        )
        .select_as::<String>()
        .await?
        .into_iter()
        .next()
        .and_then(|text| text.parse::<Decimal>().ok())
        .unwrap_or_else(|| Decimal::from(0));
        let others: Decimal = cart
            .lines
            .iter()
            .filter(|(other, l)| other.as_str() != key && l.product_id == line.product_id)
            .map(|(_, l)| l.qty.clone())
            .sum();
        if settings.sale.enforces_stock(qty) && others + qty > stock {
            return Ok(Err(CartError::OverStock));
        }
    }
    if let Err(rule) = cart.set_quantity(key, qty.clone()) {
        return Ok(Err(rule.into()));
    }
    save(visit, &cart);
    Ok(Ok(()))
}

/// Removes line `key`; a missing line changes nothing.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn remove(visit: &dyn Visit, key: &str) {
    let mut cart = load(visit);
    cart.remove(key);
    save(visit, &cart);
}

/// Empties the cart of `store`. Lines of other stores stay: a signed-in customer carries them, but this page does not
/// show them.
///
/// AI-DLC: unit storefront · story US-LW-004
pub fn clear(visit: &dyn Visit, store: &StoreId) {
    let mut cart = load(visit);
    cart.lines.retain(|_, line| line.store_id != store.as_str());
    save(visit, &cart);
}

/// The cart as pages show it (data map `cart`).
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CartView {
    /// Lines.
    pub items: Vec<CartItemView>,
    /// Total quantity.
    pub count: String,
    /// Sum of the lines, display currency; blank where the store hides its prices.
    pub subtotal: String,
    /// Total (the subtotal; shipping and taxes come at checkout), display currency.
    pub total: String,
    /// Names of products dropped because they are no longer for sale.
    #[serde(skip)]
    pub dropped: usize,
}

/// Item count and total for the header badge (`cart_summary`).
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CartSummary {
    /// Total quantity.
    pub count: String,
    /// Total, display currency.
    pub total: String,
}

/// Reads the cart with current names and prices; lines no longer for sale are left out, and removed from the session
/// when `forget_dropped` (the cart page, which tells the shopper).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
pub async fn view(
    visit: &dyn Visit,
    store: &StoreId,
    locale: &Locale,
    currency: &Currency,
    settings: &StorefrontSettings,
    urls: &dyn CatalogUrls,
    forget_dropped: bool,
) -> laravel::Result<CartView> {
    let mut cart = load(visit);
    let priced = price_cart(&cart, store, locale, currency, settings, urls).await?;
    if forget_dropped && !priced.gone.is_empty() {
        for key in &priced.gone {
            cart.remove(key);
        }
        save(visit, &cart);
    }
    let quoted = priced.quote(currency, &Decimal::from(0));
    // WHY not the quote's total: the cart shows the goods; taxes and delivery are added at checkout.
    let priced_store = settings.sale.show_price;
    let goods = if priced_store {
        amount_text(currency, &quoted.subtotal)
    } else {
        String::new()
    };
    Ok(CartView {
        items: priced.views(&quoted, currency, priced_store),
        count: priced.count().normalized().to_string(),
        subtotal: goods.clone(),
        total: goods,
        dropped: priced.gone.len(),
    })
}

/// Count and total for the header (no query for an empty cart).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-004
pub async fn summary(
    visit: &dyn Visit,
    store: &StoreId,
    locale: &Locale,
    currency: &Currency,
    urls: &dyn CatalogUrls,
) -> laravel::Result<CartSummary> {
    if load(visit).lines.is_empty() {
        return Ok(CartSummary {
            count: "0".into(),
            total: shown(currency, &Decimal::from(0)),
        });
    }
    let settings = super::settings::storefront_settings(store).await?;
    let view = view(visit, store, locale, currency, &settings, urls, false).await?;
    Ok(CartSummary {
        count: view.count,
        total: view.total,
    })
}
