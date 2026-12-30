//! Suppliers (US-SADM-002, S-Cart PHP `SupplierWriter`): name, image, link, email, phone, address and sort, an alias
//! derived from the name when left empty and unique among suppliers, the record owned by one store.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-service-layer
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::UlidIdGenerator;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::{CatalogChanged, catalog_changed};
use super::records::{StoreFilter, alias_taken, ordered, scoped, visible_ids};
use crate::shop_admin::domain::problems::{
    CatalogRule, Problems, optional_email, optional_path, optional_text, optional_url, required_text,
};
use crate::shop_admin::domain::product_numbers::sort_order;
use crate::shop_admin::domain::text::catalog_alias;

/// Table of suppliers.
pub const TABLE: &str = "gp247_shop_supplier";
/// Longest supplier name (PHP rule).
pub const NAME_MAX: usize = 100;
/// Longest link (`url` column).
pub const URL_MAX: usize = 100;
/// Longest image path.
pub const IMAGE_MAX: usize = 255;
/// Longest email (`email` column).
pub const EMAIL_MAX: usize = 150;
/// Longest phone (`phone` column).
pub const PHONE_MAX: usize = 20;
/// Longest address (`address` column).
pub const ADDRESS_MAX: usize = 100;
/// Prefix of supplier ids (S-Cart PHP `SUP`).
pub const ID_PREFIX: &str = "SUP";

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.supplier.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "email",
        label: "admin.supplier.email",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "phone",
        label: "admin.supplier.phone",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "sort",
        label: "admin.supplier.sort",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; suppliers are ordered by sort position.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A supplier as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SupplierRow {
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
    /// Email.
    pub email: Option<String>,
    /// Phone.
    pub phone: Option<String>,
    /// Address.
    pub address: Option<String>,
    /// Sort position.
    pub sort: i32,
    /// Owning store.
    pub store_id: String,
}

/// A supplier as the form submits it (texts as typed).
///
/// AI-DLC: unit shop-admin · story US-SADM-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SupplierInput {
    /// Name.
    pub name: String,
    /// Alias; empty derives it from the name.
    pub alias: String,
    /// Image path.
    pub image: String,
    /// Link.
    pub url: String,
    /// Email.
    pub email: String,
    /// Phone.
    pub phone: String,
    /// Address.
    pub address: String,
    /// Sort position.
    pub sort: String,
}

/// Columns read for a row.
const SELECT: [&str; 10] = [
    "id", "name", "alias", "image", "url", "email", "phone", "address", "sort", "store_id",
];

/// Suppliers of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of suppliers.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<SupplierRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<SupplierRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the suppliers in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of suppliers in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter).count().await
}

/// Supplier `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<SupplierRow>> {
    scoped(db::table(TABLE).select(SELECT), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<SupplierRow>()
        .await
}

/// A supplier checked against the field rules.
struct Reviewed {
    name: String,
    alias: String,
    image: String,
    url: String,
    email: String,
    phone: String,
    address: String,
    sort: i32,
}

/// Checks the fields and the alias.
async fn review(input: &SupplierInput, except: Option<&str>) -> laravel::Result<Result<Reviewed, Problems>> {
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
    let email = problems.take("email", optional_email(&input.email, EMAIL_MAX));
    let phone = problems.take("phone", optional_text(&input.phone, PHONE_MAX));
    let address = problems.take("address", optional_text(&input.address, ADDRESS_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    let alias = name.as_deref().map(|name| catalog_alias(input.alias.trim(), name));
    let alias = match alias {
        Some(alias) if alias.is_empty() => problems.take::<String>("alias", Err(CatalogRule::Required)),
        Some(alias) if alias_taken(TABLE, &alias, except).await? => {
            problems.take::<String>("alias", Err(CatalogRule::Taken))
        }
        other => other,
    };
    Ok(match (name, alias, image, url, email, phone, address, sort) {
        (Some(name), Some(alias), Some(image), Some(url), Some(email), Some(phone), Some(address), Some(sort))
            if problems.is_empty() =>
        {
            Ok(Reviewed {
                name,
                alias,
                image,
                url,
                email,
                phone,
                address,
                sort,
            })
        }
        _ => Err(problems),
    })
}

/// Creates (`id` = `None`) or changes a supplier of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written); changing a supplier of another store
/// is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &SupplierInput,
) -> laravel::Result<WriteOutcome<String>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone())).await?.is_none()
    {
        return Ok(Err(vec![crate::shop_admin::domain::problems::CatalogProblem::new(
            "store_id",
            CatalogRule::Unknown,
        )]));
    }
    let supplier = match review(input, id).await? {
        Ok(supplier) => supplier,
        Err(problems) => return Ok(Err(problems.into_vec())),
    };
    let store = context.store.as_str().to_string();
    let saved = db::transaction(async |_| {
        let now = laravel::now();
        let id = match id {
            Some(id) => {
                db::table(TABLE)
                    .filter(col("id").eq(id.to_string()) & col("store_id").eq(store.clone()))
                    .update(values! {
                        name: supplier.name.as_str(), alias: supplier.alias.as_str(), image: supplier.image.as_str(),
                        url: supplier.url.as_str(), email: supplier.email.as_str(), phone: supplier.phone.as_str(),
                        address: supplier.address.as_str(), sort: supplier.sort, updated_at: now,
                    })
                    .await?;
                id.to_string()
            }
            None => {
                let id: String = UlidIdGenerator.next(ID_PREFIX)?.into();
                db::table(TABLE)
                    .insert(values! {
                        id: id.as_str(), name: supplier.name.as_str(), alias: supplier.alias.as_str(),
                        image: supplier.image.as_str(), url: supplier.url.as_str(), email: supplier.email.as_str(),
                        phone: supplier.phone.as_str(), address: supplier.address.as_str(), sort: supplier.sort,
                        store_id: store.as_str(), created_at: now.clone(), updated_at: now,
                    })
                    .await?;
                id
            }
        };
        CatalogChanged {
            kind: "supplier",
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

/// Deletes the suppliers among `ids` the administrator may touch; products keep their `supplier_id` (as PHP).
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
        // WHY: S-Cart PHP left these values behind (its hook named the table without its prefix).
        gp247_core::admin_shell::application::custom_fields::delete_for(TABLE, &ids).await?;
        let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        CatalogChanged {
            kind: "supplier",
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
