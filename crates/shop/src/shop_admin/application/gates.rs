//! Reads the catalog switches of a store (ADR-shop-admin-product-field-gates decision 3): the site-wide values,
//! overridden by the store's own values when it has any.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-adr ADR-shop-admin-product-field-gates

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;

use crate::shop_admin::domain::field_gates::FieldGates;

/// Catalog switches of the products of `store`.
///
/// # Errors
///
/// The configuration cannot be read.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
pub async fn product_gates(store: &StoreId) -> laravel::Result<FieldGates> {
    let config = laravel::resolve::<CoreConfigRepository>().await?;
    let global = config.values(&StoreId::global()).await?;
    let own = if store.is_global() {
        None
    } else {
        Some(config.values(store).await?)
    };
    let merged = global
        .iter()
        .chain(own.iter().flat_map(|values| values.iter()))
        .map(|(key, value)| (key.as_str(), value.as_str()));
    Ok(FieldGates::from_values(merged))
}
