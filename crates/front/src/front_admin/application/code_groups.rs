//! Banner types and link groups (S-Cart PHP `BannerTypeForm` / `LinkGroupForm`): a code and a name owned by one
//! store. Both screens behave alike, so one service serves both tables. The code is slugged like PHP and unique
//! within its store, so every store can own the codes templates look up (`menu`, `footer`, `banner`); a banner type
//! code fits the 20-character `banner.type` column that refers to it (deviation #3).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-001
// @aidlc-story US-FADM-003
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::records::{StoreFilter, ordered, scoped, visible_ids};
use crate::front_admin::domain::problems::{Checked, FieldRule, Problems, required_text};
use crate::front_admin::domain::text::record_code;

/// Longest name (PHP rule).
pub const NAME_MAX: usize = 255;

/// One of the two code tables.
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeTable {
    /// Table name.
    pub table: &'static str,
    /// Longest code.
    pub code_max: usize,
    /// Translation prefix of the screen (`admin.banner_type`).
    pub labels: &'static str,
    /// Columns of the list.
    pub columns: &'static [ListColumn],
}

/// Banner types; codes fit `gp247_front_banner.type` (`varchar(20)`).
pub const BANNER_TYPES: CodeTable = CodeTable {
    table: "gp247_front_banner_type",
    code_max: 20,
    labels: "admin.banner_type",
    columns: BANNER_TYPE_COLUMNS,
};

/// Link groups; codes fit `gp247_front_link.group` (`varchar(100)`).
pub const LINK_GROUPS: CodeTable = CodeTable {
    table: "gp247_front_link_group",
    code_max: 100,
    labels: "admin.link_group",
    columns: LINK_GROUP_COLUMNS,
};

/// Columns of the banner type list.
const BANNER_TYPE_COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "code",
        label: "admin.banner_type.code",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "name",
        label: "admin.banner_type.name",
        sortable: true,
        searchable: true,
    },
];

/// Columns of the link group list.
const LINK_GROUP_COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "code",
        label: "admin.link_group.code",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "name",
        label: "admin.link_group.name",
        sortable: true,
        searchable: true,
    },
];

impl CodeTable {
    /// What the list allows; newest first as PHP.
    pub const fn list(&self) -> ListSpec {
        ListSpec {
            columns: self.columns,
            default_sort: "id",
            default_dir: SortDir::Desc,
        }
    }
}

/// A banner type or link group as the list and the form show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CodeRow {
    /// Id (`serial`; sent to the page as text). Read as a number so the list sorts numerically.
    #[serde(serialize_with = "id_as_text")]
    pub id: i32,
    /// Code.
    pub code: String,
    /// Name.
    pub name: String,
    /// Owning store.
    pub store_id: String,
}

/// Writes a serial id as text, the type every list page keys its rows by.
fn id_as_text<S: serde::Serializer>(id: &i32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&id.to_string())
}

/// A code / name pair offered by a form drop-down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct CodeChoice {
    /// Code stored by the referring record.
    pub value: String,
    /// Name shown.
    pub name: String,
}

/// Rows of `table` in list state `query`.
fn matching(table: &CodeTable, query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    let spec = table.list();
    scoped(
        db::table(table.table).select(["id", "code", "name", "store_id"]),
        "store_id",
        filter,
    )
    .filter(keyword_filter(&spec, query))
}

/// A page of rows.
///
/// # Errors
///
/// Database failures.
pub async fn list(table: &CodeTable, query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<CodeRow>> {
    ordered(matching(table, query, filter), query, "id")
        .paginate::<CodeRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(table: &CodeTable, query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Vec<String>> {
    Ok(ordered(matching(table, query, filter), query, "id")
        .get::<CodeRow>()
        .await?
        .into_iter()
        .map(|row| row.id.to_string())
        .collect())
}

/// Number of rows in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(table: &CodeTable, query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(table, query, filter).count().await
}

/// Row `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(table: &CodeTable, id: &str, filter: &StoreFilter) -> laravel::Result<Option<CodeRow>> {
    let id = id.to_string();
    scoped(
        db::table(table.table)
            .select(["id", "code", "name", "store_id"])
            .filter(db::raw!("id::text = {id}")),
        "store_id",
        filter,
    )
    .first::<CodeRow>()
    .await
}

/// Codes of `store`, for the drop-down of a referring record (banner type, link group), by name.
///
/// # Errors
///
/// Database failures.
pub async fn choices(table: &CodeTable, store: &StoreId) -> laravel::Result<Vec<CodeChoice>> {
    db::table(table.table)
        .select([col("code").alias("value"), col("name").into()])
        .filter(col("store_id").eq(store.as_str().to_string()))
        .order_by(col("name").asc())
        .order_by(col("code").asc())
        .get::<CodeChoice>()
        .await
}

/// Whether `code` is a row of `store` (the same-store check of a referring record).
///
/// # Errors
///
/// Database failures.
pub async fn exists_in_store(table: &CodeTable, code: &str, store: &StoreId) -> laravel::Result<bool> {
    db::table(table.table)
        .filter(col("code").eq(code.to_string()) & col("store_id").eq(store.as_str().to_string()))
        .exists()
        .await
}

/// A code and name as the form submits them.
///
/// AI-DLC: unit front-admin · story US-FADM-001
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CodeInput {
    /// Code as typed.
    pub code: String,
    /// Name as typed.
    pub name: String,
}

/// Checks the fields; the code is slugged, then must be free in `store`.
async fn review(
    table: &CodeTable,
    store: &str,
    input: &CodeInput,
    except: Option<&str>,
) -> laravel::Result<Checked<(String, String)>> {
    let mut problems = Problems::new();
    let name = problems.take("name", required_text(&input.name, NAME_MAX));
    let code = match required_text(&input.code, table.code_max) {
        Ok(typed) => {
            let code = record_code(&typed, table.code_max);
            let taken = db::table(table.table)
                .filter(col("code").eq(code.clone()) & col("store_id").eq(store.to_string()))
                .when_some(except.map(str::to_string), |rows, id| {
                    rows.filter(db::raw!("id::text <> {id}"))
                })
                .exists()
                .await?;
            problems.take("code", if taken { Err(FieldRule::Taken) } else { Ok(code) })
        }
        Err(rule) => problems.take::<String>("code", Err(rule)),
    };
    Ok(match (code, name) {
        (Some(code), Some(name)) if problems.is_empty() => Ok((code, name)),
        _ => Err(problems.into_vec()),
    })
}

/// Creates a row of `store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn create(table: &CodeTable, store: &StoreId, input: &CodeInput) -> laravel::Result<Checked<String>> {
    let (code, name) = match review(table, store.as_str(), input, None).await? {
        Ok(fields) => fields,
        Err(problems) => return Ok(Err(problems)),
    };
    let now = laravel::now();
    let id = db::table(table.table)
        .insert_get_id(
            values! {
                code: code.as_str(), name: name.as_str(), store_id: store.as_str(),
                created_at: now.clone(), updated_at: now,
            },
            "id",
        )
        .await?;
    Ok(Ok(id.to_string()))
}

/// Changes row `current` (already loaded through the administrator's scope); its store never changes.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(table: &CodeTable, current: &CodeRow, input: &CodeInput) -> laravel::Result<Checked<()>> {
    let id = current.id.to_string();
    let (code, name) = match review(table, &current.store_id, input, Some(&id)).await? {
        Ok(fields) => fields,
        Err(problems) => return Ok(Err(problems)),
    };
    db::table(table.table)
        .filter(db::raw!("id::text = {id}") & col("store_id").eq(current.store_id.clone()))
        .update(values! { code: code.as_str(), name: name.as_str(), updated_at: laravel::now() })
        .await?;
    Ok(Ok(()))
}

/// Deletes the rows among `ids` the administrator may touch; records using their codes keep them (as PHP).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-001
pub async fn delete(table: &CodeTable, ids: &[String], filter: &StoreFilter) -> laravel::Result<u64> {
    let ids = visible_ids(table.table, ids, filter).await?;
    if ids.is_empty() {
        return Ok(0);
    }
    db::table(table.table)
        .filter(db::raw!("id::text in ({...ids})"))
        .delete()
        .await
}
