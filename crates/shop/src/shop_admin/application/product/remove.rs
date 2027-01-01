//! Deletes products (S-Cart PHP `ShopProduct::deleting`): texts, images, promotion, variants, own combo / group
//! lists, download, category and tag links go with the product. A product that another combo or group lists is not
//! deleted (Q-D, ADR-shop-admin-catalog-php-deviations): the administrator is told which ones hold it.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use laravel::db::{self, col};

use super::TABLE;
use crate::seo::hooks as seo_hooks;
use crate::shop_admin::application::events::{ProductDeleted, catalog_changed};
use crate::shop_admin::application::records::{StoreFilter, visible_ids};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// Tables cleared with a product, by the column holding its id.
const OWNED: [(&str, &str); 9] = [
    ("gp247_shop_product_description", "product_id"),
    ("gp247_shop_product_image", "product_id"),
    ("gp247_shop_product_promotion", "product_id"),
    ("gp247_shop_product_attribute", "product_id"),
    ("gp247_shop_product_build", "build_id"),
    ("gp247_shop_product_group", "group_id"),
    ("gp247_shop_product_download", "product_id"),
    ("gp247_shop_product_category", "product_id"),
    ("gp247_shop_product_tag_pivot", "product_id"),
];

/// Deletes the products among `ids` the administrator may touch.
///
/// # Errors
///
/// Outer: database failures. Inner: [`CatalogRule::InUse`] on `ids` with the skus of the combos or groups (not being
/// deleted with them) that list one of the products — nothing is deleted.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<Result<u64, CatalogProblem>> {
    let ids = visible_ids(TABLE, ids, filter).await?;
    if ids.is_empty() {
        return Ok(Ok(0));
    }
    let deleted = db::transaction(async |_| {
        // WHY: checked inside the transaction and by id (skus repeat across stores), so a combo added meanwhile or a
        // combo of another store with the same sku cannot slip through.
        let holders = db::query!(
            "SELECT DISTINCT p.sku FROM gp247_shop_product p
             WHERE p.id NOT IN ({...ids})
               AND (p.id IN (SELECT build_id FROM gp247_shop_product_build WHERE product_id IN ({...ids}))
                    OR p.id IN (SELECT group_id FROM gp247_shop_product_group WHERE product_id IN ({...ids})))
             ORDER BY p.sku"
        )
        .select_as::<String>()
        .await?;
        if !holders.is_empty() {
            return Ok(Err(CatalogProblem::new("ids", CatalogRule::InUse { holders })));
        }
        #[derive(db::FromRow)]
        struct Gone {
            id: String,
            sku: String,
            store_id: String,
        }
        let gone = db::table(TABLE)
            .select(["id", "sku", "store_id"])
            .filter(col("id").is_in(&ids))
            .get::<Gone>()
            .await?;
        let seo_gone = seo_hooks::deleting("product", TABLE, &ids).await?;
        for (table, column) in OWNED {
            db::table(table).filter(col(column).is_in(&ids)).delete().await?;
        }
        gp247_core::admin_shell::application::custom_fields::delete_for(TABLE, &ids).await?;
        let deleted = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        seo_hooks::deleted("product", &seo_gone).await?;
        for product in gone {
            ProductDeleted {
                id: product.id,
                sku: product.sku,
                store_id: product.store_id,
            }
            .dispatch()
            .await?;
        }
        Ok(Ok(deleted))
    })
    .await?;
    if deleted.is_ok() {
        catalog_changed().await;
        seo_hooks::committed().await;
    }
    Ok(deleted)
}
