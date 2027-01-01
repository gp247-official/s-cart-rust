//! Keeps a store's sitemap current after catalog writes (ADR-seo-sitemap-build): a saved product or a changed
//! category / brand moves the sitemap version of its store (the rebuild is debounced per store). A deleted product
//! is followed through `SeoContentChanged`, which still names its store.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-sitemap-build

use gp247_core::kernel::StoreId;
use gp247_front::seo::application::sitemap::changed;
use laravel::db;
use laravel::event::{Event, listener};

use crate::shop_admin::application::events::{CatalogChanged, ProductSaved};

/// Moves the sitemap of each store in `stores`.
async fn refresh(stores: Vec<String>) {
    for store in stores {
        match StoreId::parse(&store) {
            Ok(store) => changed(&store).await,
            Err(error) => tracing::warn!(%error, store, "a catalog row names an invalid store; its sitemap stays"),
        }
    }
}

/// Sitemap of the store of a saved product.
///
/// AI-DLC: unit seo · story US-SEO-004
#[listener]
pub async fn refresh_sitemap_after_product_saved(event: Event<ProductSaved>) {
    let id = event.id.as_str();
    let stores = db::query!("SELECT DISTINCT store_id FROM gp247_shop_product WHERE id = {id}")
        .select_as::<String>()
        .await;
    match stores {
        Ok(stores) => refresh(stores).await,
        // WHY not returned: the product is saved already, and the other listeners must still hear of it.
        Err(error) => laravel::report(error.context("the sitemap is behind")),
    }
}

/// Sitemap of the stores of changed categories or brands.
///
/// AI-DLC: unit seo · story US-SEO-004
#[listener]
pub async fn refresh_sitemap_after_catalog_changed(event: Event<CatalogChanged>) -> laravel::Result<()> {
    let ids = &event.ids;
    if ids.is_empty() {
        return Ok(());
    }
    let stores = match event.kind {
        "category" => {
            db::query!("SELECT DISTINCT store_id FROM gp247_shop_category WHERE id IN ({...ids})")
                .select_as::<String>()
                .await?
        }
        "brand" => {
            db::query!("SELECT DISTINCT store_id FROM gp247_shop_brand WHERE id IN ({...ids})")
                .select_as::<String>()
                .await?
        }
        _ => return Ok(()),
    };
    refresh(stores).await;
    Ok(())
}
