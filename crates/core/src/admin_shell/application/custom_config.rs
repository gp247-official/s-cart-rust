//! Custom config screen (US-UI-005 tab "Custom config", S-Cart PHP `CustomConfigForm`): free key / value
//! rows of code `admin_custom_config` in the store the administrator works on, listed and edited through the
//! list/form protocol (ADR-admin-shell-list-form-protocol). Text is stored as typed (US-CMP-text-stored-as-typed).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-UI-002
// @aidlc-story US-UI-003
// @aidlc-story US-AUI-core-config-store-scope
// @aidlc-story US-AUI-two-panel-state-preservation
// @aidlc-adr ADR-admin-shell-list-form-protocol

use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::registry::AdminRegistry;
use crate::admin_shell::application::list_search::keyword_filter;
use crate::admin_shell::domain::config_form::is_config_key;
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir, record_page};
use crate::admin_shell::domain::text::plain_text;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::{DomainError, StoreId};

/// `code` of the rows, as in S-Cart PHP.
pub const CUSTOM_CONFIG_CODE: &str = "admin_custom_config";
/// Longest description, the width of the `detail` column.
pub const MAX_DETAIL_LEN: usize = 200;
/// Longest value accepted from the form (the column is `text`; the bound keeps requests small).
pub const MAX_VALUE_LEN: usize = 65_535;
/// Table of the rows.
const TABLE: &str = "gp247_admin_config";

/// Columns of the list: key and value sort and search, the description is searched too.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "key",
        label: "admin.admin_custom_config.add_new_key",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "value",
        label: "admin.admin_custom_config.add_new_value",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "detail",
        label: "admin.admin_custom_config.add_new_detail",
        sortable: false,
        searchable: true,
    },
];

/// What the list allows; rows are ordered by key unless the query string asks otherwise.
///
/// AI-DLC: unit admin-shell · story US-UI-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "key",
    default_dir: SortDir::Asc,
};

/// A custom config row as the screen shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct CustomConfigRow {
    /// Row id, the record id of the edit panel.
    pub id: i32,
    /// Key, fixed once created.
    pub key: String,
    /// Value.
    pub value: Option<String>,
    /// Description.
    pub detail: Option<String>,
}

/// A field of the screen's forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomField {
    /// The key of a new row.
    Key,
    /// The value.
    Value,
    /// The description.
    Detail,
}

impl CustomField {
    /// Name of the form field.
    pub fn name(self) -> &'static str {
        match self {
            Self::Key => "key",
            Self::Value => "value",
            Self::Detail => "detail",
        }
    }
}

/// Why a submitted value was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomRule {
    /// Nothing typed where a value is required.
    Empty,
    /// Not 1–50 characters of letters, digits, `_`, `.`, `-`.
    BadKey,
    /// The key already exists in this store, under any code.
    Taken,
    /// Longer than `max` characters.
    TooLong {
        /// Longest value allowed.
        max: usize,
    },
}

/// A refused field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomProblem {
    /// Field.
    pub field: CustomField,
    /// Rule broken.
    pub rule: CustomRule,
}

/// Value and description as stored: plain text, within their lengths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomValues {
    /// Value.
    pub value: String,
    /// Description.
    pub detail: String,
}

/// Normalises a submitted value and description, reporting the ones too long.
///
/// # Errors
///
/// Every refused field.
pub fn review_values(value: &str, detail: &str) -> Result<CustomValues, Vec<CustomProblem>> {
    let value = plain_text(value);
    let detail = plain_text(detail);
    let mut problems = Vec::new();
    if value.chars().count() > MAX_VALUE_LEN {
        problems.push(CustomProblem {
            field: CustomField::Value,
            rule: CustomRule::TooLong { max: MAX_VALUE_LEN },
        });
    }
    if detail.chars().count() > MAX_DETAIL_LEN {
        problems.push(CustomProblem {
            field: CustomField::Detail,
            rule: CustomRule::TooLong { max: MAX_DETAIL_LEN },
        });
    }
    if problems.is_empty() {
        Ok(CustomValues { value, detail })
    } else {
        Err(problems)
    }
}

/// Normalises the key of a new row; the store check comes after.
///
/// # Errors
///
/// [`CustomRule::Empty`] or [`CustomRule::BadKey`] on [`CustomField::Key`].
pub fn review_key(key: &str) -> Result<String, CustomProblem> {
    let key = plain_text(key);
    let rule = if key.is_empty() {
        CustomRule::Empty
    } else if !is_config_key(&key) {
        CustomRule::BadKey
    } else {
        return Ok(key);
    };
    Err(CustomProblem {
        field: CustomField::Key,
        rule,
    })
}

/// Rows of `store`, before keyword, order and page.
fn rows_of(store: &StoreId) -> db::Builder {
    db::table(TABLE)
        .select(["id", "key", "value", "detail"])
        .filter(col("code").eq(CUSTOM_CONFIG_CODE))
        .filter(col("store_id").eq(store.as_str()))
}

/// Rows of `store` matching the query's keyword, in the query's order (then by id, so each row has one place).
fn listed(store: &StoreId, query: &ListQuery) -> db::Builder {
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    matching(store, query).order_by(order).order_by(col("id").asc())
}

/// Rows of `store` matching the keyword of `query`, unordered.
fn matching(store: &StoreId, query: &ListQuery) -> db::Builder {
    rows_of(store).filter(keyword_filter(&LIST, query))
}

/// Number of pages of the list in state `query` (at least 1).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-two-panel-state-preservation
pub async fn last_page(store: &StoreId, query: &ListQuery) -> laravel::Result<u64> {
    let rows: u64 = matching(store, query).count().await?;
    Ok(rows.div_ceil(query.per_page.max(1)).max(1))
}

/// One page of the list.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-002
pub async fn list(store: &StoreId, query: &ListQuery) -> laravel::Result<Paginator<CustomConfigRow>> {
    listed(store, query)
        .paginate::<CustomConfigRow>(query.per_page)
        .page(query.page)
        .await
}

/// Row `id` of `store`; a row of another store or code is `None`, as if it did not exist.
///
/// # Errors
///
/// Database failures.
pub async fn find(store: &StoreId, id: i32) -> laravel::Result<Option<CustomConfigRow>> {
    rows_of(store).filter(col("id").eq(id)).first::<CustomConfigRow>().await
}

/// Page of the list (same keyword and order) holding row `id`, so the list stays on it after a save;
/// `None` when the row does not match the keyword. Reads the ids in order (the list is a few dozen rows).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-two-panel-state-preservation
pub async fn page_of(store: &StoreId, query: &ListQuery, id: i32) -> laravel::Result<Option<u64>> {
    let ids: Vec<i32> = listed(store, query).pluck::<i32>("id").await?;
    Ok(ids
        .iter()
        .position(|candidate| *candidate == id)
        .and_then(|position| u64::try_from(position).ok())
        .map(|position| record_page(position, query.per_page)))
}

/// Refusal of a key already in use.
const TAKEN: CustomProblem = CustomProblem {
    field: CustomField::Key,
    rule: CustomRule::Taken,
};

/// Whether `key` is already stored in `store` under any code, or belongs to a field of a registered configuration
/// form (a custom row would otherwise shadow or be shadowed by that field).
async fn key_taken(store: &StoreId, key: &str) -> laravel::Result<bool> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let on_a_form = registry
        .config_forms()
        .iter()
        .flat_map(|form| form.fields())
        .any(|field| field.key == key);
    if on_a_form {
        return Ok(true);
    }
    db::table(TABLE)
        .filter(col("key").eq(key))
        .filter(col("store_id").eq(store.as_str()))
        .exists()
        .await
}

/// Adds a row to `store`: the key must be new in the store under any code, as in S-Cart PHP, and must not be a
/// field of a registered configuration form.
///
/// # Errors
///
/// The outer error is a database or cache failure; the inner one lists the refused fields (nothing written).
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn create(
    store: &StoreId,
    key: &str,
    value: &str,
    detail: &str,
) -> laravel::Result<Result<i32, Vec<CustomProblem>>> {
    let reviewed_key = review_key(key);
    let reviewed_values = review_values(value, detail);
    let (key, values) = match (reviewed_key, reviewed_values) {
        (Ok(key), Ok(values)) => (key, values),
        (key, values) => {
            let mut problems: Vec<CustomProblem> = key.err().into_iter().collect();
            problems.extend(values.err().unwrap_or_default());
            return Ok(Err(problems));
        }
    };
    if key_taken(store, &key).await? {
        return Ok(Err(vec![TAKEN]));
    }
    let now = laravel::now();
    let inserted = db::table(TABLE)
        .insert_get_id(
            values! {
                group: "",
                code: CUSTOM_CONFIG_CODE,
                key: key.as_str(),
                value: values.value.as_str(),
                detail: values.detail.as_str(),
                security: 0,
                store_id: store.as_str(),
                sort: 0,
                created_at: now.clone(),
                updated_at: now,
            },
            "id",
        )
        .await;
    let id = match inserted {
        Ok(id) => id,
        // WHY: two administrators may add the same key at once; the unique index decides and the loser sees the
        // same refusal as the check above.
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(vec![TAKEN])),
        Err(error) => return Err(error),
    };
    invalidate(store).await?;
    let id = i32::try_from(id).map_err(|_| DomainError::Conflict("configuration row id out of range".into()))?;
    Ok(Ok(id))
}

/// Changes the value and description of row `id` of `store`; the key never changes.
///
/// # Errors
///
/// `404` when the row is not in this store; the inner error lists the refused fields; database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-005
pub async fn update(
    store: &StoreId,
    id: i32,
    value: &str,
    detail: &str,
) -> laravel::Result<Result<(), Vec<CustomProblem>>> {
    if find(store, id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    let values = match review_values(value, detail) {
        Ok(values) => values,
        Err(problems) => return Ok(Err(problems)),
    };
    db::table(TABLE)
        .filter(col("code").eq(CUSTOM_CONFIG_CODE))
        .filter(col("store_id").eq(store.as_str()))
        .filter(col("id").eq(id))
        .update(values! {
            value: values.value.as_str(),
            detail: values.detail.as_str(),
            updated_at: laravel::now(),
        })
        .await?;
    invalidate(store).await?;
    Ok(Ok(()))
}

/// Deletes the rows `ids` of `store`; ids of other stores or codes are ignored. Returns how many went.
///
/// # Errors
///
/// Database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-UI-006
pub async fn delete(store: &StoreId, ids: &[i32]) -> laravel::Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::table(TABLE)
        .filter(col("code").eq(CUSTOM_CONFIG_CODE))
        .filter(col("store_id").eq(store.as_str()))
        .filter(col("id").is_in(ids))
        .delete()
        .await?;
    if deleted > 0 {
        invalidate(store).await?;
    }
    Ok(deleted)
}

/// Tells every process the store's configuration changed.
async fn invalidate(store: &StoreId) -> laravel::Result<()> {
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(store)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_trimmed_and_must_be_short_identifiers() {
        assert_eq!(review_key("  site_phone ").unwrap(), "site_phone");
        assert_eq!(review_key(" \u{3000}").unwrap_err().rule, CustomRule::Empty);
        assert_eq!(review_key("số điện thoại").unwrap_err().rule, CustomRule::BadKey);
    }

    #[test]
    fn values_keep_markup_and_lengths_are_bounded() {
        let values = review_values(" <a href=\"x\">R&D</a> ", "note").unwrap();
        assert_eq!(values.value, "<a href=\"x\">R&D</a>");
        let problems = review_values(&"v".repeat(MAX_VALUE_LEN + 1), &"d".repeat(MAX_DETAIL_LEN + 1)).unwrap_err();
        assert_eq!(
            problems.iter().map(|p| p.field).collect::<Vec<_>>(),
            [CustomField::Value, CustomField::Detail]
        );
        assert_eq!(CustomField::Detail.name(), "detail");
    }
}
