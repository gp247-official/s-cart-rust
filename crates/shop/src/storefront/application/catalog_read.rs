//! Read model of product cards and the product page: one query per kind of data for a whole page of products
//! (products, promotions, brands, attribute presence), whatever the number of cards — no query per card.
// @aidlc-unit storefront
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-product-vendor-label
// @aidlc-adr ADR-storefront-catalog-read-model

use std::collections::{HashMap, HashSet};

use gp247_core::kernel::{Currency, Locale, StoreId};
use laravel::db;
use laravel::numeric::Decimal;
use laravel::time::civil::DateTime;
use serde::Serialize;

use super::display_currency::shown;
use super::product_lists::ListMarks;
use super::settings::StorefrontSettings;
use crate::compat_foundation::domain::stock_policy::{ProductForSale, ProductKind, is_for_sale};
use crate::storefront::domain::effective_price::{ProductPrice, Promotion};

/// URLs of catalog pages, built by the routes of the storefront.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub trait CatalogUrls: Send + Sync {
    /// Product page of `alias`.
    fn product(&self, alias: &str) -> String;
    /// Category page of `alias`.
    fn category(&self, alias: &str) -> String;
    /// Brand page of `alias`.
    fn brand(&self, alias: &str) -> String;
    /// Page of the products that carry tag `alias`.
    fn tag(&self, alias: &str) -> String;
}

/// A named link (brand, category of a card).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NamedLink {
    /// Name.
    pub name: String,
    /// URL.
    pub url: String,
}

/// A product card (data map `products.items[]`, `product`, `productRelation[]`).
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProductCard {
    /// Id.
    pub id: String,
    /// Name in the page language.
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Product page URL.
    pub url: String,
    /// Image path.
    pub image_url: String,
    /// Thumbnail path (the image; resizing belongs to the media service).
    pub thumb_url: String,
    /// SKU.
    pub sku: String,
    /// List price in the display currency.
    pub price: String,
    /// Price charged before attributes, in the display currency.
    pub price_final: String,
    /// List price shown struck through, when it differs.
    pub price_old: Option<String>,
    /// Percent off the list price (0 when none).
    pub percent_discount: i64,
    /// Whether the product can be bought now.
    pub allow_sale: bool,
    /// Short description.
    pub description: String,
    /// Stock.
    pub stock: String,
    /// Whether the product has options to choose before buying (cards link to the page instead of adding).
    pub has_options: bool,
    /// Brand, when the product has an active one.
    pub brand: Option<NamedLink>,
    /// Whether the product is in the shopper's wish list.
    pub in_wishlist: bool,
    /// Whether the product is in the shopper's comparison list.
    pub in_compare: bool,
    /// Final price in the base currency (cart and events convert it themselves).
    #[serde(skip)]
    pub base_final: Decimal,
}

/// A product row of the page language.
#[derive(Debug, Clone, db::FromRow)]
struct ProductRow {
    id: String,
    sku: String,
    alias: String,
    image: String,
    price: String,
    stock: String,
    kind: i16,
    status: i16,
    brand_id: String,
    date_available: String,
    name: String,
    description: String,
}

/// A promotion row.
#[derive(Debug, Clone, db::FromRow)]
struct PromotionRow {
    product_id: String,
    price: String,
    status: i32,
    starts: String,
    ends: String,
}

/// A brand row.
#[derive(Debug, Clone, db::FromRow)]
struct BrandRow {
    id: String,
    name: String,
    alias: String,
}

/// What a page needs to turn rows into cards.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub struct CardContext<'a> {
    /// Store of the page.
    pub store: &'a StoreId,
    /// Language of the page.
    pub locale: &'a Locale,
    /// Display currency.
    pub currency: &'a Currency,
    /// Settings of the store.
    pub settings: &'a StorefrontSettings,
    /// URL builder.
    pub urls: &'a dyn CatalogUrls,
    /// Current time (app time zone).
    pub now: DateTime,
    /// Products in the shopper's lists, marked on the cards.
    pub marks: &'a ListMarks,
}

/// Cards of `ids` in the order given; products of another store, switched off, not approved or without a text in
/// the page language are left out.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub async fn cards(context: &CardContext<'_>, ids: &[String]) -> laravel::Result<Vec<ProductCard>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (store, lang) = (context.store.as_str(), context.locale.as_str());
    let ids = ids.to_vec();
    let rows = db::query!(
        "SELECT p.id, COALESCE(p.sku, '') AS sku, p.alias, COALESCE(p.image, '') AS image,
                COALESCE(p.price, 0)::text AS price, COALESCE(p.stock, 0)::text AS stock, COALESCE(p.kind, 0) AS kind,
                p.status, COALESCE(p.brand_id, '') AS brand_id, COALESCE(p.date_available::text, '') AS date_available,
                COALESCE(d.name, '') AS name, COALESCE(d.description, '') AS description
         FROM gp247_shop_product p
         JOIN gp247_shop_product_description d ON d.product_id = p.id AND d.lang = {lang}
         WHERE p.id IN ({...ids}) AND p.store_id = {store} AND p.status = 1 AND p.approve = 1"
    )
    .select_as::<ProductRow>()
    .await?;
    let found: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
    let promotions = promotions(&found).await?;
    let brands = brands(store, &rows).await?;
    let with_options = with_options(&found).await?;
    let by_id: HashMap<&str, &ProductRow> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
    Ok(ids
        .iter()
        .filter_map(|id| by_id.get(id.as_str()))
        .map(|row| {
            card(
                context,
                row,
                promotions.get(&row.id),
                &brands,
                with_options.contains(&row.id),
            )
        })
        .collect())
}

/// One card.
fn card(
    context: &CardContext<'_>,
    row: &ProductRow,
    promotion: Option<&Promotion>,
    brands: &HashMap<String, BrandRow>,
    has_options: bool,
) -> ProductCard {
    let list: Decimal = row.price.parse().unwrap_or_else(|_| Decimal::from(0));
    let stock: Decimal = row.stock.parse().unwrap_or_else(|_| Decimal::from(0));
    let price = ProductPrice::at(list.clone(), promotion, context.now);
    let for_sale = ProductForSale {
        active: row.status == 1,
        stock: stock.clone(),
        kind: ProductKind::from_stored(row.kind),
        available_from: parse_time(&row.date_available),
    };
    let currency = context.currency;
    // WHY blank here, for every page at once: a shop that hides its prices gives them on request, and a page, its data for
    // search engines or a tracking event would give them away.
    let priced = context.settings.sale.show_price;
    let printed = |amount: &Decimal| if priced { shown(currency, amount) } else { String::new() };
    ProductCard {
        id: row.id.clone(),
        name: row.name.clone(),
        alias: row.alias.clone(),
        url: context.urls.product(&row.alias),
        image_url: row.image.clone(),
        thumb_url: row.image.clone(),
        sku: row.sku.clone(),
        price: printed(&list),
        price_final: printed(&price.final_price),
        price_old: price.old_price().filter(|_| priced).map(|old| shown(currency, &old)),
        percent_discount: price.percent_off().filter(|_| priced).unwrap_or(0),
        allow_sale: is_for_sale(&context.settings.sale, &for_sale, context.now),
        description: row.description.clone(),
        stock: stock.to_string(),
        has_options,
        brand: brands.get(&row.brand_id).map(|brand| NamedLink {
            name: brand.name.clone(),
            url: context.urls.brand(&brand.alias),
        }),
        in_wishlist: context.marks.wishlist.contains(&row.id),
        in_compare: context.marks.compare.contains(&row.id),
        base_final: price.final_price,
    }
}

/// Promotions of the products `ids`, running or not.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
pub async fn promotions(ids: &[String]) -> laravel::Result<HashMap<String, Promotion>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = ids.to_vec();
    let rows = db::query!(
        "SELECT product_id, price_promotion::text AS price, COALESCE(status_promotion, 0) AS status,
                COALESCE(to_char(date_start, 'YYYY-MM-DD\"T\"HH24:MI:SS'), '') AS starts,
                COALESCE(to_char(date_end, 'YYYY-MM-DD\"T\"HH24:MI:SS'), '') AS ends
         FROM gp247_shop_product_promotion WHERE product_id IN ({...ids})"
    )
    .select_as::<PromotionRow>()
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let price = row.price.parse().ok()?;
            Some((
                row.product_id,
                Promotion {
                    price,
                    status: row.status,
                    starts: parse_time(&row.starts),
                    ends: parse_time(&row.ends),
                },
            ))
        })
        .collect())
}

/// Active brands of the rows' products.
async fn brands(store: &str, rows: &[ProductRow]) -> laravel::Result<HashMap<String, BrandRow>> {
    let ids: Vec<String> = rows
        .iter()
        .map(|row| row.brand_id.clone())
        .filter(|id| !id.is_empty())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = db::query!(
        "SELECT id, COALESCE(name, '') AS name, alias FROM gp247_shop_brand WHERE id IN ({...ids}) AND status = 1 AND store_id = {store}"
    )
    .select_as::<BrandRow>()
    .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

/// Products among `ids` that have active attribute options.
async fn with_options(ids: &[String]) -> laravel::Result<HashSet<String>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let ids = ids.to_vec();
    let found = db::query!(
        "SELECT DISTINCT product_id FROM gp247_shop_product_attribute WHERE product_id IN ({...ids}) AND status = 1"
    )
    .select_as::<String>()
    .await?;
    Ok(found.into_iter().collect())
}

/// A database time or date written as text; empty or malformed → `None`.
pub fn parse_time(text: &str) -> Option<DateTime> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<DateTime>()
        .ok()
        .or_else(|| format!("{text}T00:00:00").parse::<DateTime>().ok())
}

/// The current time as the catalog compares it (UTC, the application time zone).
pub fn catalog_now() -> DateTime {
    laravel::now().datetime()
}

#[cfg(test)]
mod tests {
    use super::parse_time;

    #[test]
    fn database_times_and_dates_parse() {
        assert!(parse_time("2026-12-09T10:00:00").is_some());
        assert!(parse_time("2026-12-09").is_some());
        assert!(parse_time("").is_none());
        assert!(parse_time("soon").is_none());
    }
}
