//! Saves a product in one transaction, in the S-Cart PHP order: the product row, texts, categories, images,
//! variants, combo / group members, promotion, download, tags (ADR-shop-admin-catalog-service-layer decision 4).
//! A field switched off is not in the column set, so the stored value stays (ADR-shop-admin-product-field-gates).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-tag-input
// @aidlc-adr ADR-shop-admin-catalog-service-layer
// @aidlc-adr ADR-shop-admin-product-field-gates

use gp247_core::admin_shell::application::custom_fields;
use gp247_core::api_sync::application::events::is_recording;
use gp247_core::kernel::UlidIdGenerator;
use laravel::db::{self, col, values};
use laravel::numeric::Decimal;
use serde_json::{Map, Value};

use super::review::{Reviewed, review_fields, review_references};
use super::{ID_PREFIX, ProductInput, TABLE};
use crate::seo::hooks as seo_hooks;
use crate::shop_admin::application::context::{WriteContext, WriteOutcome, custom_field_problems};
use crate::shop_admin::application::events::{ProductChanged, ProductSaved, StockChanged, catalog_changed};
use crate::shop_admin::application::gates::product_gates;
use crate::shop_admin::application::hooks::registered_hooks;
use crate::shop_admin::application::product_tag;
use crate::shop_admin::application::records::active_languages;
use crate::shop_admin::domain::catalog_rules::kind_number;
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule, Problems};

/// Store and stock of an existing product.
#[derive(Debug, db::FromRow)]
struct Current {
    store_id: String,
    stock: Option<Decimal>,
}

/// Creates (`id` = `None`) or changes a product of `context.store`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written); changing a product of another store
/// is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &ProductInput,
) -> laravel::Result<WriteOutcome<String>> {
    let current = match id {
        Some(id) => {
            let row = db::table(TABLE)
                .select(["store_id", "stock"])
                .filter(col("id").eq(id.to_string()))
                .first::<Current>()
                .await?;
            match row {
                Some(row) if row.store_id == context.store.as_str() => Some(row),
                _ => return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)])),
            }
        }
        None => None,
    };
    let gates = product_gates(&context.store).await?;
    let mut problems = Problems::new();
    let Some(mut product) = review_fields(input, &gates, &active_languages().await?, &mut problems) else {
        return Ok(Err(problems.into_vec()));
    };
    let seo = seo_hooks::review(input.seo.as_ref(), &mut problems).await?;
    if !problems.is_empty() {
        return Ok(Err(problems.into_vec()));
    }
    let old_alias = seo_hooks::alias_before(TABLE, id).await?;
    let reference = registered_hooks().await?.reference_store(&context.store).await;
    let refused = review_references(&product, context, reference.as_str(), id).await?;
    if !refused.is_empty() {
        return Ok(Err(refused));
    }
    let custom = match custom_fields::validate(TABLE, &input.custom_fields, id).await? {
        Ok(custom) => custom,
        Err(found) => return Ok(Err(custom_field_problems(found).await?)),
    };
    let store = context.store.as_str().to_string();
    let mut before = current.as_ref().and_then(|row| row.stock.clone());
    let seen: Option<Decimal> = input.stock_seen.trim().parse().ok();
    let recording = is_recording().await;
    let saved = db::transaction(async |_| {
        let was = match id {
            Some(id) if recording => Some(contents(id).await?),
            _ => None,
        };
        let id = match id {
            Some(id) => {
                if let (Some(typed), Some(seen)) = (&product.stock, &seen) {
                    if typed == seen {
                        // WHY not written: orders placed while the form was open took from the stock, and writing the number it
                        // was opened with would give it back.
                        product.stock = None;
                    } else {
                        let now = stock_now(id).await?;
                        if &now != seen {
                            let now = now.normalized().to_string();
                            return Ok(Err(vec![CatalogProblem::new("stock", CatalogRule::StockMoved { now })]));
                        }
                        before = Some(now);
                    }
                }
                update_row(id, &store, &product).await?;
                id.to_string()
            }
            None => insert_row(&store, &product).await?,
        };
        write_parts(&id, &product).await?;
        seo_hooks::saved(
            "product",
            &id,
            &store,
            old_alias.as_deref(),
            &product.alias,
            product.status == 1 && product.approve == 1,
            seo.as_ref(),
        )
        .await?;
        custom_fields::write(&id, &custom).await?;
        ProductSaved {
            id: id.clone(),
            created: current.is_none(),
        }
        .dispatch()
        .await?;
        if let Some(was) = was {
            let fields = changed_fields(&was, &contents(&id).await?);
            if !fields.is_empty() {
                ProductChanged {
                    id: id.clone(),
                    store_id: store.clone(),
                    fields,
                    status: i64::from(product.status),
                }
                .dispatch()
                .await?;
            }
        }
        if let (Some(after), Some(_)) = (&product.stock, &current) {
            let before = before.clone().unwrap_or_else(|| Decimal::from(0));
            if &before != after {
                StockChanged {
                    product_id: id.clone(),
                    store_id: store.clone(),
                    before,
                    after: after.clone(),
                }
                .dispatch()
                .await?;
            }
        }
        Ok(Ok(id))
    })
    .await?;
    if saved.is_err() {
        return Ok(saved);
    }
    catalog_changed().await;
    seo_hooks::committed().await;
    Ok(saved)
}

/// Columns of product `id`, without those that change with every visit, sale or save, and its texts under `descriptions`.
async fn contents(id: &str) -> laravel::Result<Map<String, Value>> {
    let row = db::query!(
        "SELECT (to_jsonb(p) - ARRAY['view', 'date_lastview', 'sold', 'stock', 'created_at', 'updated_at']
                 || jsonb_build_object('descriptions', (SELECT jsonb_agg(to_jsonb(d) ORDER BY d.lang)
                                                        FROM gp247_shop_product_description d WHERE d.product_id = p.id)))::text
         FROM gp247_shop_product p WHERE p.id = {id}"
    )
    .scalar::<String>()
    .await?;
    Ok(row
        .map(|row| serde_json::from_str(&row))
        .transpose()?
        .unwrap_or_default())
}

/// Names of what differs between `before` and `after`. Nothing and an empty text are the same: a form sends one for the other.
fn changed_fields(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<String> {
    let blank = |value: Option<&Value>| value.is_none_or(|value| value.is_null() || value == "");
    after
        .iter()
        .filter(|(name, now)| {
            let was = before.get(*name);
            was != Some(*now) && !(blank(was) && blank(Some(*now)))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// The stock of product `id` as it is now, held still until the transaction ends.
async fn stock_now(id: &str) -> laravel::Result<Decimal> {
    let now = db::query!("SELECT COALESCE(stock, 0) FROM gp247_shop_product WHERE id = {id} FOR UPDATE")
        .scalar::<Decimal>()
        .await?;
    Ok(now.unwrap_or_else(|| Decimal::from(0)))
}

/// Inserts the product row (switched-off columns take their defaults) and returns the new id.
async fn insert_row(store: &str, product: &Reviewed) -> laravel::Result<String> {
    let id: String = UlidIdGenerator.next(ID_PREFIX)?.into();
    let now = laravel::now();
    let zero = Decimal::from(0);
    let (product_type, _) = product
        .product_type
        .clone()
        .unwrap_or_else(|| ("physical".to_string(), None));
    let (weight_class, weight) = product.weight.clone().unwrap_or((String::new(), zero.clone()));
    let (length_class, length, width, height) =
        product
            .dimensions
            .clone()
            .unwrap_or((String::new(), zero.clone(), zero.clone(), zero.clone()));
    db::table(TABLE)
        .insert(values! {
            id: id.as_str(), sku: product.sku.as_str(), alias: product.alias.as_str(), image: product.image.as_str(),
            kind: kind_number(product.kind), tax_id: product.tax.stored(), minimum: product.minimum.clone(),
            sort: product.sort, status: product.status, approve: product.approve,
            price: product.price.clone().unwrap_or_else(|| zero.clone()),
            cost: product.cost.clone().unwrap_or_else(|| zero.clone()),
            stock: product.stock.clone().unwrap_or_else(|| zero.clone()),
            brand_id: product.brand_id.clone().unwrap_or_else(|| "0".into()),
            supplier_id: product.supplier_id.clone().unwrap_or_else(|| "0".into()),
            product_type: product_type, weight_class: weight_class, weight: weight,
            length_class: length_class, length: length, width: width, height: height,
            store_id: store, created_at: now.clone(), updated_at: now,
        })
        .await?;
    set_date_available(&id, product.date_available.clone().flatten()).await?;
    Ok(id)
}

/// Sets the day on sale (a `date` column: the text is cast by the database).
async fn set_date_available(id: &str, day: Option<String>) -> laravel::Result<()> {
    db::query!("UPDATE gp247_shop_product SET date_available = CAST({day} AS date) WHERE id = {id}")
        .update()
        .await?;
    Ok(())
}

/// Updates the product row with the always-shown columns, then each switched-on column.
async fn update_row(id: &str, store: &str, product: &Reviewed) -> laravel::Result<()> {
    let row = || db::table(TABLE).filter(col("id").eq(id.to_string()) & col("store_id").eq(store.to_string()));
    row()
        .update(values! {
            sku: product.sku.as_str(), alias: product.alias.as_str(), image: product.image.as_str(),
            kind: kind_number(product.kind), tax_id: product.tax.stored(), minimum: product.minimum.clone(),
            sort: product.sort, status: product.status, approve: product.approve, updated_at: laravel::now(),
        })
        .await?;
    // WHY: one statement per switched field keeps a switched-off column out of every update (no lost update).
    if let Some(price) = &product.price {
        row().update(values! { price: price.clone() }).await?;
    }
    if let Some(cost) = &product.cost {
        row().update(values! { cost: cost.clone() }).await?;
    }
    if let Some(stock) = &product.stock {
        row().update(values! { stock: stock.clone() }).await?;
    }
    if let Some(brand) = &product.brand_id {
        row().update(values! { brand_id: brand.as_str() }).await?;
    }
    if let Some(supplier) = &product.supplier_id {
        row().update(values! { supplier_id: supplier.as_str() }).await?;
    }
    if let Some((product_type, _)) = &product.product_type {
        row().update(values! { product_type: product_type.as_str() }).await?;
    }
    if let Some((class, weight)) = &product.weight {
        row()
            .update(values! { weight_class: class.as_str(), weight: weight.clone() })
            .await?;
    }
    if let Some((class, length, width, height)) = &product.dimensions {
        row()
            .update(values! { length_class: class.as_str(), length: length.clone(), width: width.clone(), height: height.clone() })
            .await?;
    }
    if let Some(day) = &product.date_available {
        set_date_available(id, day.clone()).await?;
    }
    Ok(())
}

/// Writes texts, categories, images, variants, members, promotion, download and tags of product `id`.
async fn write_parts(id: &str, product: &Reviewed) -> laravel::Result<()> {
    for text in &product.texts {
        let (lang, name, keyword, description, content) =
            (&text.lang, &text.name, &text.keyword, &text.description, &text.content);
        db::query!(
            "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
             VALUES ({id}, {lang}, {name}, {keyword}, {description}, {content})
             ON CONFLICT (product_id, lang) DO UPDATE
             SET name = EXCLUDED.name, keyword = EXCLUDED.keyword, description = EXCLUDED.description, content = EXCLUDED.content"
        )
        .update()
        .await?;
    }
    db::table("gp247_shop_product_category")
        .filter(col("product_id").eq(id.to_string()))
        .delete()
        .await?;
    for category in &product.categories {
        db::table("gp247_shop_product_category")
            .insert(values! { product_id: id, category_id: category.as_str() })
            .await?;
    }
    db::table("gp247_shop_product_image")
        .filter(col("product_id").eq(id.to_string()))
        .delete()
        .await?;
    for image in &product.images {
        let image_id = laravel::str::uuid7().to_string();
        db::table("gp247_shop_product_image")
            .insert(values! { id: image_id.as_str(), image: image.as_str(), product_id: id })
            .await?;
    }
    if let Some(variants) = &product.variants {
        db::table("gp247_shop_product_attribute")
            .filter(col("product_id").eq(id.to_string()))
            .delete()
            .await?;
        for variant in variants {
            db::table("gp247_shop_product_attribute")
                .insert(values! {
                    name: variant.name.as_str(), attribute_group_id: variant.group_id, product_id: id,
                    add_price: variant.add_price.clone(), slug: variant.slug.as_str(), sort: variant.sort,
                })
                .await?;
        }
    }
    write_members(id, product).await?;
    if let Some(promotion) = &product.promotion {
        db::table("gp247_shop_product_promotion")
            .filter(col("product_id").eq(id.to_string()))
            .delete()
            .await?;
        if let Some(promotion) = promotion {
            let (price, start, end) = (&promotion.price, &promotion.date_start, &promotion.date_end);
            db::query!(
                "INSERT INTO gp247_shop_product_promotion
                     (product_id, price_promotion, date_start, date_end, status_promotion, created_at, updated_at)
                 VALUES ({id}, {price}, CAST({start} AS timestamp), CAST({end} AS timestamp), 1, now(), now())"
            )
            .insert()
            .await?;
        }
    }
    if let Some((_, download)) = &product.product_type {
        db::table("gp247_shop_product_download")
            .filter(col("product_id").eq(id.to_string()))
            .delete()
            .await?;
        if let Some(path) = download {
            let download_id = laravel::str::uuid7().to_string();
            db::table("gp247_shop_product_download")
                .insert(values! { id: download_id.as_str(), product_id: id, path: path.as_str() })
                .await?;
        }
    }
    if let Some(tags) = &product.tags {
        let tag_ids = product_tag::find_or_create(tags).await?;
        db::table(product_tag::PIVOT)
            .filter(col("product_id").eq(id.to_string()))
            .delete()
            .await?;
        for tag in tag_ids {
            db::table(product_tag::PIVOT)
                .insert(values! { product_id: id, tag_id: tag })
                .await?;
        }
    }
    Ok(())
}

/// Replaces the combo components and group members of `id` according to its kind (as PHP).
async fn write_members(id: &str, product: &Reviewed) -> laravel::Result<()> {
    db::table("gp247_shop_product_build")
        .filter(col("build_id").eq(id.to_string()))
        .delete()
        .await?;
    db::table("gp247_shop_product_group")
        .filter(col("group_id").eq(id.to_string()))
        .delete()
        .await?;
    for (member, quantity) in &product.build {
        db::table("gp247_shop_product_build")
            .insert(values! { build_id: id, product_id: member.as_str(), quantity: quantity.clone() })
            .await?;
    }
    for member in &product.group {
        db::table("gp247_shop_product_group")
            .insert(values! { group_id: id, product_id: member.as_str() })
            .await?;
    }
    Ok(())
}
