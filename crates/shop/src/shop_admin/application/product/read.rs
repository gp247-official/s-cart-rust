//! Reads of the product screens: the list (search by sku, alias or name in the admin language, filter by category
//! — US-SADM-product-list-find, ADR-shop-admin-catalog-interim-inputs decision 3), the product as the form shows it,
//! and the choices of the form, all limited to the administrator's stores.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-product-list-find
// @aidlc-story US-SADM-product-attribute-slug
// @aidlc-adr ADR-shop-admin-catalog-interim-inputs
// @aidlc-adr ADR-shop-admin-catalog-store-integrity

use std::collections::BTreeMap;

use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use laravel::pagination::SimplePaginator;
use serde::Serialize;

use super::{ProductText, TABLE};
use crate::shop_admin::application::records::{StoreFilter, ordered, scoped};
use crate::storefront::application::product_search::{
    KeywordMatch, SearchMode, members_condition, resolve, score_expression,
};

/// Columns of the list (S-Cart PHP sorts by sku, price, sort and creation; newest first by default).
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "sku",
        label: "product.sku",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "name",
        label: "product.name",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "alias",
        label: "admin.catalog.alias",
        sortable: false,
        searchable: true,
    },
    ListColumn {
        key: "price",
        label: "product.price",
        sortable: true,
        searchable: false,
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

/// What the list allows.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-list-find
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A product as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProductRow {
    /// Id.
    pub id: String,
    /// Sku.
    pub sku: String,
    /// Name in the admin language.
    pub name: String,
    /// Alias.
    pub alias: String,
    /// Main image.
    pub image: Option<String>,
    /// `0` single, `1` combo, `2` group.
    pub kind: i16,
    /// Price.
    pub price: Decimal,
    /// Stock.
    pub stock: Decimal,
    /// Sort position.
    pub sort: i32,
    /// Switch.
    pub status: i16,
    /// Owning store.
    pub store_id: String,
}

/// Rows of the list named in `locale`.
fn rows(locale: &str) -> db::Builder {
    let locale = locale.to_string();
    db::table(TABLE).select([
        col("id").into(),
        col("sku").into(),
        db::raw!(
            "COALESCE((SELECT d.name FROM gp247_shop_product_description d WHERE d.product_id = gp247_shop_product.id AND d.lang = {locale}), '')"
        )
        .alias("name"),
        col("alias").into(),
        col("image").into(),
        db::raw!("COALESCE(kind, 0)").alias("kind"),
        db::raw!("COALESCE(price, 0)").alias("price"),
        db::raw!("COALESCE(stock, 0)").alias("stock"),
        col("sort").into(),
        col("status").into(),
        col("store_id").into(),
    ])
}

/// What the keyword of the list matches, resolved once per request: the search index when it is ready (word
/// beginnings, without accents, SKU and alias included), else an escaped `ILIKE` on SKU, alias and name
/// (ADR-shop-admin-product-list-search-and-deferred-count).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-list-find
pub async fn keyword_match(query: &ListQuery) -> laravel::Result<KeywordMatch> {
    match query.keyword.as_deref() {
        Some(keyword) => resolve(keyword).await,
        None => Ok(KeywordMatch::NoKeyword),
    }
}

/// Products of the list in state `query`: the keyword (resolved by [`keyword_match`]), the category filter, the
/// administrator's stores.
fn matching(
    query: &ListQuery,
    filter: &StoreFilter,
    locale: &str,
    category: Option<&str>,
    keyword: &KeywordMatch,
) -> db::Builder {
    let lang = locale.to_string();
    let rows = scoped(rows(locale), "store_id", filter);
    let rows = match keyword {
        KeywordMatch::NoKeyword => rows,
        KeywordMatch::Nothing => rows.filter(db::raw!("1 = 0")),
        KeywordMatch::Terms(terms) => rows.filter(members_condition(terms, SearchMode::Admin, locale)),
        KeywordMatch::Like(_) => match query.keyword.clone() {
            Some(keyword) => {
                let named = db::exists(
                    db::table("gp247_shop_product_description")
                        .filter(col("gp247_shop_product_description.product_id").eq(col("gp247_shop_product.id")))
                        .filter(col("gp247_shop_product_description.lang").eq(lang))
                        .filter(col("gp247_shop_product_description.name").contains(&keyword)),
                );
                rows.filter(col("sku").contains(&keyword) | col("alias").contains(&keyword) | named)
            }
            None => rows,
        },
    };
    rows.when_some(category.map(str::to_string), |rows, category| {
        rows.filter(db::exists(
            db::table("gp247_shop_product_category")
                .filter(col("gp247_shop_product_category.product_id").eq(col("gp247_shop_product.id")))
                .filter(col("gp247_shop_product_category.category_id").eq(category)),
        ))
    })
}

/// A page of products, without counting the total (the screen asks for it separately). With `by_relevance` (the
/// administrator typed a keyword and chose no column) products matching the index come best first, as in S-Cart PHP.
///
/// # Errors
///
/// Database failures.
pub async fn list(
    query: &ListQuery,
    filter: &StoreFilter,
    locale: &str,
    category: Option<&str>,
    keyword: &KeywordMatch,
    by_relevance: bool,
) -> laravel::Result<SimplePaginator<ProductRow>> {
    let rows = matching(query, filter, locale, category, keyword);
    let rows = match keyword {
        KeywordMatch::Terms(terms) if by_relevance => {
            rows.order_by(db::Expr::from(score_expression(terms, SearchMode::Admin, locale)).desc())
        }
        _ => rows,
    };
    ordered(rows, query, "id")
        .simple_paginate::<ProductRow>(query.per_page)
        .page(query.page)
        .await
}

/// Number of products in the list.
///
/// # Errors
///
/// Database failures.
pub async fn count(
    query: &ListQuery,
    filter: &StoreFilter,
    locale: &str,
    category: Option<&str>,
    keyword: &KeywordMatch,
) -> laravel::Result<u64> {
    matching(query, filter, locale, category, keyword).count().await
}

/// A product row, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find_row(id: &str, filter: &StoreFilter, locale: &str) -> laravel::Result<Option<ProductRow>> {
    scoped(rows(locale), "store_id", filter)
        .filter(col("id").eq(id.to_string()))
        .first::<ProductRow>()
        .await
}

/// The stored columns the form shows, as text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ProductFields {
    /// Id.
    pub id: String,
    /// Kind number as text.
    pub kind: String,
    /// Sku.
    pub sku: String,
    /// Alias.
    pub alias: String,
    /// Main image.
    pub image: String,
    /// Brand id.
    pub brand_id: String,
    /// Supplier id.
    pub supplier_id: String,
    /// Tax id (`0`, `auto` or id).
    pub tax_id: String,
    /// Delivery type.
    pub product_type: String,
    /// Price.
    pub price: String,
    /// Cost.
    pub cost: String,
    /// Stock.
    pub stock: String,
    /// Sold (shown only).
    pub sold: String,
    /// Minimum order.
    pub minimum: String,
    /// Weight unit.
    pub weight_class: String,
    /// Weight.
    pub weight: String,
    /// Length unit.
    pub length_class: String,
    /// Length.
    pub length: String,
    /// Width.
    pub width: String,
    /// Height.
    pub height: String,
    /// Switch.
    pub status: String,
    /// Approval.
    pub approve: String,
    /// Sort position.
    pub sort: String,
    /// Day on sale.
    pub date_available: String,
    /// Owning store.
    pub store_id: String,
}

/// A variant as the form shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct VariantView {
    /// Attribute group id.
    pub attribute_group_id: String,
    /// Value.
    pub name: String,
    /// Price added.
    pub add_price: String,
    /// Slug.
    pub slug: String,
    /// Sort position.
    pub sort: String,
}

/// A combo component or group member as the form shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    /// Product id.
    pub product_id: String,
    /// Units (combos).
    pub quantity: String,
    /// Sku, for the label.
    pub sku: String,
}

/// The promotion as the form shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PromotionView {
    /// Price.
    pub price: String,
    /// Start.
    pub date_start: String,
    /// End.
    pub date_end: String,
}

/// A product as the form shows it.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDetail {
    /// Columns.
    #[serde(flatten)]
    pub fields: ProductFields,
    /// Texts by language code.
    pub descriptions: BTreeMap<String, ProductText>,
    /// Category ids.
    pub categories: Vec<String>,
    /// Further images.
    pub images: Vec<String>,
    /// Variants.
    pub variants: Vec<VariantView>,
    /// Combo components.
    pub build: Vec<MemberView>,
    /// Group members.
    pub group: Vec<MemberView>,
    /// Promotion, if any.
    pub promotion: Option<PromotionView>,
    /// Download path.
    pub download_path: String,
    /// Tags, comma separated.
    pub tags: String,
}

/// Product `id` as the form shows it, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<ProductDetail>> {
    let mut fields = db::query!(
        "SELECT id, COALESCE(kind, 0)::text AS kind, sku, alias, COALESCE(image, '') AS image,
                COALESCE(brand_id, '0') AS brand_id, COALESCE(supplier_id, '0') AS supplier_id,
                COALESCE(tax_id, '0') AS tax_id, COALESCE(product_type, '') AS product_type,
                COALESCE(price, 0)::text AS price, COALESCE(cost, 0)::text AS cost, COALESCE(stock, 0)::text AS stock,
                COALESCE(sold, 0)::text AS sold, COALESCE(minimum, 0)::text AS minimum,
                COALESCE(weight_class, '') AS weight_class, COALESCE(weight, 0)::text AS weight,
                COALESCE(length_class, '') AS length_class, COALESCE(length, 0)::text AS length,
                COALESCE(width, 0)::text AS width, COALESCE(height, 0)::text AS height,
                status::text AS status, approve::text AS approve, sort::text AS sort,
                COALESCE(date_available::text, '') AS date_available, store_id
         FROM gp247_shop_product WHERE id = {id}"
    )
    .select_as::<ProductFields>()
    .await?;
    let Some(fields) = fields.pop() else {
        return Ok(None);
    };
    if let Some(store) = filter
        && store.as_str() != fields.store_id
    {
        return Ok(None);
    }
    let texts = db::query!(
        "SELECT lang, COALESCE(name, '') AS name, COALESCE(keyword, '') AS keyword,
                COALESCE(description, '') AS description, COALESCE(content, '') AS content
         FROM gp247_shop_product_description WHERE product_id = {id}"
    )
    .select_as::<ProductText>()
    .await?;
    let categories =
        db::query!("SELECT category_id FROM gp247_shop_product_category WHERE product_id = {id} ORDER BY category_id")
            .select_as::<String>()
            .await?;
    let images = db::query!("SELECT image FROM gp247_shop_product_image WHERE product_id = {id} ORDER BY id")
        .select_as::<String>()
        .await?;
    let variants = db::query!(
        "SELECT attribute_group_id::text AS attribute_group_id, name, add_price::text AS add_price, slug, sort::text AS sort
         FROM gp247_shop_product_attribute WHERE product_id = {id} ORDER BY sort, id"
    )
    .select_as::<VariantView>()
    .await?;
    let build = db::query!(
        "SELECT b.product_id, b.quantity::text AS quantity, COALESCE(p.sku, b.product_id) AS sku
         FROM gp247_shop_product_build b LEFT JOIN gp247_shop_product p ON p.id = b.product_id
         WHERE b.build_id = {id} ORDER BY sku"
    )
    .select_as::<MemberView>()
    .await?;
    let group = db::query!(
        "SELECT g.product_id, '1' AS quantity, COALESCE(p.sku, g.product_id) AS sku
         FROM gp247_shop_product_group g LEFT JOIN gp247_shop_product p ON p.id = g.product_id
         WHERE g.group_id = {id} ORDER BY sku"
    )
    .select_as::<MemberView>()
    .await?;
    let promotion = db::query!(
        "SELECT price_promotion::text AS price, COALESCE(to_char(date_start, 'YYYY-MM-DD\"T\"HH24:MI'), '') AS date_start,
                COALESCE(to_char(date_end, 'YYYY-MM-DD\"T\"HH24:MI'), '') AS date_end
         FROM gp247_shop_product_promotion WHERE product_id = {id}"
    )
    .select_as::<PromotionView>()
    .await?
    .into_iter()
    .next();
    let download_path = db::query!("SELECT path FROM gp247_shop_product_download WHERE product_id = {id} LIMIT 1")
        .select_as::<String>()
        .await?
        .into_iter()
        .next()
        .unwrap_or_default();
    let tags = db::query!(
        "SELECT t.name FROM gp247_shop_product_tag_pivot p JOIN gp247_shop_product_tag t ON t.id = p.tag_id
         WHERE p.product_id = {id} ORDER BY t.sort, t.name"
    )
    .select_as::<String>()
    .await?
    .join(", ");
    Ok(Some(ProductDetail {
        fields,
        descriptions: texts.into_iter().map(|text| (text.lang.clone(), text)).collect(),
        categories,
        images,
        variants,
        build,
        group,
        promotion,
        download_path,
        tags,
    }))
}

/// A record to choose in the product form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Choice {
    /// Value posted.
    pub value: String,
    /// Label shown.
    pub label: String,
}

/// Brands, suppliers and taxes of `store` for the product form.
///
/// # Errors
///
/// Database failures.
pub async fn reference_choices(store: &str) -> laravel::Result<(Vec<Choice>, Vec<Choice>, Vec<Choice>)> {
    let brands = db::query!(
        "SELECT id AS value, name AS label FROM gp247_shop_brand WHERE store_id = {store} ORDER BY sort, name"
    )
    .select_as::<Choice>()
    .await?;
    let suppliers = db::query!(
        "SELECT id AS value, name AS label FROM gp247_shop_supplier WHERE store_id = {store} ORDER BY sort, name"
    )
    .select_as::<Choice>()
    .await?;
    let taxes = db::query!(
        "SELECT id::text AS value, name || ' (' || trim(trailing '.' from trim(trailing '0' from value::text)) || '%)' AS label
         FROM gp247_shop_tax WHERE store_id = {store} ORDER BY name"
    )
    .select_as::<Choice>()
    .await?;
    Ok((brands, suppliers, taxes))
}

/// Slugs already used by each attribute group of `store` (suggestions of the variant slug field).
///
/// # Errors
///
/// Database failures.
pub async fn slug_suggestions(store: &str) -> laravel::Result<BTreeMap<String, Vec<String>>> {
    #[derive(db::FromRow)]
    struct Used {
        group_id: String,
        slug: String,
    }
    let used = db::query!(
        "SELECT DISTINCT a.attribute_group_id::text AS group_id, a.slug
         FROM gp247_shop_product_attribute a JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id
         WHERE g.store_id = {store} AND a.slug <> '' ORDER BY 1, 2"
    )
    .select_as::<Used>()
    .await?;
    let mut by_group: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in used {
        by_group.entry(row.group_id).or_default().push(row.slug);
    }
    Ok(by_group)
}

/// Products of `store` a combo or group may list, found by sku or alias (at least 2 characters, at most 15):
/// groups and the product itself are left out.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn member_candidates(store: &str, keyword: &str, except: Option<&str>) -> laravel::Result<Vec<Choice>> {
    let keyword = keyword.trim();
    if keyword.chars().count() < 2 {
        return Ok(Vec::new());
    }
    db::table(TABLE)
        .select([
            col("id").alias("value"),
            db::raw!("sku || ' — ' || alias").alias("label"),
        ])
        .filter(col("store_id").eq(store.to_string()))
        .filter(db::raw!("COALESCE(kind, 0) <> 2"))
        .filter(col("sku").contains(keyword) | col("alias").contains(keyword))
        .when_some(except.map(str::to_string), |rows, id| rows.filter(col("id").ne(id)))
        .order_by(col("sku").asc())
        .limit(15)
        .get::<Choice>()
        .await
}
