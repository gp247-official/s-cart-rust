//! Brands (US-SADM-002, S-Cart PHP `BrandWriter`): name, image, link, sort and status, an alias derived from the
//! name when left empty and unique among brands, the record owned by one store.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-service-layer
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::{CatalogChanged, catalog_changed};
use super::records::{StoreFilter, alias_taken, ordered, scoped, visible_ids};
use crate::seo::hooks as seo_hooks;
use crate::shop_admin::domain::problems::{CatalogRule, Problems, flag, optional_path, optional_url, required_text};
use crate::shop_admin::domain::product_numbers::sort_order;
use crate::shop_admin::domain::text::catalog_alias;
use gp247_front::seo::application::content_meta::{SeoMetaValues, SeoPanelInput};

/// Table of brands.
pub const TABLE: &str = "gp247_shop_brand";
/// Longest brand name (PHP rule).
pub const NAME_MAX: usize = 100;
/// Longest link (`url` column).
pub const URL_MAX: usize = 100;
/// Longest image path.
pub const IMAGE_MAX: usize = 255;

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.brand.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "alias",
        label: "admin.brand.alias",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "sort",
        label: "admin.brand.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.brand.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; brands are ordered by sort position.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A brand as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BrandRow {
    /// Id.
    pub id: String,
    /// Name.
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Image path.
    pub image: Option<String>,
    /// Link.
    pub url: Option<String>,
    /// Sort position.
    pub sort: i32,
    /// `1` shown on the storefront.
    pub status: i16,
    /// Owning store.
    pub store_id: String,
}

/// A brand as the form submits it (texts as typed).
///
/// AI-DLC: unit shop-admin · story US-SADM-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrandInput {
    /// Name.
    pub name: String,
    /// Alias; empty derives it from the name.
    pub alias: String,
    /// Image path.
    pub image: String,
    /// Link.
    pub url: String,
    /// Sort position.
    pub sort: String,
    /// Switch.
    pub status: String,
    /// SEO panel of the form (`None`: SEO stays as it is).
    pub seo: Option<SeoPanelInput>,
}

/// Columns read for a row.
const SELECT: [&str; 8] = ["id", "name", "alias", "image", "url", "sort", "status", "store_id"];

/// Brands of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of brands.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<BrandRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<BrandRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the brands in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of brands in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Brand `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<BrandRow>> {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<BrandRow>()
        .await
}

/// A brand checked against the field rules.
struct Reviewed {
    name: String,
    alias: String,
    image: String,
    url: String,
    sort: i32,
    status: i16,
    seo: Option<SeoMetaValues>,
}

/// Checks the fields and the alias.
async fn review(input: &BrandInput, except: Option<&str>) -> laravel::Result<Result<Reviewed, Problems>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let image = problems.take(
        "image",
        optional_path(&input.image, IMAGE_MAX).and_then(|image| {
            if image.is_empty() {
                Err(CatalogRule::Required)
            } else {
                Ok(image)
            }
        }),
    );
    let url = problems.take("url", optional_url(&input.url, URL_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    let alias = name.as_deref().map(|name| catalog_alias(input.alias.trim(), name));
    let alias = match alias {
        Some(alias) if alias.is_empty() => problems.take::<String>("alias", Err(CatalogRule::Required)),
        Some(alias) if alias_taken(TABLE, &alias, except).await? => {
            problems.take::<String>("alias", Err(CatalogRule::Taken))
        }
        other => other,
    };
    let seo = seo_hooks::review(input.seo.as_ref(), &mut problems).await?;
    Ok(match (name, alias, image, url, sort) {
        (Some(name), Some(alias), Some(image), Some(url), Some(sort)) if problems.is_empty() => Ok(Reviewed {
            name,
            alias,
            image,
            url,
            sort,
            seo,
            status: flag(&input.status),
        }),
        _ => Err(problems),
    })
}

/// Creates (`id` = `None`) or changes a brand of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written); changing a brand of another store
/// is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &BrandInput,
) -> laravel::Result<WriteOutcome<String>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone())).await?.is_none()
    {
        return Ok(Err(vec![crate::shop_admin::domain::problems::CatalogProblem::new(
            "store_id",
            CatalogRule::Unknown,
        )]));
    }
    let brand = match review(input, id).await? {
        Ok(brand) => brand,
        Err(problems) => return Ok(Err(problems.into_vec())),
    };
    let store = context.store.as_str().to_string();
    let old_alias = seo_hooks::alias_before(TABLE, id).await?;
    let saved = db::transaction(async |_| {
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                db::table(TABLE)
                    .filter(col("id").eq(id.to_string()) & col("store_id").eq(store.clone()))
                    .update(values! {
                        name: brand.name.as_str(), alias: brand.alias.as_str(), image: brand.image.as_str(),
                        url: brand.url.as_str(), sort: brand.sort, status: brand.status, updated_at: now,
                    })
                    .await?;
                id.to_string()
            }
            None => {
                let id = laravel::str::uuid7().to_string();
                db::table(TABLE)
                    .insert(values! {
                        id: id.as_str(), name: brand.name.as_str(), alias: brand.alias.as_str(),
                        image: brand.image.as_str(), url: brand.url.as_str(), sort: brand.sort,
                        status: brand.status, store_id: store.as_str(), created_at: now.clone(), updated_at: now,
                    })
                    .await?;
                id
            }
        };
        seo_hooks::saved(
            "brand",
            &id,
            &store,
            old_alias.as_deref(),
            &brand.alias,
            brand.status == 1,
            brand.seo.as_ref(),
        )
        .await?;
        CatalogChanged {
            kind: "brand",
            ids: vec![id.clone()],
        }
        .dispatch()
        .await?;
        Ok(id)
    })
    .await?;
    catalog_changed().await;
    seo_hooks::committed().await;
    Ok(Ok(saved))
}

/// Deletes the brands among `ids` the administrator may touch; products keep their `brand_id` (as PHP).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::transaction(async |_| {
        let gone = seo_hooks::deleting("brand", TABLE, &ids).await?;
        // WHY: S-Cart PHP left these values behind (its hook named the table without its prefix).
        gp247_core::admin_shell::application::custom_fields::delete_for(TABLE, &ids).await?;
        let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        seo_hooks::deleted("brand", &gone).await?;
        CatalogChanged {
            kind: "brand",
            ids: ids.clone(),
        }
        .dispatch()
        .await?;
        Ok(deleted)
    })
    .await?;
    catalog_changed().await;
    seo_hooks::committed().await;
    Ok(deleted)
}
