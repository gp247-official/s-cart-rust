//! Duplicates a product (US-SADM-product-duplicate, S-Cart PHP `ProductDuplicator`): one transaction copies the
//! columns and parts of the copy matrix, the copy is switched off with no stock or history, gets free `-copy-N`
//! sku and alias in its store and each name the copy label of its language; plugin hooks run last inside the
//! transaction and a failing hook cancels everything (ADR-shop-admin-catalog-extension-hooks).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-duplicate
// @aidlc-story US-SADM-product-duplicate-plugin-hook
// @aidlc-adr ADR-shop-admin-catalog-extension-hooks
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use std::collections::BTreeMap;
use std::fmt;

use gp247_core::kernel::UlidIdGenerator;
use laravel::db::{self, col};

use super::{ID_PREFIX, TABLE};
use crate::shop_admin::application::context::{WriteContext, WriteOutcome};
use crate::shop_admin::application::events::{ProductSaved, catalog_changed};
use crate::shop_admin::application::hooks::registered_hooks;
use crate::shop_admin::domain::duplicate::{ALIAS_MAX, SKU_MAX, copy_candidates, copy_name};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// Translation key of the copy label.
const NAME_SUFFIX_KEY: &str = "admin.product.duplicate_name_suffix";

/// A plugin hook failed (or, with an empty key, the source vanished): the transaction rolls back.
#[derive(Debug)]
struct HookFailed(String);

impl fmt::Display for HookFailed {
    /// Names the hook.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "product duplicate hook `{}` failed", self.0)
    }
}

impl std::error::Error for HookFailed {}

/// Sku and alias of the source.
#[derive(Debug, db::FromRow)]
struct Source {
    sku: String,
    alias: String,
}

/// The first `-copy-N` value of `base` not used by `column` in `store`.
async fn free_value(column: &'static str, base: &str, max: usize, store: &str) -> laravel::Result<Option<String>> {
    let candidates = copy_candidates(base, max);
    let taken = db::table(TABLE)
        .filter(col("store_id").eq(store.to_string()) & col(column).is_in(&candidates))
        .pluck::<String>(column)
        .await?;
    Ok(candidates.into_iter().find(|candidate| !taken.contains(candidate)))
}

/// Copy label of each language (fallback `(copy)` when a language has none).
async fn name_suffixes() -> laravel::Result<BTreeMap<String, String>> {
    #[derive(db::FromRow)]
    struct Label {
        location: String,
        text: String,
    }
    Ok(
        db::query!("SELECT location, text FROM gp247_languages WHERE code = {NAME_SUFFIX_KEY}")
            .select_as::<Label>()
            .await?
            .into_iter()
            .map(|label| (label.location, label.text))
            .collect(),
    )
}

/// Copies product `source` of `context.store`; returns the id of the copy.
///
/// # Errors
///
/// Outer: database failures. Inner: `store_id` unknown for a product outside the store, `sku`
/// [`CatalogRule::SuffixExhausted`] when no `-copy-N` value is free (L5), `id` [`CatalogRule::PluginFailed`] when a
/// plugin hook failed — nothing was written.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate
pub async fn duplicate(context: &WriteContext, source: &str) -> laravel::Result<WriteOutcome<String>> {
    let store = context.store.as_str().to_string();
    let row = db::table(TABLE)
        .select(["sku", "alias"])
        .filter(col("id").eq(source.to_string()) & col("store_id").eq(store.clone()))
        .first::<Source>()
        .await?;
    let Some(row) = row else {
        return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
    };
    let (Some(sku), Some(alias)) = (
        free_value("sku", &row.sku, SKU_MAX, &store).await?,
        free_value("alias", &row.alias, ALIAS_MAX, &store).await?,
    ) else {
        return Ok(Err(vec![CatalogProblem::new("sku", CatalogRule::SuffixExhausted)]));
    };
    let suffixes = name_suffixes().await?;
    let hooks = registered_hooks().await?;
    let copy: String = UlidIdGenerator.next(ID_PREFIX)?.into();
    let result = db::transaction(async |_| {
        if copy_rows(source, &copy, &sku, &alias, &suffixes).await? == 0 {
            return Err(laravel::Error::from(HookFailed(String::new())));
        }
        // WHY: as S-Cart PHP `copyCustomFields`: every stored value follows the copy, switched-off fields included.
        gp247_core::admin_shell::application::custom_fields::copy(TABLE, source, &copy).await?;
        if let Err(key) = hooks.run_duplicators(source, &copy, context).await {
            return Err(laravel::Error::from(HookFailed(key)));
        }
        ProductSaved {
            id: copy.clone(),
            created: true,
        }
        .dispatch()
        .await?;
        Ok(())
    })
    .await;
    match result {
        Ok(()) => {
            catalog_changed().await;
            Ok(Ok(copy))
        }
        Err(error) => match error.downcast_ref::<HookFailed>() {
            Some(failed) if failed.0.is_empty() => Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)])),
            Some(failed) => Ok(Err(vec![CatalogProblem::new(
                "id",
                CatalogRule::PluginFailed { key: failed.0.clone() },
            )])),
            None => Err(error),
        },
    }
}

/// Copies the product row and its parts (texts with the copy label, categories, tags, images, variants, combo /
/// group lists, download, promotion) — the copy matrix of ADR-shop-admin-catalog-extension-hooks.
async fn copy_rows(
    source: &str,
    copy: &str,
    sku: &str,
    alias: &str,
    suffixes: &BTreeMap<String, String>,
) -> laravel::Result<u64> {
    // WHY: the column list is crate::shop_admin::domain::duplicate::COPIED_COLUMNS (kept in sync by a test).
    let copied = db::query!(
        "INSERT INTO gp247_shop_product (id, sku, alias, status, stock, sold, view, image, brand_id, supplier_id, price,
                cost, minimum, weight_class, weight, length_class, length, width, height, kind, product_type, tax_id,
                approve, sort, date_available, store_id, created_at, updated_at)
         SELECT {copy}, {sku}, {alias}, 0, 0, 0, 0, image, brand_id, supplier_id, price, cost, minimum, weight_class,
                weight, length_class, length, width, height, kind, product_type, tax_id, approve, sort, date_available,
                store_id, now(), now()
         FROM gp247_shop_product WHERE id = {source}"
    )
    .update()
    .await?;
    if copied == 0 {
        return Ok(0);
    }
    #[derive(db::FromRow)]
    struct Text {
        lang: String,
        name: String,
    }
    let texts = db::query!(
        "SELECT lang, COALESCE(name, '') AS name FROM gp247_shop_product_description WHERE product_id = {source}"
    )
    .select_as::<Text>()
    .await?;
    for text in texts {
        let name = copy_name(&text.name, suffixes.get(&text.lang).map_or("", String::as_str));
        let lang = text.lang;
        db::query!(
            "INSERT INTO gp247_shop_product_description (product_id, lang, name, keyword, description, content)
             SELECT {copy}, lang, {name}, keyword, description, content
             FROM gp247_shop_product_description WHERE product_id = {source} AND lang = {lang}"
        )
        .update()
        .await?;
    }
    db::query!(
        "INSERT INTO gp247_shop_product_category (product_id, category_id)
         SELECT {copy}, category_id FROM gp247_shop_product_category WHERE product_id = {source}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO gp247_shop_product_tag_pivot (product_id, tag_id)
         SELECT {copy}, tag_id FROM gp247_shop_product_tag_pivot WHERE product_id = {source}"
    )
    .update()
    .await?;
    copy_owned_rows(source, copy).await?;
    Ok(copied)
}

/// Copies images, variants, combo / group lists, download and promotion of `source` to `copy`.
async fn copy_owned_rows(source: &str, copy: &str) -> laravel::Result<()> {
    #[derive(db::FromRow)]
    struct Path {
        path: String,
    }
    let images =
        db::query!("SELECT image AS path FROM gp247_shop_product_image WHERE product_id = {source} ORDER BY id")
            .select_as::<Path>()
            .await?;
    for image in images {
        let id = laravel::str::uuid7().to_string();
        let path = image.path;
        db::query!("INSERT INTO gp247_shop_product_image (id, image, product_id) VALUES ({id}, {path}, {copy})")
            .update()
            .await?;
    }
    db::query!(
        "INSERT INTO gp247_shop_product_attribute (name, attribute_group_id, product_id, add_price, slug, sort, status)
         SELECT name, attribute_group_id, {copy}, add_price, slug, sort, status
         FROM gp247_shop_product_attribute WHERE product_id = {source} ORDER BY id"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO gp247_shop_product_build (build_id, product_id, quantity)
         SELECT {copy}, product_id, quantity FROM gp247_shop_product_build WHERE build_id = {source}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO gp247_shop_product_group (group_id, product_id)
         SELECT {copy}, product_id FROM gp247_shop_product_group WHERE group_id = {source}"
    )
    .update()
    .await?;
    let downloads = db::query!("SELECT path FROM gp247_shop_product_download WHERE product_id = {source}")
        .select_as::<Path>()
        .await?;
    for download in downloads {
        let id = laravel::str::uuid7().to_string();
        let path = download.path;
        db::query!("INSERT INTO gp247_shop_product_download (id, product_id, path) VALUES ({id}, {copy}, {path})")
            .update()
            .await?;
    }
    db::query!(
        "INSERT INTO gp247_shop_product_promotion (product_id, price_promotion, date_start, date_end, status_promotion, created_at, updated_at)
         SELECT {copy}, price_promotion, date_start, date_end, status_promotion, now(), now()
         FROM gp247_shop_product_promotion WHERE product_id = {source}"
    )
    .update()
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::shop_admin::domain::duplicate::COPIED_COLUMNS;

    #[test]
    fn the_copy_statement_copies_exactly_the_copy_matrix_columns() {
        let source = include_str!("duplicate.rs");
        let statement = source
            .split("INSERT INTO gp247_shop_product (")
            .nth(1)
            .and_then(|rest| rest.split(')').next())
            .expect("copy statement");
        for column in COPIED_COLUMNS {
            assert!(statement.contains(&format!(" {column},")), "{column} is not copied");
        }
        for column in ["upc", "ean", "jan", "isbn", "mpn"] {
            assert!(!statement.contains(column), "{column} must not be copied");
        }
    }
}
