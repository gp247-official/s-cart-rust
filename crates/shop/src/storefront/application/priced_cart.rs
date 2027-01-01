//! The cart of a store read with everything its price depends on: the product as it is sold now, the chosen options with
//! their add-on prices, the tax and the sale rules. The cart page, every checkout step and the order read the same
//! lines, so a price is never carried from one page to the next (ADR-storefront-checkout-quote-money decision 2).
// @aidlc-unit storefront
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-attribute-slug-order
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-adr ADR-storefront-checkout-quote-money
// @aidlc-adr ADR-storefront-effective-price-and-cart-line

use std::collections::{BTreeMap, HashMap};

use gp247_core::kernel::{Currency, Locale, StoreId, round_half_away};
use laravel::db;
use laravel::numeric::Decimal;
use serde::{Deserialize, Serialize};

use super::catalog_read::{CardContext, CatalogUrls, ProductCard, cards, catalog_now};
use super::display_currency::shown;
use super::settings::StorefrontSettings;
use crate::shop_admin::application::order::settings::OrderSettings;
use crate::shop_admin::domain::order::money::places_of;
use crate::shop_shipping::domain::item::is_shipped;
use crate::storefront::domain::cart::{Cart, CartLine, check_quantity};
use crate::storefront::domain::quote::{Quote, QuoteLine, amount_text, quote};

/// A chosen option with its add-on price.
///
/// AI-DLC: unit storefront · story US-LW-attribute-slug-order
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PricedOption {
    /// Attribute group id.
    pub group_id: String,
    /// Attribute group name.
    pub group: String,
    /// Option name.
    pub name: String,
    /// Add-on price, base currency.
    pub add_price: Decimal,
    /// Slug naming the variant.
    pub slug: String,
}

/// A line of the cart with its price now.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone)]
pub struct PricedLine {
    /// Line key.
    pub key: String,
    /// The line as the cart keeps it.
    pub line: CartLine,
    /// The product as it is sold now.
    pub card: ProductCard,
    /// Chosen options.
    pub options: Vec<PricedOption>,
    /// Price of one unit with its options, base currency.
    pub base_price: Decimal,
    /// Tax rate in percent.
    pub tax_rate: Decimal,
    /// Smallest quantity sold.
    pub minimum: Decimal,
    /// Units in stock.
    pub stock: Decimal,
    /// Whether it is delivered (a download is not).
    pub shipped: bool,
}

/// Why a line cannot be ordered now.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineBlock {
    /// The product, or a chosen option, is no longer sold.
    Gone,
    /// It cannot be bought now (no price, not yet available, sold out).
    NotForSale,
    /// The quantity is not one the store sells.
    Quantity,
    /// Fewer than the smallest quantity sold.
    BelowMinimum(Decimal),
    /// More than the stock.
    OverStock,
}

/// A line that cannot be ordered: the product it names and why.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedLine {
    /// Line key.
    pub key: String,
    /// Name of the product (its id when it has none left).
    pub name: String,
    /// Why.
    pub reason: LineBlock,
}

/// The lines of one store with their prices.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, Default)]
pub struct PricedCart {
    /// Lines that are still sold, in cart order.
    pub lines: Vec<PricedLine>,
    /// Keys of lines no longer sold as they are (the product or a chosen option is gone, or a new one must be chosen).
    pub gone: Vec<String>,
    /// Those of `gone` whose product is still there and asks for an option again.
    pub unanswered: Vec<String>,
}

impl PricedCart {
    /// Quote of the lines in `currency` with the shipping fee `shipping` (in that currency).
    ///
    /// AI-DLC: unit storefront · story US-LW-order-money-currency-precision
    pub fn quote(&self, currency: &Currency, shipping: &Decimal) -> Quote {
        let lines: Vec<QuoteLine> = self
            .lines
            .iter()
            .map(|priced| QuoteLine {
                base_price: priced.base_price.clone(),
                qty: priced.line.qty.clone(),
                tax_rate: priced.tax_rate.clone(),
            })
            .collect();
        quote(&lines, currency, shipping)
    }

    /// Total quantity.
    pub fn count(&self) -> Decimal {
        self.lines.iter().map(|priced| priced.line.qty.clone()).sum()
    }

    /// Whether anything has to be delivered.
    ///
    /// AI-DLC: unit storefront · story US-LW-006
    pub fn needs_shipping(&self) -> bool {
        self.lines.iter().any(|priced| priced.shipped)
    }

    /// The lines as pages show them, priced by `quoted` in `currency`; without any amount unless `priced` (the store hides its
    /// prices, and lines may be in the cart from before).
    ///
    /// AI-DLC: unit storefront · story US-LW-004
    pub fn views(&self, quoted: &Quote, currency: &Currency, priced: bool) -> Vec<CartItemView> {
        let printed = |amount: &Decimal| {
            if priced {
                amount_text(currency, amount)
            } else {
                String::new()
            }
        };
        self.lines
            .iter()
            .zip(&quoted.lines)
            .map(|(line, figures)| CartItemView {
                key: line.key.clone(),
                id: line.card.id.clone(),
                sku: line.card.sku.clone(),
                name: line.card.name.clone(),
                url: line.card.url.clone(),
                image_url: line.card.thumb_url.clone(),
                qty: line.line.qty.normalized().to_string(),
                price: printed(&figures.price),
                subtotal: printed(&figures.amount),
                options: line
                    .options
                    .iter()
                    .map(|option| OptionView {
                        group: option.group.clone(),
                        value: option.name.clone(),
                        add_price: if priced {
                            shown(currency, &option.add_price)
                        } else {
                            "0".to_owned()
                        },
                        slug: option.slug.clone(),
                    })
                    .collect(),
            })
            .collect()
    }

    /// The lines that cannot be ordered now in `currency`, with the stock rules of `settings`.
    ///
    /// AI-DLC: unit storefront · story US-LW-cart-qty-positive
    pub fn blocked(&self, settings: &StorefrontSettings, currency: &Currency) -> Vec<BlockedLine> {
        let mut wanted: HashMap<&str, Decimal> = HashMap::new();
        for priced in &self.lines {
            *wanted
                .entry(priced.line.product_id.as_str())
                .or_insert_with(|| Decimal::from(0)) += &priced.line.qty;
        }
        self.lines
            .iter()
            .filter_map(|priced| {
                let qty = &priced.line.qty;
                let all = wanted.get(priced.line.product_id.as_str()).unwrap_or(qty);
                // WHY refused: a price too small for the currency shown would come out as nothing, and be given away.
                let vanishes = priced.base_price > Decimal::from(0)
                    && round_half_away(&currency.convert(&priced.base_price), places_of(currency.precision))
                        <= Decimal::from(0);
                let reason = if !priced.card.allow_sale || vanishes {
                    LineBlock::NotForSale
                } else if check_quantity(qty, settings.decimal_quantities).is_err() {
                    LineBlock::Quantity
                } else if *all < priced.minimum {
                    // WHY over every line: two variants of a product reach its minimum together, as they share its stock.
                    LineBlock::BelowMinimum(priced.minimum.clone())
                } else if settings.sale.enforces_stock(all) && *all > priced.stock {
                    LineBlock::OverStock
                } else {
                    return None;
                };
                Some(BlockedLine {
                    key: priced.key.clone(),
                    name: priced.card.name.clone(),
                    reason,
                })
            })
            .collect()
    }
}

/// A chosen option as pages show it.
///
/// AI-DLC: unit storefront · story US-LW-attribute-slug-order
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptionView {
    /// Attribute group name.
    pub group: String,
    /// Option name.
    pub value: String,
    /// Add-on price, display currency; zero where the store hides its prices.
    #[serde(default)]
    pub add_price: String,
    /// Slug naming the variant.
    #[serde(default)]
    pub slug: String,
}

/// A cart line as pages show it (data map `cart.items[]`, `cartItem[]`).
///
/// AI-DLC: unit storefront · story US-LW-004
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CartItemView {
    /// Line key (form value of update / remove).
    pub key: String,
    /// Product id.
    pub id: String,
    /// SKU.
    pub sku: String,
    /// Product name.
    pub name: String,
    /// Product page URL.
    pub url: String,
    /// Image path.
    pub image_url: String,
    /// Quantity.
    pub qty: String,
    /// Unit price with options, display currency; blank where the store hides its prices.
    pub price: String,
    /// Line total, display currency; blank like the price.
    pub subtotal: String,
    /// Chosen options.
    pub options: Vec<OptionView>,
}

/// What the sale rules read of a product besides its card.
#[derive(Debug, Clone, db::FromRow)]
struct RuleRow {
    id: String,
    tax_id: String,
    minimum: Decimal,
    stock: Decimal,
    product_type: String,
}

/// Reads the lines of `cart` that belong to `store`, with their prices now.
///
/// # Errors
///
/// Database or configuration failures.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
pub async fn price_cart(
    cart: &Cart,
    store: &StoreId,
    locale: &Locale,
    currency: &Currency,
    settings: &StorefrontSettings,
    urls: &dyn CatalogUrls,
) -> laravel::Result<PricedCart> {
    let own: Vec<(&String, &CartLine)> = cart
        .lines
        .iter()
        // WHY: a line of another store stays for that store's pages and its own checkout.
        .filter(|(_, line)| line.store_id == store.as_str())
        .collect();
    if own.is_empty() {
        return Ok(PricedCart::default());
    }
    let ids: Vec<String> = own.iter().map(|(_, line)| line.product_id.clone()).collect();
    let context = CardContext {
        store,
        locale,
        currency,
        settings,
        urls,
        now: catalog_now(),
        marks: &super::product_lists::NO_MARKS,
    };
    let products: HashMap<String, ProductCard> = cards(&context, &ids)
        .await?
        .into_iter()
        .map(|card| (card.id.clone(), card))
        .collect();
    let rules = rules_of(&ids).await?;
    let groups = groups_of(&ids).await?;
    let options = options_of(own.iter().flat_map(|(_, line)| line.options.values())).await?;
    let taxes = OrderSettings::load(store).await?.tax_rates().await?;
    let mut priced = PricedCart::default();
    for (key, line) in own {
        let chosen: Option<Vec<PricedOption>> = line
            .options
            .values()
            .map(|id| {
                options
                    .get(id)
                    .cloned()
                    .filter(|(product, _)| *product == line.product_id)
                    .map(|(_, o)| o)
            })
            .collect();
        // WHY asked again: the shop may have added sizes since the product went into the cart, and a size may cost more.
        let answered = groups
            .iter()
            .filter(|(product, _)| *product == line.product_id)
            .all(|(_, group)| line.options.contains_key(group));
        let chosen = chosen.filter(|_| answered);
        let (Some(card), Some(rule), Some(chosen)) =
            (products.get(&line.product_id), rules.get(&line.product_id), chosen)
        else {
            // WHY also for one missing option: the line would be priced without its add-on.
            if products.contains_key(&line.product_id) {
                priced.unanswered.push(key.clone());
            }
            priced.gone.push(key.clone());
            continue;
        };
        let base_price = chosen
            .iter()
            .fold(card.base_final.clone(), |sum, option| sum + &option.add_price);
        priced.lines.push(PricedLine {
            key: key.clone(),
            line: line.clone(),
            card: card.clone(),
            options: chosen,
            base_price,
            tax_rate: taxes.get(&rule.tax_id).cloned().unwrap_or_else(|| Decimal::from(0)),
            minimum: rule.minimum.clone(),
            stock: rule.stock.clone(),
            shipped: is_shipped(&rule.product_type),
        });
    }
    Ok(priced)
}

/// Names of the products of the lines `keys` of `cart`, for telling the shopper what is gone.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-cart-qty-positive
pub async fn names_of(cart: &Cart, keys: &[String], locale: &Locale) -> laravel::Result<Vec<BlockedLine>> {
    let ids: Vec<String> = keys
        .iter()
        .filter_map(|key| cart.lines.get(key).map(|line| line.product_id.clone()))
        .collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let lang = locale.as_str();
    let rows: Vec<(String, String)> = db::query!(
        "SELECT DISTINCT ON (product_id) product_id, name FROM gp247_shop_product_description
         WHERE product_id IN ({...ids}) ORDER BY product_id, (lang = {lang}::text) DESC, lang"
    )
    .select_as()
    .await?;
    let names: HashMap<String, String> = rows.into_iter().collect();
    Ok(keys
        .iter()
        .filter_map(|key| {
            let id = &cart.lines.get(key)?.product_id;
            Some(BlockedLine {
                key: key.clone(),
                name: names.get(id).cloned().unwrap_or_else(|| id.clone()),
                reason: LineBlock::Gone,
            })
        })
        .collect())
}

/// Tax, minimum, stock and type of products `ids`.
async fn rules_of(ids: &[String]) -> laravel::Result<HashMap<String, RuleRow>> {
    let ids = ids.to_vec();
    let rows = db::query!(
        "SELECT id, COALESCE(tax_id, '') AS tax_id, COALESCE(minimum, 0) AS minimum, COALESCE(stock, 0) AS stock,
                COALESCE(product_type, '') AS product_type
         FROM gp247_shop_product WHERE id IN ({...ids})"
    )
    .select_as::<RuleRow>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

/// Attribute groups the products `ids` offer now, as `(product, group)`: one option of each must be chosen.
async fn groups_of(ids: &[String]) -> laravel::Result<Vec<(String, String)>> {
    let ids = ids.to_vec();
    db::query!(
        "SELECT DISTINCT a.product_id, a.attribute_group_id::text FROM gp247_shop_product_attribute a
         JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id AND g.status = 1
         WHERE a.product_id IN ({...ids}) AND a.status = 1"
    )
    .select_as::<(String, String)>()
    .await
}

/// Active options among `ids`, each with the product it belongs to.
async fn options_of<'a>(
    ids: impl Iterator<Item = &'a String>,
) -> laravel::Result<BTreeMap<String, (String, PricedOption)>> {
    let ids: Vec<i64> = ids.filter_map(|id| id.parse::<i64>().ok()).collect();
    if ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<(String, String, String, String, String, Decimal, String)> = db::query!(
        "SELECT a.product_id, a.id::text, a.attribute_group_id::text, g.name, a.name, COALESCE(a.add_price, 0), COALESCE(a.slug, '')
         FROM gp247_shop_product_attribute a
         JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id AND g.status = 1
         WHERE a.id IN ({...ids}) AND a.status = 1"
    )
    .select_as()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(product, id, group_id, group, name, add_price, slug)| {
            let option = PricedOption {
                group_id,
                group,
                name,
                add_price,
                slug,
            };
            (id, (product, option))
        })
        .collect())
}
