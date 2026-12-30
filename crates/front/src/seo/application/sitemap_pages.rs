//! Sitemap source `pages` of the front: the home page first, then the store's active CMS pages that are not
//! `noindex` nor excluded by alias, by id (PHP `SitemapBuilder` home + page entries).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-store-single-owner-sitemap
// @aidlc-adr ADR-seo-sitemap-build

use laravel::db;

use super::registry::{SeoFuture, SitemapItem, SitemapQuery, SitemapSource};
use crate::storefront::infrastructure::routes::page_url;

/// The home page and CMS pages of a store.
///
/// AI-DLC: unit seo · story US-SEO-004
pub struct PageSitemap;

/// A page row.
#[derive(Debug, db::FromRow)]
struct PageRow {
    id: String,
    alias: String,
    lastmod: Option<String>,
}

impl SitemapSource for PageSitemap {
    fn count<'a>(&'a self, query: &'a SitemapQuery) -> SeoFuture<'a, u64> {
        Box::pin(async move {
            let store = query.store.as_str();
            let rows: Vec<i64> = if query.excluded.is_empty() {
                db::query!(
                    "SELECT COUNT(*) FROM gp247_front_page p
                     WHERE p.store_id = {store} AND p.status = 1
                       AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                       WHERE m.type = 'page' AND m.noindex = 1 AND m.content_id = p.id)"
                )
                .select_as::<i64>()
                .await?
            } else {
                let excluded = &query.excluded;
                db::query!(
                    "SELECT COUNT(*) FROM gp247_front_page p
                     WHERE p.store_id = {store} AND p.status = 1
                       AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                                       WHERE m.type = 'page' AND m.noindex = 1 AND m.content_id = p.id)
                       AND NOT (p.alias ~ ANY (ARRAY[{...excluded}]::text[]))"
                )
                .select_as::<i64>()
                .await?
            };
            let pages = u64::try_from(rows.first().copied().unwrap_or(0)).unwrap_or(0);
            Ok(pages + 1)
        })
    }

    fn batch<'a>(
        &'a self,
        query: &'a SitemapQuery,
        after: Option<&'a str>,
        skip: u64,
        limit: u64,
    ) -> SeoFuture<'a, Vec<SitemapItem>> {
        Box::pin(async move {
            let mut items = Vec::new();
            let mut limit = limit;
            let mut offset = skip;
            if after.is_none() {
                if skip == 0 {
                    items.push(home());
                    limit = limit.saturating_sub(1);
                } else {
                    offset = skip - 1;
                }
            }
            if limit == 0 {
                return Ok(items);
            }
            let rows = pages(
                query,
                after.unwrap_or_default(),
                if after.is_some() { 0 } else { offset },
                limit,
            )
            .await?;
            items.extend(rows.into_iter().map(|row| SitemapItem {
                url: page_url(&row.alias).unwrap_or_default(),
                key: row.id,
                alias: row.alias,
                localized: true,
                suffixed: true,
                lastmod: row.lastmod,
                changefreq: Some("weekly".to_string()),
                priority: Some("0.8".to_string()),
            }));
            Ok(items)
        })
    }
}

/// The home page entry.
fn home() -> SitemapItem {
    SitemapItem {
        key: String::new(),
        alias: String::new(),
        url: laravel::url::to("/"),
        localized: true,
        suffixed: false,
        lastmod: None,
        changefreq: Some("daily".to_string()),
        priority: Some("1.0".to_string()),
    }
}

/// Pages with an id above `after`, from `offset`, at most `limit`.
async fn pages(query: &SitemapQuery, after: &str, offset: u64, limit: u64) -> laravel::Result<Vec<PageRow>> {
    let store = query.store.as_str();
    let (offset, limit) = (
        i64::try_from(offset).unwrap_or(i64::MAX),
        i64::try_from(limit).unwrap_or(i64::MAX),
    );
    if query.excluded.is_empty() {
        db::query!(
            "SELECT p.id, p.alias, to_char(p.updated_at, 'YYYY-MM-DD') AS lastmod FROM gp247_front_page p
             WHERE p.store_id = {store} AND p.status = 1 AND p.id > {after}
               AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                               WHERE m.type = 'page' AND m.noindex = 1 AND m.content_id = p.id)
             ORDER BY p.id LIMIT {limit} OFFSET {offset}"
        )
        .select_as::<PageRow>()
        .await
    } else {
        let excluded = &query.excluded;
        db::query!(
            "SELECT p.id, p.alias, to_char(p.updated_at, 'YYYY-MM-DD') AS lastmod FROM gp247_front_page p
             WHERE p.store_id = {store} AND p.status = 1 AND p.id > {after}
               AND NOT EXISTS (SELECT 1 FROM gp247_front_seo_meta m
                               WHERE m.type = 'page' AND m.noindex = 1 AND m.content_id = p.id)
               AND NOT (p.alias ~ ANY (ARRAY[{...excluded}]::text[]))
             ORDER BY p.id LIMIT {limit} OFFSET {offset}"
        )
        .select_as::<PageRow>()
        .await
    }
}
