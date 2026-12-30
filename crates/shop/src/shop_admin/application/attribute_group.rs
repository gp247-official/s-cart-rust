//! Attribute groups (US-SADM-002, S-Cart PHP `AttributeGroupManager`): the variant groups a product's variants
//! belong to, each shown as radio buttons or a select. Deleting a group deletes the variants of it, as in PHP.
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
use super::records::{StoreFilter, ordered, scoped, visible_ids};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule, Problems, required_text};

/// Table of attribute groups.
pub const TABLE: &str = "gp247_shop_attribute_group";
/// Longest group name.
pub const NAME_MAX: usize = 255;
/// How a group is shown on the product page.
pub const TYPES: [&str; 2] = ["radio", "select"];

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.product_attribute_group.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "type",
        label: "admin.product_attribute_group.type",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; groups are ordered by name.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "name",
    default_dir: SortDir::Asc,
};

/// An attribute group as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AttributeGroupRow {
    /// Id, as text.
    pub id: String,
    /// Name.
    pub name: String,
    /// `radio` or `select`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Owning store.
    pub store_id: String,
}

/// An attribute group as the form submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeGroupInput {
    /// Name.
    pub name: String,
    /// `radio` or `select` (empty = `radio`).
    pub kind: String,
}

/// Rows selected, the id as text.
fn rows() -> db::Builder {
    db::table(TABLE).select([
        db::raw!("id::text").alias("id"),
        col("name").into(),
        db::raw!("type").alias("kind"),
        col("store_id").into(),
    ])
}

/// Groups of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(rows(), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of attribute groups.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<AttributeGroupRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<AttributeGroupRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the groups in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of groups in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Group `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<AttributeGroupRow>> {
    let id = id.to_string();
    scoped(rows(), "store_id", filter)
        .filter(db::raw!("id::text = {id}"))
        .first::<AttributeGroupRow>()
        .await
}

/// Groups of `store`, for the variant rows of a product form.
///
/// # Errors
///
/// Database failures.
pub async fn of_store(store: &str) -> laravel::Result<Vec<AttributeGroupRow>> {
    rows()
        .filter(col("store_id").eq(store.to_string()))
        .order_by(col("name").asc())
        .get::<AttributeGroupRow>()
        .await
}

/// Creates (`id` = `None`) or changes an attribute group of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &AttributeGroupInput,
) -> laravel::Result<WriteOutcome<String>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone())).await?.is_none()
    {
        return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
    }
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let kind = match input.kind.trim() {
        "" => Some("radio".to_string()),
        kind if TYPES.contains(&kind) => Some(kind.to_string()),
        _ => problems.take::<String>("type", Err(CatalogRule::NotAllowed)),
    };
    let (Some(name), Some(kind)) = (name, kind) else {
        return Ok(Err(problems.into_vec()));
    };
    let store = context.store.as_str().to_string();
    let saved = db::transaction(async |_| {
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                let key = id.to_string();
                db::table(TABLE)
                    .filter(db::raw!("id::text = {key}") & col("store_id").eq(store.clone()))
                    .update(values! { name: name.as_str(), "type": kind.as_str(), updated_at: now })
                    .await?;
                key
            }
            None => db::table(TABLE)
                .insert_get_id(
                    values! {
                        name: name.as_str(), "type": kind.as_str(), status: 1_i16, sort: 0_i32,
                        store_id: store.as_str(), created_at: now.clone(), updated_at: now,
                    },
                    "id",
                )
                .await?
                .to_string(),
        };
        CatalogChanged {
            kind: "attribute_group",
            ids: vec![id.clone()],
        }
        .dispatch()
        .await?;
        Ok(id)
    })
    .await?;
    catalog_changed().await;
    Ok(Ok(saved))
}

/// Deletes the groups among `ids` the administrator may touch, with the product variants of them (as PHP).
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
        db::table("gp247_shop_product_attribute")
            .filter(db::raw!("attribute_group_id::text in ({...ids})"))
            .delete()
            .await?;
        let deleted = db::table(TABLE)
            .filter(db::raw!("id::text in ({...ids})"))
            .delete()
            .await?;
        CatalogChanged {
            kind: "attribute_group",
            ids: ids.clone(),
        }
        .dispatch()
        .await?;
        Ok(deleted)
    })
    .await?;
    catalog_changed().await;
    Ok(deleted)
}
