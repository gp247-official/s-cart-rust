//! Taxes (US-SADM-005, S-Cart PHP `TaxManager`): a name and a rate owned by one store, listed and edited within
//! the administrator's stores; a tax products or the shop's default tax still use cannot be deleted (C10).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-005
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-customers-config-php-deviations
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::numeric::Decimal;
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::{CatalogChanged, catalog_changed};
use super::records::{StoreFilter, ordered, scoped};
use crate::shop_admin::domain::field_gates::TAX_KEY;
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};
use crate::shop_admin::domain::tax_rules::{TaxInput, review};

/// Table of taxes.
pub const TABLE: &str = "gp247_shop_tax";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.tax.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "value",
        label: "admin.tax.value",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.created_at",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; newest first (S-Cart PHP sorts by id).
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A tax as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TaxRow {
    /// Id.
    pub id: i32,
    /// Name.
    pub name: String,
    /// Rate in percent.
    pub value: Decimal,
    /// Owning store.
    pub store_id: String,
}

/// Columns read for a row.
const SELECT: [&str; 4] = ["id", "name", "value", "store_id"];

/// Taxes matching the list state within `filter`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of taxes.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<TaxRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<TaxRow>(query.per_page)
        .page(query.page)
        .await
}

/// Tax `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: i32, filter: &StoreFilter) -> laravel::Result<Option<TaxRow>> {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter)
        .filter(col("id").eq(id))
        .first::<TaxRow>()
        .await
}

/// Creates (`id` = `None`) or changes a tax of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: refused fields; a tax of another store is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn save(context: &WriteContext, id: Option<i32>, input: &TaxInput) -> laravel::Result<WriteOutcome<i32>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone())).await?.is_none()
    {
        return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
    }
    let fields = match review(input) {
        Ok(fields) => fields,
        Err(problems) => return Ok(Err(problems)),
    };
    let store = context.store.as_str().to_string();
    let saved = db::transaction(async |_| {
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                db::table(TABLE)
                    .filter(col("id").eq(id) & col("store_id").eq(store.clone()))
                    .update(values! { name: fields.name.as_str(), value: fields.value.clone(), updated_at: now })
                    .await?;
                id
            }
            None => {
                let (name, value, store) = (fields.name.as_str(), fields.value.clone(), store.as_str());
                db::query!(
                    "INSERT INTO gp247_shop_tax (name, value, store_id, created_at, updated_at)
                     VALUES ({name}::text, {value}, {store}::text, {now}, {now}) RETURNING id"
                )
                .scalar::<i32>()
                .await?
                .ok_or_else(|| laravel::Error::msg("tax insert returned no id"))?
            }
        };
        CatalogChanged {
            kind: "tax",
            ids: vec![id.to_string()],
        }
        .dispatch()
        .await?;
        Ok(id)
    })
    .await?;
    catalog_changed().await;
    Ok(Ok(saved))
}

/// Products using tax `id`, and whether it is the shop's default tax (`product_tax`, any store row).
async fn usage(id: i32) -> laravel::Result<(u64, bool)> {
    let key = id.to_string();
    let products = db::query!("SELECT COUNT(*) FROM gp247_shop_product WHERE tax_id = {key}::text")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let default = db::query!(
        "SELECT EXISTS (SELECT 1 FROM gp247_admin_config WHERE key = {TAX_KEY}::text AND value = {key}::text)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok((u64::try_from(products).unwrap_or(0), default))
}

/// Deletes the taxes among `ids` the administrator may touch, all or none: a tax still used by products or set as
/// the shop's default tax refuses the request and says how many products use it.
///
/// # Errors
///
/// Outer: database failures. Inner: the tax in use (nothing deleted).
///
/// AI-DLC: unit shop-admin · story US-SADM-005
pub async fn delete(ids: &[i32], filter: &StoreFilter) -> laravel::Result<WriteOutcome<u64>> {
    let mut visible = Vec::new();
    for id in ids {
        if find(*id, filter).await?.is_some() {
            visible.push(*id);
        }
    }
    if visible.is_empty() {
        return Ok(Ok(0));
    }
    let outcome = db::transaction(async |_| {
        db::query!("SELECT id FROM gp247_shop_tax WHERE id IN ({...visible}) ORDER BY id FOR UPDATE")
            .select_as::<(i32,)>()
            .await?;
        for id in &visible {
            let (products, default) = usage(*id).await?;
            if products > 0 || default {
                let key = if default {
                    "admin.tax.delete_blocked_default"
                } else {
                    "admin.tax.delete_blocked_in_use"
                };
                return Ok(Err(vec![CatalogProblem::new(
                    id.to_string(),
                    CatalogRule::Explained {
                        key,
                        count: Some(products),
                    },
                )]));
            }
        }
        let deleted = db::table(TABLE).filter(col("id").is_in(&visible)).delete().await?;
        CatalogChanged {
            kind: "tax",
            ids: visible.iter().map(ToString::to_string).collect(),
        }
        .dispatch()
        .await?;
        Ok(Ok(deleted))
    })
    .await?;
    if matches!(outcome, Ok(deleted) if deleted > 0) {
        catalog_changed().await;
    }
    Ok(outcome)
}

/// Taxes of `store` for the default-tax choice of the shop settings.
///
/// # Errors
///
/// Database failures.
pub async fn of_store(store: &StoreId) -> laravel::Result<Vec<TaxRow>> {
    db::table(TABLE)
        .select(SELECT)
        .filter(col("store_id").eq(store.as_str().to_string()))
        .order_by(col("name").asc())
        .get::<TaxRow>()
        .await
}
