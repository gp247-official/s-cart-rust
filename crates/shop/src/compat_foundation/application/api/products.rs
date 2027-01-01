//! What a product tells beyond its own row: prices, pictures, choices, stock, categories and brand — one query per kind of
//! data for the whole page.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-include-relations
// @aidlc-story US-api-commerce-product-purchase-data
// @aidlc-story US-LW-order-line-effective-price
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use std::collections::{HashMap, HashSet};

use gp247_core::admin_shell::application::media_library::thumbnail_url;
use gp247_core::compat_foundation::application::api::query::{ApiQuery, FilterValue};
use gp247_core::compat_foundation::application::api::reading::{
    Matches, Reader, Record, contains, json_number, records,
};
use gp247_front::seo::application::head::absolute;
use gp247_front::storefront::domain::rich_content::clean;
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use super::resources::{BRAND, CATEGORY, PRODUCT};
use crate::storefront::application::catalog_read::{catalog_now, promotions};
use crate::storefront::application::listing::visible;
use crate::storefront::application::product_search::{KeywordMatch, found_with_scores, resolve};
use crate::storefront::application::settings::{StorefrontSettings, storefront_settings};
use crate::storefront::domain::effective_price::ProductPrice;

/// Shown for a record without a picture.
pub const NO_IMAGE: &str = "/vendor/front/images/no-image.png";

/// Products `reader` may see: for a visitor those the shop lists.
///
/// # Errors
///
/// `422` when a visitor filters or sorts by a price the shop does not tell; settings failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn rows(reader: &Reader) -> laravel::Result<db::Builder> {
    let rows = if reader.view.admin {
        reader.scoped(&PRODUCT)
    } else {
        let settings = storefront_settings(&reader.store).await?;
        if !settings.sale.show_price {
            refuse_price_questions(&reader.query)?;
        }
        visible(
            reader.store.as_str(),
            reader.site_locale.as_str(),
            settings.hides_out_of_stock(),
        )
    };
    Ok(match reader.query.filter("category_id") {
        Some(FilterValue::Text(category)) => {
            let category = category.clone();
            rows.filter(db::raw!(
                "EXISTS (SELECT 1 FROM gp247_shop_product_category pc WHERE pc.product_id = gp247_shop_product.id AND pc.category_id = {category})"
            ))
        }
        _ => rows,
    })
}

/// Refuses what would give away a price the shop only tells on request: asked often enough, "costs less than" and "in the
/// order of price" tell it to the cent.
fn refuse_price_questions(query: &ApiQuery) -> Result<(), InvalidInput> {
    let mut wrong = InvalidInput::new();
    if query.filter("price_min").is_some() || query.filter("price_max").is_some() {
        wrong.add(
            "filter",
            "This shop gives its prices on request: products cannot be filtered by price.",
        );
    }
    if query.sort.is_some_and(|(column, _)| column == "price") {
        wrong.add(
            "sort",
            "This shop gives its prices on request: products cannot be sorted by price.",
        );
    }
    if wrong.is_empty() { Ok(()) } else { Err(wrong) }
}

/// `rows` whose name, SKU or texts match `term`, best first, found as the shop's own search finds them.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub async fn search(reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
    // WHY only a language that was asked for: without one, a product is found by its name in any of them, as in S-Cart PHP.
    let lang = reader.query.lang.as_ref().map(|_| reader.locale.as_str());
    Ok(match resolve(term).await? {
        KeywordMatch::NoKeyword => rows.into(),
        KeywordMatch::Nothing => rows.filter(db::raw!("1 = 0")).into(),
        KeywordMatch::Terms(terms) => Matches {
            rows: rows.join(
                found_with_scores(&terms, lang),
                col("found.product_id").eq(col("gp247_shop_product.id")),
            ),
            rank: Some(db::raw!("found.score")),
        },
        KeywordMatch::Like(_) => {
            let mut named = db::table("gp247_shop_product_description")
                .select(["product_id"])
                .filter(contains("name", term));
            if let Some(lang) = lang {
                named = named.filter(col("lang").eq(lang));
            }
            rows.filter(contains("sku", term) | col("id").is_in(named)).into()
        }
    })
}

/// Works out the made fields and the includes of `products`.
///
/// # Errors
///
/// Database, settings or storage failures.
///
/// AI-DLC: unit compat-foundation · story US-api-commerce-product-purchase-data
pub async fn complete(reader: &Reader, products: &mut [Record]) -> laravel::Result<()> {
    let chosen = &reader.query.selection;
    let ids: Vec<String> = products.iter().map(|product| product.id().to_owned()).collect();
    let settings = storefront_settings(&reader.store).await?;
    let priced = reader.view.admin || settings.sale.show_price;
    if chosen.wants("price") || chosen.wants("price_final") {
        add_prices(reader, products, &ids, priced).await?;
    }
    if chosen.wants("attributes") {
        let mut groups = attributes(&ids, priced).await?;
        set_all(products, "attributes", |id| {
            json!(groups.remove(id).unwrap_or_default())
        });
    }
    if chosen.wants("images") {
        // WHY empty in a list: reading them is asked for with `include=images`; the field alone says there may be more.
        let asked = reader.view.detail || chosen.includes("images");
        let mut images = if asked { images(&ids).await? } else { HashMap::new() };
        set_all(products, "images", |id| json!(images.remove(id).unwrap_or_default()));
    }
    if chosen.wants("category_ids") || chosen.includes("categories") {
        add_categories(reader, products, &ids).await?;
    }
    if chosen.includes("brand") {
        add_brands(reader, products).await?;
    }
    for product in products {
        if chosen.wants("stock_status") {
            let stock = product.column::<Option<Decimal>>("stock")?;
            product.set("stock_status", json!(stock_status(&settings, stock)));
        }
        if chosen.wants("image_sizes") {
            let sizes = image_sizes(product.column::<Option<String>>("image")?).await?;
            product.set("image_sizes", sizes);
        }
        if !reader.view.admin
            && let Some(content) = product.text("content")
        {
            // WHY: applications print it as it is, like the shop's own page, which shows it cleaned.
            let content = clean(content);
            product.set("content", json!(content));
        }
    }
    Ok(())
}

/// Sets field `name` of each product to what `value` gives for its id.
fn set_all(products: &mut [Record], name: &str, mut value: impl FnMut(&str) -> Value) {
    for product in products {
        let value = value(product.id());
        product.set(name, value);
    }
}

/// `price` and `price_final` in the base currency; `null` when the shop gives its prices on request.
async fn add_prices(reader: &Reader, products: &mut [Record], ids: &[String], priced: bool) -> laravel::Result<()> {
    let chosen = &reader.query.selection;
    let running = if priced && chosen.wants("price_final") {
        promotions(ids).await?
    } else {
        HashMap::new()
    };
    let now = catalog_now();
    for product in products {
        let list = product.column::<Option<Decimal>>("price")?.unwrap_or_default();
        let price = ProductPrice::at(list, running.get(product.id()), now);
        for (name, amount) in [("price", &price.list), ("price_final", &price.final_price)] {
            if chosen.wants(name) {
                product.set(name, if priced { json_number(amount) } else { Value::Null });
            }
        }
    }
    Ok(())
}

/// Whether a product can be had, without telling how many there are.
fn stock_status(settings: &StorefrontSettings, stock: Option<Decimal>) -> &'static str {
    let untracked = !settings.sale.manage_stock || settings.sale.sell_out_of_stock;
    if untracked || stock.unwrap_or_default() > Decimal::from(0) {
        "in_stock"
    } else {
        "out_of_stock"
    }
}

/// Full addresses of the picture at `path` and of the small one made of it.
async fn image_sizes(path: Option<String>) -> laravel::Result<Value> {
    let path = path.filter(|path| !path.trim().is_empty());
    let original = path.as_deref().unwrap_or(NO_IMAGE);
    let thumb = thumbnail_url(original).await?;
    Ok(json!({ "original": absolute(original), "thumb": absolute(thumb.as_deref().unwrap_or(original)) }))
}

/// One choice of a product.
#[derive(Debug, db::FromRow)]
struct OptionRow {
    product_id: String,
    group_id: String,
    group_name: String,
    name: String,
    add_price: Decimal,
}

/// The choices to make before each of `ids` can be bought. A cart takes `value` as `options[group_id]`.
async fn attributes(ids: &[String], priced: bool) -> laravel::Result<HashMap<String, Vec<Value>>> {
    let ids = ids.to_vec();
    let rows = db::query!(
        "SELECT a.product_id, a.attribute_group_id::text AS group_id, g.name AS group_name, a.name, COALESCE(a.add_price, 0) AS add_price
         FROM gp247_shop_product_attribute a
         JOIN gp247_shop_attribute_group g ON g.id = a.attribute_group_id AND g.status = 1
         WHERE a.product_id IN ({...ids}) AND a.status = 1
         ORDER BY g.sort, g.id, a.sort, a.id"
    )
    .select_as::<OptionRow>()
    .await?;
    let mut found: HashMap<String, Vec<Value>> = HashMap::new();
    for row in rows {
        let groups = found.entry(row.product_id).or_default();
        let at = groups
            .iter()
            .position(|group| group["group_id"] == row.group_id.as_str());
        let at = at.unwrap_or_else(|| {
            groups.push(json!({ "group_id": row.group_id, "name": row.group_name, "required": true, "options": [] }));
            groups.len() - 1
        });
        if let Some(options) = groups[at]["options"].as_array_mut() {
            let add = if priced {
                json_number(&row.add_price)
            } else {
                Value::Null
            };
            options.push(json!({ "value": row.name, "add_price": add }));
        }
    }
    Ok(found)
}

/// Paths of the extra pictures of `ids`.
async fn images(ids: &[String]) -> laravel::Result<HashMap<String, Vec<String>>> {
    let ids = ids.to_vec();
    let rows =
        db::query!("SELECT product_id, image FROM gp247_shop_product_image WHERE product_id IN ({...ids}) ORDER BY id")
            .select_as::<(String, String)>()
            .await?;
    let mut images: HashMap<String, Vec<String>> = HashMap::new();
    for (product, image) in rows {
        images.entry(product).or_default().push(image);
    }
    Ok(images)
}

/// `category_ids`, and the categories themselves when they were asked for; a visitor is told those that are switched on.
async fn add_categories(reader: &Reader, products: &mut [Record], ids: &[String]) -> laravel::Result<()> {
    let chosen = &reader.query.selection;
    let ids = ids.to_vec();
    let links = db::query!(
        "SELECT product_id, category_id FROM gp247_shop_product_category WHERE product_id IN ({...ids}) ORDER BY category_id"
    )
    .select_as::<(String, String)>()
    .await?;
    let wanted: HashSet<&str> = links.iter().map(|(_, category)| category.as_str()).collect();
    let wanted: Vec<&str> = wanted.into_iter().collect();
    let selection = chosen.of(&CATEGORY);
    let categories: HashMap<String, Value> = if wanted.is_empty() {
        HashMap::new()
    } else {
        let rows = if reader.view.admin {
            reader.scoped(&CATEGORY)
        } else {
            reader.active(&CATEGORY)
        };
        let rows = rows.filter(col("id").is_in(&wanted));
        records(&CATEGORY, &selection, rows, &reader.locale)
            .await?
            .into_iter()
            .map(|category| (category.id().to_owned(), category.into_json()))
            .collect()
    };
    let mut by_product: HashMap<String, Vec<&str>> = HashMap::new();
    for (product, category) in &links {
        if categories.contains_key(category) {
            by_product.entry(product.clone()).or_default().push(category);
        }
    }
    for product in products {
        let own = by_product.remove(product.id()).unwrap_or_default();
        if chosen.includes("categories") {
            let told: Vec<&Value> = own.iter().filter_map(|id| categories.get(*id)).collect();
            product.set("categories", json!(told));
        }
        if chosen.wants("category_ids") {
            product.set("category_ids", json!(own));
        }
    }
    Ok(())
}

/// The brand of each product; `null` without one, and for a visitor when it is switched off.
async fn add_brands(reader: &Reader, products: &mut [Record]) -> laravel::Result<()> {
    let mut brand_of = Vec::with_capacity(products.len());
    for product in products.iter() {
        brand_of.push(
            product
                .column::<Option<String>>("brand_id")?
                .filter(|id| !id.is_empty()),
        );
    }
    let wanted: HashSet<&str> = brand_of.iter().flatten().map(String::as_str).collect();
    let wanted: Vec<&str> = wanted.into_iter().collect();
    let brands: HashMap<String, Value> = if wanted.is_empty() {
        HashMap::new()
    } else {
        let rows = if reader.view.admin {
            reader.scoped(&BRAND)
        } else {
            reader.active(&BRAND)
        };
        let rows = rows.filter(col("id").is_in(&wanted));
        records(&BRAND, &reader.query.selection.of(&BRAND), rows, &reader.locale)
            .await?
            .into_iter()
            .map(|brand| (brand.id().to_owned(), brand.into_json()))
            .collect()
    };
    for (product, brand) in products.iter_mut().zip(brand_of) {
        let told = brand.and_then(|id| brands.get(&id).cloned());
        product.set("brand", json!(told));
    }
    Ok(())
}
