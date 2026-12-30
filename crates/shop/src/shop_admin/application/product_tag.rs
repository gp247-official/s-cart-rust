//! Product tags (US-SADM-product-tag-manager, -tag-input): keywords shared by the whole site (Q-A,
//! ADR-shop-admin-catalog-store-integrity decision 6) — only an administrator of the root store manages them; any
//! product form may pick existing tags or type new ones, found again by their alias.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-tag-manager
// @aidlc-story US-SADM-product-tag-input
// @aidlc-adr ADR-shop-admin-catalog-store-integrity
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::{CatalogChanged, catalog_changed};
use super::records::{alias_taken, ordered};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule, Problems, flag, required_text};
use crate::shop_admin::domain::product_numbers::sort_order;
use crate::shop_admin::domain::text::{TAG_ALIAS_LIMIT, tag_alias, trim_php};

/// Table of tags.
pub const TABLE: &str = "gp247_shop_product_tag";
/// Table linking products and tags.
pub const PIVOT: &str = "gp247_shop_product_tag_pivot";
/// Longest tag name.
pub const NAME_MAX: usize = 100;

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.product_tag.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "alias",
        label: "admin.product_tag.alias",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "sort",
        label: "product.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "product.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; tags are ordered by sort position.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A tag as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    /// Id, as text.
    pub id: String,
    /// Name.
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Sort position.
    pub sort: i32,
    /// `1` active.
    pub status: i16,
    /// Products carrying it.
    pub products: i64,
}

/// A tag as the form submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagInput {
    /// Name.
    pub name: String,
    /// Alias; empty derives it from the name.
    pub alias: String,
    /// Sort position.
    pub sort: String,
    /// Switch.
    pub status: String,
}

/// Rows selected, with the number of products using each tag.
fn rows() -> db::Builder {
    db::table(TABLE).select([
        db::raw!("id::text").alias("id"),
        col("name").into(),
        col("alias").into(),
        col("sort").into(),
        col("status").into(),
        db::raw!("(SELECT count(*) FROM gp247_shop_product_tag_pivot p WHERE p.tag_id = gp247_shop_product_tag.id)")
            .alias("products"),
    ])
}

/// Tags of the list in state `query`.
fn matching(query: &ListQuery) -> db::Builder {
    rows().filter(keyword_filter(&LIST, query))
}

/// A page of tags.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<TagRow>> {
    ordered(matching(query), query, "id")
        .paginate::<TagRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the tags in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery) -> laravel::Result<Vec<String>> {
    ordered(matching(query), query, "id").pluck::<String>("id").await
}

/// Number of tags in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery) -> laravel::Result<u64> {
    matching(query).count().await
}

/// Tag `id`.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str) -> laravel::Result<Option<TagRow>> {
    let id = id.to_string();
    rows().filter(db::raw!("id::text = {id}")).first::<TagRow>().await
}

/// Names of the active tags, for the tag input of the product form.
///
/// # Errors
///
/// Database failures.
pub async fn active_names() -> laravel::Result<Vec<String>> {
    db::table(TABLE)
        .filter(col("status").eq(1_i16))
        .order_by(col("sort").asc())
        .order_by(col("name").asc())
        .pluck::<String>("name")
        .await
}

/// Creates (`id` = `None`) or changes a tag; only an administrator of the root store (or an import) may.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn save(context: &WriteContext, id: Option<&str>, input: &TagInput) -> laravel::Result<WriteOutcome<String>> {
    if !context.root {
        return Ok(Err(vec![CatalogProblem::new("name", CatalogRule::RootOnly)]));
    }
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    let alias = match name.as_deref() {
        Some(name) => {
            let typed = trim_php(&input.alias);
            let alias = tag_alias(if typed.is_empty() { name } else { typed });
            if alias.is_empty() {
                problems.take::<String>("alias", Err(CatalogRule::Required))
            } else if alias_taken(TABLE, &alias, id).await? {
                problems.take::<String>("alias", Err(CatalogRule::Taken))
            } else {
                Some(alias)
            }
        }
        None => None,
    };
    let (Some(name), Some(alias), Some(sort)) = (name, alias, sort) else {
        return Ok(Err(problems.into_vec()));
    };
    let status = flag(&input.status);
    let saved = db::transaction(async |_| {
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                let key = id.to_string();
                let changed = db::table(TABLE)
                    .filter(db::raw!("id::text = {key}"))
                    .update(values! { name: name.as_str(), alias: alias.as_str(), sort: sort, status: status, updated_at: now })
                    .await?;
                if changed == 0 {
                    return Err(laravel::abort(404));
                }
                key
            }
            None => db::table(TABLE)
                .insert_get_id(
                    values! {
                        name: name.as_str(), alias: alias.as_str(), sort: sort, status: status,
                        store_id: StoreId::root().as_str(), created_at: now.clone(), updated_at: now,
                    },
                    "id",
                )
                .await?
                .to_string(),
        };
        CatalogChanged { kind: "product_tag", ids: vec![id.clone()] }.dispatch().await?;
        Ok(id)
    })
    .await;
    let saved = match saved {
        Ok(id) => id,
        // WHY: two administrators may add the same alias at once; the unique index decides.
        Err(error) if db::is_unique_violation(&error) => {
            return Ok(Err(vec![CatalogProblem::new("alias", CatalogRule::Taken)]));
        }
        Err(error) => return Err(error),
    };
    catalog_changed().await;
    Ok(Ok(saved))
}

/// Deletes the tags among `ids` and takes them off every product; only an administrator of the root store may.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-manager
pub async fn delete(context: &WriteContext, ids: &[String]) -> laravel::Result<Result<u64, CatalogProblem>> {
    if !context.root {
        return Ok(Err(CatalogProblem::new("ids", CatalogRule::RootOnly)));
    }
    let ids = ids.to_vec();
    let deleted = db::transaction(async |_| {
        db::table(PIVOT)
            .filter(db::raw!("tag_id::text in ({...ids})"))
            .delete()
            .await?;
        let deleted = db::table(TABLE)
            .filter(db::raw!("id::text in ({...ids})"))
            .delete()
            .await?;
        CatalogChanged {
            kind: "product_tag",
            ids: ids.clone(),
        }
        .dispatch()
        .await?;
        Ok(deleted)
    })
    .await?;
    catalog_changed().await;
    Ok(Ok(deleted))
}

/// Ids of the tags named in `text` (comma separated): an existing tag of the same alias, or a new active tag.
/// Fragments without a slug-able character are dropped; repeated aliases count once. Runs inside the caller's
/// transaction.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-input
pub async fn find_or_create(text: &str) -> laravel::Result<Vec<i32>> {
    let mut ids = Vec::new();
    let mut seen = Vec::new();
    for fragment in text.split(',') {
        let name: String = trim_php(fragment).chars().take(NAME_MAX).collect();
        let alias = tag_alias(&name);
        if alias.is_empty() || seen.contains(&alias) {
            continue;
        }
        seen.push(alias.clone());
        let root = StoreId::root();
        let root = root.as_str();
        // WHY: two product forms may type the same new tag at once; the unique alias index lets one insert win
        // without aborting the other's transaction, which then reads the winner's id.
        db::query!(
            "INSERT INTO gp247_shop_product_tag (name, alias, status, sort, store_id, created_at, updated_at)
             VALUES ({name}, {alias}, 1, 0, {root}, now(), now())
             ON CONFLICT (alias) DO NOTHING"
        )
        .update()
        .await?;
        let id = db::table(TABLE)
            .filter(col("alias").eq(alias.clone()))
            .value::<i32>("id")
            .await?
            .ok_or_else(|| laravel::Error::msg("tag vanished after insert"))?;
        ids.push(id);
    }
    Ok(ids)
}

/// Longest alias of a tag.
pub const ALIAS_MAX: usize = TAG_ALIAS_LIMIT;
