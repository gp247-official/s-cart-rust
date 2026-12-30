//! Sitemap sources of the shop: active products (approved), categories and brands of the store, without `noindex`
//! content nor excluded aliases — counted and listed by the same filter (PHP counted excluded aliases; brands were
//! missing from the PHP sitemap: Logical Design seo §21 #1, #3).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-adr ADR-seo-sitemap-build

use gp247_front::seo::application::registry::{SeoFuture, SitemapItem, SitemapQuery, SitemapSource};
use laravel::db;

use crate::storefront::infrastructure::routes::{brand_route_url, category_route_url, product_route_url};

/// Which catalog table a source lists.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogSitemap {
    /// Products (`product.detail`).
    Products,
    /// Categories (`category.detail`).
    Categories,
    /// Brands (`brand.detail`).
    Brands,
}

/// A catalog row.
#[derive(Debug, db::FromRow)]
struct Row {
    id: String,
    alias: String,
    lastmod: Option<String>,
}

/// The excluded aliases as one alternation and whether there are any (an empty list excludes nothing).
fn exclusion(query: &SitemapQuery) -> (bool, String) {
    if query.excluded.is_empty() {
        (false, "^$".to_string())
    } else {
        (
            true,
            query
                .excluded
                .iter()
                .map(|re| format!("({re})"))
                .collect::<Vec<_>>()
                .join("|"),
        )
    }
}

impl CatalogSitemap {
    /// Route URL of `alias`.
    fn url(self, alias: &str) -> String {
        match self {
            Self::Products => product_route_url(alias),
            Self::Categories => category_route_url(alias),
            Self::Brands => brand_route_url(alias),
        }
    }

    /// `priority` of the entries.
    const fn priority(self) -> &'static str {
        match self {
            Self::Products => "0.7",
            Self::Categories | Self::Brands => "0.6",
        }
    }

    /// Number of rows.
    async fn count_rows(self, query: &SitemapQuery) -> laravel::Result<u64> {
        let store = query.store.as_str();
        let (exclude, pattern) = exclusion(query);
        let rows: Vec<i64> = match self {
            Self::Products => {
                db::query!(
                    "SELECT COUNT(*) FROM gp247_shop_product c
                 WHERE c.store_id = {store} AND c.status = 1 AND c.approve = 1
                   AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                   WHERE m.type = 'product' AND m.noindex = 1 AND m.content_id = c.id)
                   AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)"
                )
                .select_as::<i64>()
                .await?
            }
            Self::Categories => {
                db::query!(
                    "SELECT COUNT(*) FROM gp247_shop_category c
                 WHERE c.store_id = {store} AND c.status = 1
                   AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                   WHERE m.type = 'category' AND m.noindex = 1 AND m.content_id = c.id)
                   AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)"
                )
                .select_as::<i64>()
                .await?
            }
            Self::Brands => {
                db::query!(
                    "SELECT COUNT(*) FROM gp247_shop_brand c
                 WHERE c.store_id = {store} AND c.status = 1
                   AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                   WHERE m.type = 'brand' AND m.noindex = 1 AND m.content_id = c.id)
                   AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)"
                )
                .select_as::<i64>()
                .await?
            }
        };
        Ok(u64::try_from(rows.first().copied().unwrap_or(0)).unwrap_or(0))
    }

    /// Rows with an id above `after`, from `offset`, at most `limit`.
    async fn rows(self, query: &SitemapQuery, after: &str, offset: u64, limit: u64) -> laravel::Result<Vec<Row>> {
        let store = query.store.as_str();
        let (exclude, pattern) = exclusion(query);
        let (offset, limit) = (
            i64::try_from(offset).unwrap_or(i64::MAX),
            i64::try_from(limit).unwrap_or(i64::MAX),
        );
        match self {
            Self::Products => {
                db::query!(
                    "SELECT c.id, c.alias, to_char(c.updated_at, 'YYYY-MM-DD') AS lastmod FROM gp247_shop_product c
                     WHERE c.store_id = {store} AND c.status = 1 AND c.approve = 1 AND c.id > {after}
                       AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                       WHERE m.type = 'product' AND m.noindex = 1 AND m.content_id = c.id)
                       AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)
                     ORDER BY c.id LIMIT {limit} OFFSET {offset}"
                )
                .select_as::<Row>()
                .await
            }
            Self::Categories => {
                db::query!(
                    "SELECT c.id, c.alias, to_char(c.updated_at, 'YYYY-MM-DD') AS lastmod FROM gp247_shop_category c
                     WHERE c.store_id = {store} AND c.status = 1 AND c.id > {after}
                       AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                       WHERE m.type = 'category' AND m.noindex = 1 AND m.content_id = c.id)
                       AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)
                     ORDER BY c.id LIMIT {limit} OFFSET {offset}"
                )
                .select_as::<Row>()
                .await
            }
            Self::Brands => {
                db::query!(
                    "SELECT c.id, c.alias, to_char(c.updated_at, 'YYYY-MM-DD') AS lastmod FROM gp247_shop_brand c
                     WHERE c.store_id = {store} AND c.status = 1 AND c.id > {after}
                       AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                       WHERE m.type = 'brand' AND m.noindex = 1 AND m.content_id = c.id)
                       AND NOT ({exclude}::boolean AND c.alias ~ {pattern}::text)
                     ORDER BY c.id LIMIT {limit} OFFSET {offset}"
                )
                .select_as::<Row>()
                .await
            }
        }
    }
}

impl SitemapSource for CatalogSitemap {
    fn count<'a>(&'a self, query: &'a SitemapQuery) -> SeoFuture<'a, u64> {
        Box::pin(self.count_rows(query))
    }

    fn batch<'a>(
        &'a self,
        query: &'a SitemapQuery,
        after: Option<&'a str>,
        skip: u64,
        limit: u64,
    ) -> SeoFuture<'a, Vec<SitemapItem>> {
        Box::pin(async move {
            let offset = if after.is_some() { 0 } else { skip };
            let rows = self.rows(query, after.unwrap_or_default(), offset, limit).await?;
            Ok(rows
                .into_iter()
                .map(|row| SitemapItem {
                    url: self.url(&row.alias),
                    key: row.id,
                    alias: row.alias,
                    localized: true,
                    suffixed: true,
                    lastmod: row.lastmod,
                    changefreq: Some("weekly".to_string()),
                    priority: Some(self.priority().to_string()),
                })
                .collect())
        })
    }
}
