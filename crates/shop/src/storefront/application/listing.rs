//! One page of a product listing: conditions straight on the product table, one-to-many filters as `EXISTS`, the
//! allowlisted order with a stable tie-break, the total counted only when it is shown and not known yet (ADR PHP
//! `storefront_catalog-listing-query`).
// @aidlc-unit storefront
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-LW-005
// @aidlc-story US-LW-product-tag-filter
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-adr ADR-storefront-catalog-read-model

use std::time::Duration;

use gp247_core::compat_foundation::application::content_cache;
use laravel::db::{self, Expr, col};
use laravel::numeric::Decimal;
use laravel::time::civil::DateTime;

use crate::payment_request::application::digest::sha256_hex;
use crate::shop_admin::application::events::CATALOG_CACHE_GROUP;
use crate::storefront::domain::listing::SortKey;

/// How long a counted total is used as it is when nobody said that the catalog changed (products written by another
/// program). An older one is still shown, and counted again behind the page.
const TOTAL_FRESH: Duration = Duration::from_secs(60);
/// How old a total may be and still be shown, like the categories themselves.
const TOTAL_TTL: Duration = Duration::from_secs(600);
/// Product kind of group products (listed last when sorting by price).
const GROUP_KIND: i16 = 2;

/// What a listing page shows.
///
/// AI-DLC: unit storefront · story US-LW-005
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListingFilter {
    /// Categories (with their sub-categories) the products belong to.
    pub categories: Option<Vec<String>>,
    /// Tag the products carry.
    pub tag: Option<i32>,
    /// Brands of the products; an empty list matches nothing (unknown brand alias).
    pub brands: Option<Vec<String>>,
    /// Lowest list price, base currency.
    pub price_min: Option<Decimal>,
    /// Highest list price, base currency.
    pub price_max: Option<Decimal>,
    /// Products found by a keyword search; an empty list matches nothing.
    pub ids: Option<Vec<String>>,
    /// Escaped `ILIKE` pattern while the search index is not ready (name, keywords, description, SKU).
    pub like: Option<String>,
    /// Hide products with no stock.
    pub in_stock_only: bool,
    /// Shopper's order.
    pub sort: SortKey,
}

/// A page of product ids and the total.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListingPage {
    /// Ids of the page, in order.
    pub ids: Vec<String>,
    /// Products matching, all pages.
    pub total: u64,
}

/// Products a visitor of `store` may see: active, approved, with a text in `lang`, and in stock when `in_stock_only`.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub fn visible(store: &str, lang: &str, in_stock_only: bool) -> db::Builder {
    let lang = lang.to_string();
    let rows = db::table("gp247_shop_product")
        .filter(col("store_id").eq(store.to_string()))
        .filter(col("status").eq(1))
        .filter(col("approve").eq(1))
        .filter(db::raw!(
            "EXISTS (SELECT 1 FROM gp247_shop_product_description d WHERE d.product_id = gp247_shop_product.id AND d.lang = {lang})"
        ));
    if in_stock_only {
        rows.filter(db::raw!("COALESCE(stock, 0) > 0"))
    } else {
        rows
    }
}

/// Products of `store` matching `filter` (active, approved, with a text in `lang`).
fn matching(store: &str, lang: &str, filter: &ListingFilter) -> db::Builder {
    let lang = lang.to_string();
    let mut rows = visible(store, &lang, filter.in_stock_only).select([db::Selection::from(col("id"))]);
    if let Some(categories) = filter.categories.clone() {
        rows = rows.filter(db::raw!(
            "EXISTS (SELECT 1 FROM gp247_shop_product_category pc WHERE pc.product_id = gp247_shop_product.id AND pc.category_id IN ({...categories}))"
        ));
    }
    if let Some(tag) = filter.tag {
        rows = rows.filter(db::raw!(
            "EXISTS (SELECT 1 FROM gp247_shop_product_tag_pivot pt WHERE pt.product_id = gp247_shop_product.id AND pt.tag_id = {tag})"
        ));
    }
    rows = restricted(rows, "brand_id", filter.brands.clone());
    rows = restricted(rows, "id", filter.ids.clone());
    if let Some(min) = filter.price_min.as_ref().map(ToString::to_string) {
        rows = rows.filter(db::raw!("COALESCE(price, 0) >= {min}::numeric"));
    }
    if let Some(max) = filter.price_max.as_ref().map(ToString::to_string) {
        rows = rows.filter(db::raw!("COALESCE(price, 0) <= {max}::numeric"));
    }
    if let Some(pattern) = filter.like.clone() {
        let lang = lang.clone();
        rows = rows.filter(db::raw!(
            "(COALESCE(sku, '') ILIKE {pattern}::text ESCAPE '!' OR EXISTS (SELECT 1 FROM gp247_shop_product_description d
               WHERE d.product_id = gp247_shop_product.id AND d.lang = {lang}
                 AND (COALESCE(d.name, '') ILIKE {pattern}::text ESCAPE '!' OR COALESCE(d.keyword, '') ILIKE {pattern}::text ESCAPE '!'
                      OR COALESCE(d.description, '') ILIKE {pattern}::text ESCAPE '!')))"
        ));
    }
    rows
}

/// Rows whose `column` is one of `values`; an empty list matches nothing.
fn restricted(rows: db::Builder, column: &'static str, values: Option<Vec<String>>) -> db::Builder {
    match values {
        None => rows,
        Some(values) if values.is_empty() => rows.filter(db::raw!("1 = 0")),
        Some(values) => rows.filter(col(column).is_in(&values)),
    }
}

/// `rows` ordered by newest first, then by `column`, ascending.
///
/// WHY one piece of SQL: the listing indexes keep products without a date last, as MySQL does, and PostgreSQL uses them
/// only for a query that says so. The query builder has no word for it, and adds the direction after the SQL.
fn newest_then(rows: db::Builder, column: &'static str) -> db::Builder {
    let order = match column {
        "sort" => db::raw!("created_at DESC NULLS LAST, sort"),
        _ => db::raw!("created_at DESC NULLS LAST, id"),
    };
    rows.order_by(Expr::from(order).asc())
}

/// `rows` in the order of `sort`, ties by shop sort, newest, then id.
fn ordered(rows: db::Builder, sort: SortKey, lang: &str, now: DateTime) -> db::Builder {
    match sort {
        SortKey::Default => newest_then(rows.order_by(col("sort").asc()), "id"),
        SortKey::IdDesc => newest_then(rows, "sort").order_by(col("id").asc()),
        SortKey::IdAsc => rows
            .order_by(col("created_at").asc())
            .order_by(col("sort").asc())
            .order_by(col("id").asc()),
        SortKey::SoldDesc => newest_then(rows.order_by(col("sold").desc()).order_by(col("sort").asc()), "id"),
        SortKey::PriceAsc | SortKey::PriceDesc => {
            let (now, today) = (now.to_string(), now.date().to_string());
            let price = Expr::from(db::raw!(
                "COALESCE((SELECT pp.price_promotion FROM gp247_shop_product_promotion pp
                   WHERE pp.product_id = gp247_shop_product.id AND pp.status_promotion = 1
                     AND (pp.date_end IS NULL OR pp.date_end >= {today}::date)
                     AND (pp.date_start IS NULL OR pp.date_start <= {now}::timestamp)), price, 0)"
            ));
            let groups_last = Expr::from(db::raw!("CASE WHEN COALESCE(kind, 0) = {GROUP_KIND} THEN 1 ELSE 0 END"));
            let price = if sort == SortKey::PriceAsc {
                price.asc()
            } else {
                price.desc()
            };
            let rows = rows.order_by(groups_last.asc()).order_by(price);
            newest_then(rows.order_by(col("sort").asc()), "id")
        }
        SortKey::NameAsc => {
            let lang = lang.to_string();
            let name = Expr::from(db::raw!(
                "(SELECT d.name FROM gp247_shop_product_description d WHERE d.product_id = gp247_shop_product.id AND d.lang = {lang})"
            ));
            newest_then(rows.order_by(name.asc()).order_by(col("sort").asc()), "id")
        }
    }
}

/// Page `page` (from 1) of `per_page` products and the total.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub async fn page(
    store: &str,
    lang: &str,
    filter: &ListingFilter,
    page: u64,
    per_page: u64,
    now: DateTime,
) -> laravel::Result<ListingPage> {
    let rows = matching(store, lang, filter);
    let offset = page.saturating_sub(1).saturating_mul(per_page);
    let ids = ordered(rows.clone(), filter.sort, lang, now)
        .limit(per_page)
        .offset(offset)
        .pluck::<String>("id")
        .await?;
    let shown = offset.saturating_add(u64::try_from(ids.len()).unwrap_or(u64::MAX));
    // A page that is not full is the last one: nothing to count, unless it is empty because it is past the end.
    let full = shown >= offset.saturating_add(per_page);
    let past_the_end = ids.is_empty() && offset > 0;
    let total = if full || past_the_end {
        counted(rows, store, lang, filter)
            .await?
            .max(if full { shown } else { 0 })
    } else {
        shown
    };
    Ok(ListingPage { ids, total })
}

/// The first `limit` products of `store` in the newest-first order, without counting how many there are.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub async fn newest(store: &str, lang: &str, limit: u64, now: DateTime) -> laravel::Result<Vec<String>> {
    ordered(
        matching(store, lang, &ListingFilter::default()),
        SortKey::IdDesc,
        lang,
        now,
    )
    .limit(limit)
    .pluck::<String>("id")
    .await
}

/// How many products `rows` holds; for the plain listings of a shop the number is kept until the catalog changes.
async fn counted(rows: db::Builder, store: &str, lang: &str, filter: &ListingFilter) -> laravel::Result<u64> {
    let Some(name) = browsed(filter) else {
        return rows.count().await;
    };
    let key = format!("gp247:storefront:total:{store}:{lang}:{name}");
    content_cache::remember_flexible(
        &[CATALOG_CACHE_GROUP],
        &key,
        TOTAL_FRESH,
        TOTAL_TTL,
        move || async move { rows.count().await },
    )
    .await
}

/// Names the products a listing without a search, a price range, several brands or a stock filter shows; `None` for the
/// others: there are too many different searches, prices and mixes to keep, and every order can change what is in stock.
fn browsed(filter: &ListingFilter) -> Option<String> {
    let ListingFilter {
        categories,
        tag,
        brands,
        price_min: None,
        price_max: None,
        ids: None,
        like: None,
        in_stock_only: false,
        sort: _,
    } = filter
    else {
        return None;
    };
    // WHY one brand only: a visitor chooses them, and could name more mixes than any cache holds.
    if brands.as_ref().is_some_and(|brands| brands.len() > 1) {
        return None;
    }
    // WHY a digest: a category with many sub-categories would make a longer key than the cache table takes.
    Some(sha256_hex(&format!("{categories:?} {tag:?} {brands:?}")))
}

/// The ids of `candidates` (a ranked search result) that pass `filter`, in the candidates' order.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn keep_matching(
    store: &str,
    lang: &str,
    filter: &ListingFilter,
    candidates: &[String],
) -> laravel::Result<Vec<String>> {
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    let narrowed = ListingFilter {
        ids: Some(candidates.to_vec()),
        ..filter.clone()
    };
    let found: std::collections::HashSet<String> = matching(store, lang, &narrowed)
        .pluck::<String>("id")
        .await?
        .into_iter()
        .collect();
    Ok(candidates.iter().filter(|id| found.contains(*id)).cloned().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_total_is_kept_under_what_the_listing_shows_not_how_it_is_sorted() {
        let shirts = ListingFilter {
            categories: Some(vec!["shirts".into()]),
            ..ListingFilter::default()
        };
        let sorted = ListingFilter {
            sort: SortKey::NameAsc,
            ..shirts.clone()
        };
        assert_eq!(browsed(&shirts), browsed(&sorted));
        assert_ne!(browsed(&shirts), browsed(&ListingFilter::default()));
        let as_brand = ListingFilter {
            brands: Some(vec!["shirts".into()]),
            ..ListingFilter::default()
        };
        assert_ne!(browsed(&shirts), browsed(&as_brand));
    }

    #[test]
    fn the_total_of_a_search_a_price_range_or_the_stock_is_not_kept() {
        let plain = ListingFilter::default();
        for filter in [
            ListingFilter {
                like: Some("%mug%".into()),
                ..plain.clone()
            },
            ListingFilter {
                ids: Some(vec!["PRD-1".into()]),
                ..plain.clone()
            },
            ListingFilter {
                price_min: Some(Decimal::from(5)),
                ..plain.clone()
            },
            ListingFilter {
                price_max: Some(Decimal::from(5)),
                ..plain.clone()
            },
            ListingFilter {
                in_stock_only: true,
                ..plain.clone()
            },
        ] {
            assert_eq!(browsed(&filter), None, "{filter:?}");
        }
    }
}
