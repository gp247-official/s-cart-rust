//! Pieces shared by the catalog screens (ADR-shop-admin-catalog-screen-composition): the list query string, the
//! write context of the signed-in administrator, the store choice of a new record, the translation of refused
//! fields and the redirect back to the saved record's list page.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-007
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-catalog-screen-composition
// @aidlc-adr ADR-admin-shell-list-form-protocol

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::Translator;
use gp247_core::admin_shell::domain::custom_field::Submitted;
use gp247_core::admin_shell::domain::list_query::{ListParams, ListQuery, ListSpec};
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, list_pairs, resolve_state, with_query};
use laravel::db;
use laravel::validation::InvalidInput;
use serde::Serialize;
use std::collections::BTreeMap;

use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::records::{StoreFilter, page_of};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// List state and the record being edited, from the query string.
#[laravel::query]
pub struct CatalogListQuery {
    q: Option<String>,
    sort: Option<String>,
    dir: Option<String>,
    page: Option<u64>,
    per_page: Option<u64>,
    edit: Option<String>,
}

impl CatalogListQuery {
    /// The list state resolved against `spec`.
    pub fn resolve(&self, spec: &ListSpec) -> ListQuery {
        spec.resolve(&ListParams {
            q: self.q.as_deref(),
            sort: self.sort.as_deref(),
            dir: self.dir.as_deref(),
            page: self.page,
            per_page: self.per_page,
        })
    }

    /// Id of the record to open, if any.
    pub fn edit(&self) -> Option<&str> {
        self.edit.as_deref().map(str::trim).filter(|id| !id.is_empty())
    }
}

/// Records to delete.
#[laravel::input]
#[validate(authenticated)]
pub struct CatalogDeletion {
    #[validate(required, max_items(100))]
    pub ids: Vec<String>,
    #[serde(default)]
    pub edit: Option<String>,
    #[serde(default)]
    pub list: Option<ListState>,
}

/// Store a list or lookup of the administrator is limited to.
pub fn store_filter(scope: &AdminStore) -> StoreFilter {
    scope.record_filter().cloned()
}

/// Write context of `user` creating a record: the scope's store, or the store the root administrator of a
/// multi-store site chose (which must exist).
///
/// # Errors
///
/// A `store_id` field error when the root administrator chose no store or an unknown one; database failures.
pub async fn create_context(
    user: &AdminUser,
    scope: &AdminStore,
    chosen: Option<&str>,
    labels: &Translator,
) -> laravel::Result<WriteContext> {
    let refuse = |key: &str| {
        let mut errors = InvalidInput::new();
        errors.add("store_id", labels.get(key, &[]));
        errors
    };
    let store = scope
        .creation_store(chosen)
        .map_err(|_| refuse("admin.catalog.rule.required"))?;
    if scope.picker_visible() {
        let id = store.as_str().to_string();
        let exists = db::query!("SELECT 1 FROM gp247_admin_store WHERE id = {id}")
            .scalar::<i32>()
            .await?
            .is_some();
        if !exists {
            return Err(refuse("admin.catalog.rule.unknown").into());
        }
    }
    Ok(WriteContext::admin(store, user.id.clone(), scope.is_root()))
}

/// Write context of `user` on a record owned by `owner` (store of the row, checked by the caller's scoped lookup).
pub fn owner_context(user: &AdminUser, scope: &AdminStore, owner: &str) -> WriteContext {
    let store = gp247_core::kernel::StoreId::parse(owner).unwrap_or_else(|_| scope.store().clone());
    WriteContext::admin(store, user.id.clone(), scope.is_root())
}

/// A store offered to the root administrator of a multi-store site.
#[derive(Debug, Serialize, db::FromRow)]
pub struct StoreChoice {
    /// Store id.
    pub value: String,
    /// Store code (or id when it has none).
    pub label: String,
}

/// Stores offered when a new record needs one, only to the root administrator of a multi-store site.
///
/// # Errors
///
/// Database failures.
pub async fn store_choices(scope: &AdminStore) -> laravel::Result<Option<Vec<StoreChoice>>> {
    if !scope.picker_visible() {
        return Ok(None);
    }
    let stores = db::query!(
        "SELECT id AS value, COALESCE(NULLIF(code, ''), id) AS label FROM gp247_admin_store WHERE id <> '0' ORDER BY id"
    )
    .select_as::<StoreChoice>()
    .await?;
    Ok(Some(stores))
}

/// Storefront-shared labels (`product.*`) the product screens show; the admin client dictionary only carries
/// `admin.*`, `action.*` and `validation.*`, so the server translates these and sends them with the page.
pub const PRODUCT_LABELS: [&str; 44] = [
    "product.attribute",
    "product.base_unit_hint",
    "product.brand",
    "product.build",
    "product.category",
    "product.content",
    "product.cost",
    "product.date_available",
    "product.description",
    "product.download_path",
    "product.group",
    "product.height",
    "product.image",
    "product.keyword",
    "product.kind",
    "product.kind_bundle",
    "product.kind_group",
    "product.kind_single",
    "product.length",
    "product.length_class",
    "product.minimum",
    "product.name",
    "product.price",
    "product.price_promotion",
    "product.price_promotion_end",
    "product.price_promotion_start",
    "product.promotion",
    "product.sku",
    "product.sold",
    "product.sort",
    "product.status",
    "product.approve",
    "product.stock",
    "product.supplier",
    "product.tag",
    "product.tag_download",
    "product.tag_physical",
    "product.tags",
    "product.tags_help",
    "product.tags_placeholder",
    "product.tax",
    "product.weight",
    "product.weight_class",
    "product.width",
];

/// `keys` translated in the current language, for a page's `labels` prop.
pub fn labels_of(keys: &[&str], labels: &Translator) -> std::collections::BTreeMap<String, String> {
    keys.iter()
        .map(|key| ((*key).to_string(), labels.get(key, &[])))
        .collect()
}

/// Translated message of a refused field.
pub fn rule_message(rule: &CatalogRule, labels: &Translator) -> String {
    let key = |name: &str| format!("admin.catalog.rule.{name}");
    match rule {
        CatalogRule::Required => labels.get(&key("required"), &[]),
        CatalogRule::TooLong { max } => labels.get(&key("too_long"), &[("max", &max.to_string())]),
        CatalogRule::TooMany { max } => labels.get(&key("too_many"), &[("max", &max.to_string())]),
        CatalogRule::BookFull { max } => labels.get(&key("book_full"), &[("max", &max.to_string())]),
        CatalogRule::StockMoved { now } => labels.get(&key("stock_moved"), &[("now", now)]),
        CatalogRule::Taken => labels.get(&key("taken"), &[]),
        CatalogRule::Unknown => labels.get(&key("unknown"), &[]),
        CatalogRule::OtherStore => labels.get(&key("other_store"), &[]),
        CatalogRule::NotNumber => labels.get(&key("not_number"), &[]),
        CatalogRule::NotInteger => labels.get(&key("not_integer"), &[]),
        CatalogRule::BelowMinimum { min } => labels.get(&key("below_minimum"), &[("min", min)]),
        CatalogRule::TooLarge => labels.get(&key("too_large"), &[]),
        CatalogRule::NotDate => labels.get(&key("not_date"), &[]),
        CatalogRule::EndsBeforeStart => labels.get(&key("ends_before_start"), &[]),
        CatalogRule::NotAllowed => labels.get(&key("not_allowed"), &[]),
        CatalogRule::NotUrl => labels.get(&key("not_url"), &[]),
        CatalogRule::NotEmail => labels.get(&key("not_email"), &[]),
        CatalogRule::NotPath => labels.get(&key("not_path"), &[]),
        CatalogRule::SelfReference => labels.get(&key("self_reference"), &[]),
        CatalogRule::Duplicate => labels.get(&key("duplicate"), &[]),
        CatalogRule::GroupChild => labels.get(&key("group_child"), &[]),
        CatalogRule::CategoryCycle => labels.get(&key("category_cycle"), &[]),
        CatalogRule::SuffixExhausted => labels.get(&key("suffix_exhausted"), &[]),
        CatalogRule::InUse { holders } => labels.get(&key("in_use"), &[("holders", &holders.join(", "))]),
        CatalogRule::RootOnly => labels.get(&key("root_only"), &[]),
        CatalogRule::PluginFailed { key: plugin } => labels.get(&key("plugin_failed"), &[("plugin", plugin)]),
        CatalogRule::Explained { key: message, count } => {
            labels.get(message, &[("count", &count.map(|n| n.to_string()).unwrap_or_default())])
        }
        CatalogRule::Worded { message } => message.clone(),
    }
}

/// Every refused field as validation errors (the form shows the first message of each field).
pub fn field_errors(problems: &[CatalogProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        errors.add(problem.field.clone(), rule_message(&problem.rule, labels));
    }
    errors
}

/// Custom field values as posted: single values by code, and the ticked values of checkbox fields by code.
pub fn submitted_custom_fields(
    single: BTreeMap<String, Option<String>>,
    lists: BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Submitted> {
    let mut values: BTreeMap<String, Submitted> = single
        .into_iter()
        .map(|(code, value)| (code, Submitted::One(value.unwrap_or_default())))
        .collect();
    values.extend(lists.into_iter().map(|(code, ticked)| (code, Submitted::Many(ticked))));
    values
}

/// The list query posted back by a form, resolved against `spec`.
pub fn posted_list(spec: &ListSpec, state: Option<&ListState>) -> ListQuery {
    resolve_state(spec, state)
}

/// `base` with the list state of `query`, opening `edit` when given.
pub fn list_url(base: &str, query: &ListQuery, edit: Option<String>) -> String {
    with_query(base, &list_pairs(query, edit))
}

/// Page of the list holding `id`: searched among `ids` (in list order), else page 1.
pub fn page_holding(ids: &[String], query: &ListQuery, id: &str) -> u64 {
    page_of(ids, query.per_page, id).unwrap_or(1)
}

/// Last page of a list of `rows` rows (at least 1).
pub fn last_page(rows: u64, query: &ListQuery) -> u64 {
    rows.div_ceil(query.per_page.max(1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gp247_core::admin_shell::domain::list_query::SortDir;

    fn query(per_page: u64) -> ListQuery {
        ListQuery {
            keyword: None,
            sort: "sort",
            dir: SortDir::Asc,
            page: 1,
            per_page,
        }
    }

    #[test]
    fn a_saved_record_is_found_on_its_page() {
        let ids: Vec<String> = ["a", "b", "c", "d", "e"].map(String::from).into();
        assert_eq!(page_holding(&ids, &query(2), "e"), 3);
        assert_eq!(page_holding(&ids, &query(2), "zz"), 1);
        assert_eq!(last_page(5, &query(2)), 3);
        assert_eq!(last_page(0, &query(2)), 1);
    }
}
