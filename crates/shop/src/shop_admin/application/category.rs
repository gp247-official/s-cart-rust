//! Categories (US-SADM-002, S-Cart PHP `CategoryWriter`): image, alias, parent, top flag, status, sort and a name,
//! keywords and description per active language. A category never sits under itself or a descendant (L6), its
//! parent belongs to the same store, and deleting it takes it off products and leaves its sub-categories (as PHP).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-catalog-service-layer
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use std::collections::BTreeMap;

use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::context::{WriteContext, WriteOutcome};
use super::events::{CatalogChanged, catalog_changed};
use super::records::{StoreFilter, active_languages, alias_taken, ordered, scoped, visible_ids};
use crate::seo::hooks as seo_hooks;
use crate::shop_admin::domain::catalog_rules::parent_allowed;
use crate::shop_admin::domain::problems::{
    CatalogProblem, CatalogRule, Problems, flag, optional_path, optional_text, required_text,
};
use crate::shop_admin::domain::product_numbers::sort_order;
use crate::shop_admin::domain::text::catalog_alias;
use gp247_front::seo::application::content_meta::{SeoMetaValues, SeoPanelInput};

/// Table of categories.
pub const TABLE: &str = "gp247_shop_category";
/// Table of category texts per language.
pub const DESCRIPTIONS: &str = "gp247_shop_category_description";
/// Longest name (PHP rule).
pub const NAME_MAX: usize = 200;
/// Longest keywords.
pub const KEYWORD_MAX: usize = 200;
/// Longest description.
pub const DESCRIPTION_MAX: usize = 500;
/// Longest image path.
pub const IMAGE_MAX: usize = 255;

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.category.title",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "alias",
        label: "admin.catalog.alias",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "sort",
        label: "admin.category.sort",
        sortable: true,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "admin.category.status",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; categories are ordered by sort position.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "sort",
    default_dir: SortDir::Asc,
};

/// A category as the list shows it, named in the admin language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CategoryRow {
    /// Id.
    pub id: String,
    /// Name in the admin language (empty when untranslated).
    pub name: String,
    /// URL alias.
    pub alias: String,
    /// Image path.
    pub image: Option<String>,
    /// Parent id, `None` at the top of the tree (or when the parent was deleted, as PHP keeps the orphan).
    pub parent: Option<String>,
    /// `1` shown in the top menu.
    pub top: i32,
    /// `1` shown on the storefront.
    pub status: i16,
    /// Sort position.
    pub sort: i32,
    /// Owning store.
    pub store_id: String,
}

/// Texts of a category in one language.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, db::FromRow)]
pub struct CategoryText {
    /// Language code.
    #[serde(skip)]
    pub lang: String,
    /// Name.
    pub name: String,
    /// Keywords.
    pub keyword: String,
    /// Description.
    pub description: String,
}

/// A category as the edit panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDetail {
    /// The row.
    #[serde(flatten)]
    pub row: CategoryRow,
    /// Texts by language code.
    pub descriptions: BTreeMap<String, CategoryText>,
}

/// A category as the form submits it (texts as typed).
///
/// AI-DLC: unit shop-admin · story US-SADM-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CategoryInput {
    /// Alias; empty derives it from the name of the first language.
    pub alias: String,
    /// Image path.
    pub image: String,
    /// Parent id; empty = top of the tree.
    pub parent: String,
    /// Top-menu switch.
    pub top: String,
    /// Switch.
    pub status: String,
    /// Sort position.
    pub sort: String,
    /// Texts by language code.
    pub descriptions: BTreeMap<String, CategoryText>,
    /// SEO panel of the form (`None`: SEO stays as it is).
    pub seo: Option<SeoPanelInput>,
}

/// A category to choose (parent, product categories), named in the admin language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CategoryChoice {
    /// Id.
    pub id: String,
    /// Name in the admin language, else the alias.
    pub label: String,
    /// Parent id.
    pub parent: Option<String>,
    /// Owning store.
    pub store_id: String,
}

/// Rows of the list named in `locale`.
fn rows(locale: &str) -> db::Builder {
    let locale = locale.to_string();
    db::table(TABLE).select([
        col("id").into(),
        db::raw!(
            "COALESCE((SELECT d.name FROM gp247_shop_category_description d WHERE d.category_id = gp247_shop_category.id AND d.lang = {locale}), '')"
        )
        .alias("name"),
        col("alias").into(),
        col("image").into(),
        db::raw!(
            "CASE WHEN EXISTS (SELECT 1 FROM gp247_shop_category p WHERE p.id = gp247_shop_category.parent) THEN parent END"
        )
        .alias("parent"),
        db::raw!("COALESCE(top, 0)").alias("top"),
        col("status").into(),
        col("sort").into(),
        col("store_id").into(),
    ])
}

/// Categories of the list in state `query`.
fn matching(query: &ListQuery, filter: &StoreFilter, locale: &str) -> db::Builder {
    scoped(rows(locale), "store_id", filter).when_some(query.keyword.clone(), |rows, keyword| {
        let named = db::exists(
            db::table(DESCRIPTIONS)
                .filter(col("gp247_shop_category_description.category_id").eq(col("gp247_shop_category.id")))
                .filter(col("gp247_shop_category_description.name").contains(&keyword)),
        );
        rows.filter(col("alias").contains(&keyword) | named)
    })
}

/// A page of categories.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter, locale: &str) -> laravel::Result<Paginator<CategoryRow>> {
    ordered(matching(query, filter, locale), query, "id")
        .paginate::<CategoryRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the categories in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery, filter: &StoreFilter, locale: &str) -> laravel::Result<Vec<String>> {
    ordered(matching(query, filter, locale), query, "id")
        .pluck::<String>("id")
        .await
}

/// Number of categories in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<u64> {
    matching(query, filter, "").count().await
}

/// Category `id` with its texts, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter, locale: &str) -> laravel::Result<Option<CategoryDetail>> {
    let Some(row) = scoped(rows(locale), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<CategoryRow>()
        .await?
    else {
        return Ok(None);
    };
    let texts = db::query!(
        "SELECT lang, COALESCE(name, '') AS name, COALESCE(keyword, '') AS keyword,
                COALESCE(description, '') AS description
         FROM gp247_shop_category_description WHERE category_id = {id}"
    )
    .select_as::<CategoryText>()
    .await?;
    Ok(Some(CategoryDetail {
        row,
        descriptions: texts.into_iter().map(|text| (text.lang.clone(), text)).collect(),
    }))
}

/// Categories to choose from — of `store`, or of every store when `None` (the root administrator picks the store of
/// a new record) — named in `locale`, in sort order.
///
/// # Errors
///
/// Database failures.
pub async fn choices(store: Option<&str>, locale: &str) -> laravel::Result<Vec<CategoryChoice>> {
    let every = store.is_none();
    let store = store.unwrap_or_default();
    db::query!(
        "SELECT c.id, COALESCE(NULLIF(d.name, ''), c.alias) AS label, c.parent, c.store_id
         FROM gp247_shop_category c
         LEFT JOIN gp247_shop_category_description d ON d.category_id = c.id AND d.lang = {locale}
         WHERE {every} OR c.store_id = {store}
         ORDER BY c.sort, c.id"
    )
    .select_as::<CategoryChoice>()
    .await
}

/// The parent of every category of `store`.
async fn parents(store: &str) -> laravel::Result<BTreeMap<String, String>> {
    #[derive(db::FromRow)]
    struct Link {
        id: String,
        parent: String,
    }
    Ok(
        db::query!("SELECT id, COALESCE(parent, '') AS parent FROM gp247_shop_category WHERE store_id = {store}")
            .select_as::<Link>()
            .await?
            .into_iter()
            .map(|link| (link.id, link.parent))
            .collect(),
    )
}

/// A category checked against the field rules.
struct Reviewed {
    alias: String,
    image: String,
    parent: Option<String>,
    top: i32,
    status: i16,
    sort: i32,
    texts: Vec<CategoryText>,
    seo: Option<SeoMetaValues>,
}

/// Checks the texts of every active language.
async fn review_texts(input: &CategoryInput, problems: &mut Problems) -> laravel::Result<Vec<CategoryText>> {
    let mut texts = Vec::new();
    for language in active_languages().await? {
        let typed = input.descriptions.get(&language.code).cloned().unwrap_or_default();
        let at = |field: &str| format!("descriptions.{}.{field}", language.code);
        let name = problems.take(at("name"), required_text(&typed.name, NAME_MAX));
        let keyword = problems.take(at("keyword"), optional_text(&typed.keyword, KEYWORD_MAX));
        let description = problems.take(at("description"), optional_text(&typed.description, DESCRIPTION_MAX));
        if let (Some(name), Some(keyword), Some(description)) = (name, keyword, description) {
            texts.push(CategoryText {
                lang: language.code,
                name,
                keyword,
                description,
            });
        }
    }
    Ok(texts)
}

/// Checks the fields, the alias and the parent.
async fn review(
    context: &WriteContext,
    id: Option<&str>,
    input: &CategoryInput,
) -> laravel::Result<Result<Reviewed, Problems>> {
    let mut problems = Problems::new();
    let texts = review_texts(input, &mut problems).await?;
    let image = problems.take("image", optional_path(&input.image, IMAGE_MAX));
    let sort = problems.take("sort", sort_order(&input.sort));
    let fallback = texts.first().map(|text| text.name.clone()).unwrap_or_default();
    let alias = catalog_alias(input.alias.trim(), &fallback);
    let alias = if alias.is_empty() {
        problems.take::<String>("alias", Err(CatalogRule::Required))
    } else if alias_taken(TABLE, &alias, id).await? {
        problems.take::<String>("alias", Err(CatalogRule::Taken))
    } else {
        Some(alias)
    };
    let store = context.store.as_str();
    let parent = match input.parent.trim() {
        "" | "0" => Some(None),
        parent => {
            let links = parents(store).await?;
            if !links.contains_key(parent) {
                problems.take::<Option<String>>("parent", Err(CatalogRule::Unknown))
            } else if id.is_some_and(|id| !parent_allowed(id, parent, &links)) {
                problems.take::<Option<String>>("parent", Err(CatalogRule::CategoryCycle))
            } else {
                Some(Some(parent.to_string()))
            }
        }
    };
    let seo = seo_hooks::review(input.seo.as_ref(), &mut problems).await?;
    Ok(match (image, sort, alias, parent) {
        (Some(image), Some(sort), Some(alias), Some(parent)) if problems.is_empty() => Ok(Reviewed {
            alias,
            image,
            parent,
            top: i32::from(flag(&input.top)),
            status: flag(&input.status),
            sort,
            texts,
            seo,
        }),
        _ => Err(problems),
    })
}

/// Creates (`id` = `None`) or changes a category of `context.store` with its texts.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &CategoryInput,
) -> laravel::Result<WriteOutcome<String>> {
    if let Some(id) = id
        && find(id, &Some(context.store.clone()), "").await?.is_none()
    {
        return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
    }
    let category = match review(context, id, input).await? {
        Ok(category) => category,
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
                        alias: category.alias.as_str(), image: category.image.as_str(), parent: category.parent.clone(),
                        top: category.top, status: category.status, sort: category.sort, updated_at: now,
                    })
                    .await?;
                id.to_string()
            }
            None => {
                let id = laravel::str::uuid7().to_string();
                db::table(TABLE)
                    .insert(values! {
                        id: id.as_str(), alias: category.alias.as_str(), image: category.image.as_str(),
                        parent: category.parent.clone(), top: category.top, status: category.status,
                        sort: category.sort, store_id: store.as_str(), created_at: now.clone(), updated_at: now,
                    })
                    .await?;
                id
            }
        };
        for text in &category.texts {
            let (lang, name, keyword, description) = (&text.lang, &text.name, &text.keyword, &text.description);
            db::query!("DELETE FROM gp247_shop_category_description WHERE category_id = {id} AND lang = {lang}")
                .update()
                .await?;
            db::query!(
                "INSERT INTO gp247_shop_category_description (category_id, lang, name, keyword, description)
                 VALUES ({id}, {lang}, {name}, {keyword}, {description})"
            )
            .insert()
            .await?;
        }
        seo_hooks::saved(
            "category",
            &id,
            &store,
            old_alias.as_deref(),
            &category.alias,
            category.status == 1,
            category.seo.as_ref(),
        )
        .await?;
        CatalogChanged {
            kind: "category",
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

/// Deletes the categories among `ids` the administrator may touch: their texts and product links go too; their
/// sub-categories stay (as PHP).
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
        let gone = seo_hooks::deleting("category", TABLE, &ids).await?;
        // WHY: S-Cart PHP left these values behind (its hook named the table without its prefix).
        gp247_core::admin_shell::application::custom_fields::delete_for(TABLE, &ids).await?;
        db::table(DESCRIPTIONS)
            .filter(col("category_id").is_in(&ids))
            .delete()
            .await?;
        db::table("gp247_shop_product_category")
            .filter(col("category_id").is_in(&ids))
            .delete()
            .await?;
        let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        seo_hooks::deleted("category", &gone).await?;
        CatalogChanged {
            kind: "category",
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
