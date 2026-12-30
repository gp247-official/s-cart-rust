//! The product page: the card plus images, attribute options with their add-on prices, categories, the cleaned
//! content and related products — a fixed number of queries.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-story US-TPL-product-tag-display
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-adr ADR-storefront-rich-content-output

use gp247_front::storefront::domain::rich_content::clean;
use laravel::db;
use laravel::numeric::Decimal;
use serde::Serialize;

use super::catalog_read::{CardContext, NamedLink, ProductCard, cards};
use super::display_currency::shown;

/// One attribute option of the product page.
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttributeOption {
    /// Option id (the form value).
    pub id: String,
    /// Option name.
    pub name: String,
    /// Add-on price in the display currency (`0` when none).
    pub add_price: String,
}

/// One attribute group of the product page (`attribute_groups[]`).
///
/// AI-DLC: unit storefront · story US-LW-order-line-effective-price
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AttributeGroup {
    /// Group id (the form field `attr[<id>]`).
    pub id: String,
    /// Group name.
    pub name: String,
    /// Option names (the data map's short form).
    pub values: Vec<String>,
    /// Options with ids and prices.
    pub options: Vec<AttributeOption>,
}

/// The product of a product page (`product`).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProductDetail {
    /// Card fields.
    #[serde(flatten)]
    pub card: ProductCard,
    /// Meta keywords.
    pub keyword: String,
    /// Content, cleaned HTML.
    pub content_html: String,
    /// Image paths (the main image first).
    pub images: Vec<String>,
    /// Attribute groups to choose from.
    pub attribute_groups: Vec<AttributeGroup>,
    /// Categories of the product.
    pub categories: Vec<NamedLink>,
    /// Tags of the product; none when the shop shows no tags.
    pub tags: Vec<NamedLink>,
    /// Category ids (related products, breadcrumbs).
    #[serde(skip)]
    pub category_ids: Vec<String>,
}

#[derive(Debug, Clone, db::FromRow)]
struct TextRow {
    id: String,
    keyword: String,
    content: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct OptionRow {
    id: String,
    name: String,
    add_price: String,
    group_id: String,
    group_name: String,
}

#[derive(Debug, Clone, db::FromRow)]
struct CategoryRow {
    id: String,
    alias: String,
    name: String,
}

/// The product page of `alias`, or `None` when the store has no such product for sale display.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn find(context: &CardContext<'_>, alias: &str) -> laravel::Result<Option<ProductDetail>> {
    let (store, lang, alias) = (context.store.as_str(), context.locale.as_str(), alias.to_string());
    let Some(text) = db::query!(
        "SELECT p.id, COALESCE(d.keyword, '') AS keyword, COALESCE(d.content, '') AS content
         FROM gp247_shop_product p
         JOIN gp247_shop_product_description d ON d.product_id = p.id AND d.lang = {lang}
         WHERE p.alias = {alias} AND p.store_id = {store} AND p.status = 1 AND p.approve = 1
         ORDER BY p.id LIMIT 1"
    )
    .select_as::<TextRow>()
    .await?
    .into_iter()
    .next() else {
        return Ok(None);
    };
    let Some(card) = cards(context, std::slice::from_ref(&text.id)).await?.into_iter().next() else {
        return Ok(None);
    };
    let id = text.id.clone();
    let images = db::query!("SELECT image FROM gp247_shop_product_image WHERE product_id = {id} ORDER BY id")
        .select_as::<String>()
        .await?;
    let categories = db::query!(
        "SELECT c.id, c.alias, d.name FROM gp247_shop_product_category pc
         JOIN gp247_shop_category c ON c.id = pc.category_id AND c.status = 1 AND c.store_id = {store}
         JOIN gp247_shop_category_description d ON d.category_id = c.id AND d.lang = {lang}
         WHERE pc.product_id = {id} ORDER BY c.sort, c.id"
    )
    .select_as::<CategoryRow>()
    .await?;
    let main = std::iter::once(card.image_url.clone()).filter(|image| !image.is_empty());
    Ok(Some(ProductDetail {
        keyword: text.keyword,
        content_html: clean(&text.content),
        images: main.chain(images).collect(),
        attribute_groups: attribute_groups(context, &text.id).await?,
        categories: categories
            .iter()
            .map(|category| NamedLink {
                name: category.name.clone(),
                url: context.urls.category(&category.alias),
            })
            .collect(),
        tags: tags(context, &text.id).await?,
        category_ids: categories.into_iter().map(|category| category.id).collect(),
        card,
    }))
}

/// Tags of product `id` that are switched on, in the order of the shop.
async fn tags(context: &CardContext<'_>, id: &str) -> laravel::Result<Vec<NamedLink>> {
    if !context.settings.tags {
        return Ok(Vec::new());
    }
    let (store, id) = (context.store.as_str(), id.to_string());
    let rows = db::query!(
        "SELECT t.name, t.alias FROM gp247_shop_product_tag_pivot pt
         JOIN gp247_shop_product_tag t ON t.id = pt.tag_id AND t.status = 1 AND t.store_id = {store}
         WHERE pt.product_id = {id} ORDER BY t.sort, t.name"
    )
    .select_as::<(String, String)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(name, alias)| NamedLink {
            url: context.urls.tag(&alias),
            name,
        })
        .collect())
}

/// Active attribute options of product `id`, grouped.
async fn attribute_groups(context: &CardContext<'_>, id: &str) -> laravel::Result<Vec<AttributeGroup>> {
    let id = id.to_string();
    let rows = db::query!(
        "SELECT a.id::text AS id, a.name, COALESCE(a.add_price, 0)::text AS add_price,
                a.attribute_group_id::text AS group_id, g.name AS group_name
         FROM gp247_shop_product_attribute a
         JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id AND g.status = 1
         WHERE a.product_id = {id} AND a.status = 1
         ORDER BY g.sort, g.id, a.sort, a.id"
    )
    .select_as::<OptionRow>()
    .await?;
    let mut groups: Vec<AttributeGroup> = Vec::new();
    for row in rows {
        let add: Decimal = row.add_price.parse().unwrap_or_else(|_| Decimal::from(0));
        let option = AttributeOption {
            id: row.id,
            name: row.name.clone(),
            add_price: if context.settings.sale.show_price {
                shown(context.currency, &add)
            } else {
                "0".to_string()
            },
        };
        match groups.iter_mut().find(|group| group.id == row.group_id) {
            Some(group) => {
                group.values.push(row.name);
                group.options.push(option);
            }
            None => groups.push(AttributeGroup {
                id: row.group_id,
                name: row.group_name,
                values: vec![row.name],
                options: vec![option],
            }),
        }
    }
    Ok(groups)
}

/// Up to `limit` other products of the same categories, newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn related(
    context: &CardContext<'_>,
    product: &ProductDetail,
    limit: u64,
) -> laravel::Result<Vec<ProductCard>> {
    if product.category_ids.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }
    let (store, own, categories) = (
        context.store.as_str(),
        product.card.id.clone(),
        product.category_ids.clone(),
    );
    let ids = db::query!(
        "SELECT p.id FROM gp247_shop_product p
         WHERE p.store_id = {store} AND p.status = 1 AND p.approve = 1 AND p.id <> {own}
           AND EXISTS (SELECT 1 FROM gp247_shop_product_category pc WHERE pc.product_id = p.id AND pc.category_id IN ({...categories}))
         ORDER BY p.created_at DESC NULLS LAST, p.id LIMIT {limit}"
    )
    .select_as::<String>()
    .await?;
    cards(context, &ids).await
}

/// Counts a view of product `id`; a failure is logged, the page still shows.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn count_view(id: &str) {
    let id = id.to_string();
    let counted = db::query!(
        "UPDATE gp247_shop_product SET view = COALESCE(view, 0) + 1, date_lastview = CURRENT_TIMESTAMP WHERE id = {id}"
    )
    .update()
    .await;
    if let Err(error) = counted {
        tracing::warn!(%error, "product view not counted");
    }
}
