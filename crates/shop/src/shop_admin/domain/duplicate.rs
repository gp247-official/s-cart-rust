//! What a product copy keeps, drops and changes (US-SADM-product-duplicate, S-Cart PHP `ProductDuplicator`): the
//! copy is switched off, owns no stock or history, gets a free `-copy-N` sku and alias in its store and each name
//! gets the copy label of its language.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-duplicate
// @aidlc-adr ADR-shop-admin-catalog-extension-hooks
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use super::problems::CatalogRule;
use super::text::copy_suffix;

/// Columns of `gp247_shop_product` copied as they are (barcodes, stock, sold, views and status are not).
pub const COPIED_COLUMNS: [&str; 19] = [
    "image",
    "brand_id",
    "supplier_id",
    "price",
    "cost",
    "minimum",
    "weight_class",
    "weight",
    "length_class",
    "length",
    "width",
    "height",
    "kind",
    "product_type",
    "tax_id",
    "approve",
    "sort",
    "date_available",
    "store_id",
];

/// Longest sku (`gp247_shop_product.sku`).
pub const SKU_MAX: usize = 50;
/// Longest product alias kept by a copy.
pub const ALIAS_MAX: usize = 100;
/// Longest name of a copy: the product form accepts 200 characters, so a longer copy could not be saved again
/// (sync-check 2026-12-08 #11; the column holds 255).
pub const NAME_MAX: usize = 200;
/// Candidates tried before giving up on a free `-copy-N` value.
pub const SUFFIX_ATTEMPTS: u32 = 1000;
/// Copy label used when the language has none.
pub const NAME_SUFFIX_FALLBACK: &str = "(copy)";

/// The first candidate of `base` not in `taken`, among `-copy`, `-copy-2` … `-copy-1000`.
///
/// # Errors
///
/// [`CatalogRule::SuffixExhausted`] when every candidate is taken (L5: PHP threw an uncaught exception).
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate
pub fn free_copy_value(base: &str, max: usize, taken: impl Fn(&str) -> bool) -> Result<String, CatalogRule> {
    (1..=SUFFIX_ATTEMPTS)
        .map(|n| copy_suffix(base, n, max))
        .find(|candidate| !taken(candidate))
        .ok_or(CatalogRule::SuffixExhausted)
}

/// Every candidate of `base`, in the order tried (for one lookup of the taken ones).
pub fn copy_candidates(base: &str, max: usize) -> Vec<String> {
    (1..=SUFFIX_ATTEMPTS).map(|n| copy_suffix(base, n, max)).collect()
}

/// Name of the copy: the name cut to leave room for `" " + label`, then the label (`label` empty → fallback).
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate
pub fn copy_name(name: &str, label: &str) -> String {
    let label = if label.trim().is_empty() {
        NAME_SUFFIX_FALLBACK
    } else {
        label.trim()
    };
    let suffix = format!(" {label}");
    let room = NAME_MAX.saturating_sub(suffix.chars().count());
    let head: String = name.chars().take(room).collect();
    format!("{head}{suffix}").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_free_candidate_wins() {
        let taken = ["A-copy", "A-copy-2"];
        assert_eq!(
            free_copy_value("A", SKU_MAX, |c| taken.contains(&c)).unwrap(),
            "A-copy-3"
        );
        assert_eq!(free_copy_value("A", SKU_MAX, |_| false).unwrap(), "A-copy");
    }

    #[test]
    fn running_out_of_candidates_is_a_business_error() {
        assert_eq!(
            free_copy_value("A", SKU_MAX, |_| true),
            Err(CatalogRule::SuffixExhausted)
        );
        assert_eq!(copy_candidates("A", SKU_MAX).len(), 1000);
    }

    #[test]
    fn a_copied_name_keeps_room_for_its_label() {
        assert_eq!(copy_name("Áo thun", "(bản sao)"), "Áo thun (bản sao)");
        assert_eq!(copy_name("Shirt", ""), "Shirt (copy)");
        let long = "x".repeat(300);
        let copied = copy_name(&long, "(copy)");
        assert_eq!(copied.chars().count(), NAME_MAX);
        assert!(copied.ends_with(" (copy)"));
    }

    #[test]
    fn status_stock_and_barcodes_are_never_copied() {
        for column in [
            "status", "stock", "sold", "view", "upc", "ean", "jan", "isbn", "mpn", "sku", "alias",
        ] {
            assert!(!COPIED_COLUMNS.contains(&column), "{column}");
        }
    }
}
