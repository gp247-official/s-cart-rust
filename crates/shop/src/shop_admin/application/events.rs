//! Events of catalog writes (ADR-shop-admin-catalog-service-layer decision 6), dispatched inside the write
//! transaction so their listeners run only after the commit, and the catalog cache group moved so the storefront
//! re-reads the catalog.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-service-layer

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use laravel::event::Event;
use laravel::numeric::Decimal;

/// Cache group of the catalog; moved after every catalog write.
pub const CATALOG_CACHE_GROUP: &str = "shop.catalog";

/// A product was created, changed or duplicated.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct ProductSaved {
    /// Product id.
    pub id: String,
    /// The product is new (created or duplicated).
    pub created: bool,
}

/// Something about an existing product changed, besides its stock and what counts its visits and sales. Told only while the event
/// log is on: finding out what changed takes reading the product twice.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[derive(Debug, Clone, Event)]
pub struct ProductChanged {
    /// Product id.
    pub id: String,
    /// Its store.
    pub store_id: String,
    /// Columns whose value changed; `descriptions` for its texts.
    pub fields: Vec<String>,
    /// `1` on sale.
    pub status: i64,
}

/// A product was deleted.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct ProductDeleted {
    /// Product id.
    pub id: String,
    /// Its sku.
    pub sku: String,
    /// The store it was in.
    pub store_id: String,
}

/// An administrator set the stock of a product to another number.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct StockChanged {
    /// Product id.
    pub product_id: String,
    /// Its store.
    pub store_id: String,
    /// Stock before.
    pub before: Decimal,
    /// Stock after.
    pub after: Decimal,
}

/// A category, brand, supplier, attribute group or tag was created, changed or deleted.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct CatalogChanged {
    /// `category`, `brand`, `supplier`, `attribute_group` or `product_tag`.
    pub kind: &'static str,
    /// Ids changed.
    pub ids: Vec<String>,
}

/// Moves the catalog cache group after a committed write. A failure is logged, not raised: the write is saved and
/// readers fall back to their cache lifetime.
pub async fn catalog_changed() {
    if let Err(error) = CacheStoreVersion.bump(CATALOG_CACHE_GROUP).await {
        laravel::report(laravel::Error::msg(format!(
            "catalog cache version could not be moved ({error}); storefront may show old data until it expires"
        )));
    }
}
