//! Shop settings the storefront reads, with S-Cart PHP's seeded defaults when a key is missing.
// @aidlc-unit storefront
// @aidlc-story US-LW-005
// @aidlc-story US-LW-cart-qty-positive
// @aidlc-adr ADR-storefront-catalog-read-model

use gp247_core::kernel::StoreId;

use crate::compat_foundation::application::settings::effective;
use crate::compat_foundation::application::stock::sale_settings;
use crate::compat_foundation::domain::stock_policy::SaleSettings;

/// Most products one listing page shows, whatever the setting says.
const MAX_PAGE_SIZE: u64 = 100;

/// Storefront settings of a store.
///
/// AI-DLC: unit storefront · story US-LW-005
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorefrontSettings {
    /// Prices, preorder and stock rules.
    pub sale: SaleSettings,
    /// Products per listing page (`product_list`, 20).
    pub page_size: u64,
    /// Categories or brands per index page (`item_list`, 20).
    pub item_page_size: u64,
    /// New products on the home page (`product_top`, 20).
    pub home_products: u64,
    /// Related products on a product page (`product_relation`, 5).
    pub related_products: u64,
    /// Out-of-stock products listed (`product_display_out_of_stock`, on).
    pub list_out_of_stock: bool,
    /// Product tags shown and tag pages open (`product_tags`, on).
    pub tags: bool,
    /// Decimal quantities allowed (`product_qty_decimal`, off).
    pub decimal_quantities: bool,
    /// Wish list shown (`product_use_button_wishlist`, on; one switch for the whole site).
    pub wishlist: bool,
    /// Comparison list shown (`product_use_button_compare`, on; one switch for the whole site).
    pub compare: bool,
}

impl StorefrontSettings {
    /// Whether products without stock are left out of the lists.
    ///
    /// AI-DLC: unit storefront · story US-LW-005
    pub fn hides_out_of_stock(&self) -> bool {
        !self.list_out_of_stock && self.sale.manage_stock
    }
}

/// Settings of `store`.
///
/// # Errors
///
/// Configuration read failures.
///
/// AI-DLC: unit storefront · story US-LW-005
pub async fn storefront_settings(store: &StoreId) -> laravel::Result<StorefrontSettings> {
    let values = effective(store).await?;
    let number = |key: &str, default: u64| {
        values
            .get(key)
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(default)
            .min(MAX_PAGE_SIZE)
    };
    let switch = |key: &str, default: bool| values.get(key).map_or(default, |value| value.trim() == "1");
    Ok(StorefrontSettings {
        sale: sale_settings(store).await?,
        page_size: number("product_list", 20),
        item_page_size: number("item_list", 20),
        home_products: number("product_top", 20),
        related_products: number("product_relation", 5),
        list_out_of_stock: switch("product_display_out_of_stock", true),
        tags: switch("product_tags", true),
        decimal_quantities: switch("product_qty_decimal", false),
        wishlist: switch("product_use_button_wishlist", true),
        compare: switch("product_use_button_compare", true),
    })
}
