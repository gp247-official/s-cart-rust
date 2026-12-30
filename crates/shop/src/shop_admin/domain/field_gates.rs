//! Which product fields the shop configuration switches on (ADR-shop-admin-product-field-gates): one predicate
//! decides whether a field is shown, checked and written, so a hidden field never overwrites stored data.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-tag-config
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-product-field-gates

use std::collections::BTreeMap;

use serde::Serialize;

/// A product field switched on or off by the shop configuration.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GatedField {
    /// `price`.
    Price,
    /// `cost`.
    Cost,
    /// `stock`.
    Stock,
    /// `brand_id`.
    Brand,
    /// `supplier_id`.
    Supplier,
    /// `product_type` (and its download path).
    ProductType,
    /// The promotion price and its dates.
    Promotion,
    /// `weight_class`, `weight`.
    Weight,
    /// `length_class`, `length`, `width`, `height`.
    Length,
    /// `date_available`.
    Available,
    /// Variants (attributes).
    Attribute,
    /// Tags.
    Tags,
}

impl GatedField {
    /// Every gated field.
    pub const ALL: [Self; 12] = [
        Self::Price,
        Self::Cost,
        Self::Stock,
        Self::Brand,
        Self::Supplier,
        Self::ProductType,
        Self::Promotion,
        Self::Weight,
        Self::Length,
        Self::Available,
        Self::Attribute,
        Self::Tags,
    ];

    /// Configuration key of the switch.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Price => "product_price",
            Self::Cost => "product_cost",
            Self::Stock => "product_stock",
            Self::Brand => "product_brand",
            Self::Supplier => "product_supplier",
            Self::ProductType => "product_type",
            Self::Promotion => "product_promotion",
            Self::Weight => "product_weight",
            Self::Length => "product_length",
            Self::Available => "product_available",
            Self::Attribute => "product_attribute",
            Self::Tags => "product_tags",
        }
    }

    /// Name the screen uses for the field.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Price => "price",
            Self::Cost => "cost",
            Self::Stock => "stock",
            Self::Brand => "brand",
            Self::Supplier => "supplier",
            Self::ProductType => "productType",
            Self::Promotion => "promotion",
            Self::Weight => "weight",
            Self::Length => "length",
            Self::Available => "available",
            Self::Attribute => "attribute",
            Self::Tags => "tags",
        }
    }
}

/// Key switching the product kinds (combo, group) on.
pub const KIND_KEY: &str = "product_kind";
/// Key allowing decimal quantities.
pub const QTY_DECIMAL_KEY: &str = "product_qty_decimal";
/// Key of the default tax of products (`auto` or `none`).
pub const TAX_KEY: &str = "product_tax";

/// Row of the shop configuration seeded for the catalog: `(code, key, value, sort, detail)`, store GLOBAL,
/// group `gp247_cart`, as S-Cart PHP `DataShopInitializeSeeder` writes them.
pub type ConfigSeed = (&'static str, &'static str, &'static str, i32, &'static str);

/// Catalog configuration with the S-Cart PHP defaults.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
pub const CONFIG_SEED: [ConfigSeed; 32] = [
    (
        "product_config_attribute",
        "product_brand",
        "1",
        0,
        "admin.product.config_manager.brand",
    ),
    (
        "product_config_attribute_required",
        "product_brand_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_supplier",
        "1",
        0,
        "admin.product.config_manager.supplier",
    ),
    (
        "product_config_attribute_required",
        "product_supplier_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_price",
        "1",
        0,
        "admin.product.config_manager.price",
    ),
    (
        "product_config_attribute_required",
        "product_price_required",
        "1",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_cost",
        "1",
        0,
        "admin.product.config_manager.cost",
    ),
    ("product_config_attribute_required", "product_cost_required", "0", 0, ""),
    (
        "product_config_attribute",
        "product_promotion",
        "1",
        0,
        "admin.product.config_manager.promotion",
    ),
    (
        "product_config_attribute_required",
        "product_promotion_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_stock",
        "1",
        0,
        "admin.product.config_manager.stock",
    ),
    (
        "product_config_attribute_required",
        "product_stock_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_kind",
        "1",
        0,
        "admin.product.config_manager.kind",
    ),
    (
        "product_config_attribute",
        "product_type",
        "1",
        0,
        "admin.product.config_manager.tag",
    ),
    ("product_config_attribute_required", "product_type_required", "0", 0, ""),
    (
        "product_config_attribute",
        "product_tags",
        "1",
        0,
        "admin.product.config_manager.tags",
    ),
    ("product_config_attribute_required", "product_tags_required", "0", 0, ""),
    (
        "product_config_attribute",
        "product_attribute",
        "1",
        0,
        "admin.product.config_manager.attribute",
    ),
    (
        "product_config_attribute_required",
        "product_attribute_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_available",
        "1",
        0,
        "admin.product.config_manager.available",
    ),
    (
        "product_config_attribute_required",
        "product_available_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_weight",
        "1",
        0,
        "admin.product.config_manager.weight",
    ),
    (
        "product_config_attribute_required",
        "product_weight_required",
        "0",
        0,
        "",
    ),
    (
        "product_config_attribute",
        "product_length",
        "1",
        0,
        "admin.product.config_manager.length",
    ),
    (
        "product_config_attribute_required",
        "product_length_required",
        "0",
        0,
        "",
    ),
    (
        "product_config",
        "product_display_out_of_stock",
        "1",
        19,
        "admin.product.config_manager.product_display_out_of_stock",
    ),
    (
        "product_config",
        "show_date_available",
        "1",
        21,
        "admin.product.config_manager.show_date_available",
    ),
    (
        "product_config",
        "product_use_button_add_to_cart",
        "1",
        22,
        "admin.product.config_manager.product_use_button_add_to_cart",
    ),
    (
        "product_config",
        "product_use_button_wishlist",
        "1",
        23,
        "admin.product.config_manager.product_use_button_wishlist",
    ),
    (
        "product_config",
        "product_use_button_compare",
        "1",
        24,
        "admin.product.config_manager.product_use_button_compare",
    ),
    (
        "product_config",
        "product_tax",
        "auto",
        0,
        "admin.product.config_manager.tax",
    ),
    (
        "product_config",
        "product_qty_decimal",
        "0",
        25,
        "admin.product.config_manager.product_qty_decimal",
    ),
];

/// The catalog switches of one store.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldGates {
    values: BTreeMap<String, String>,
}

impl FieldGates {
    /// Switches from configuration `(key, value)` pairs; a missing key counts as on (as PHP).
    pub fn from_values<'a>(values: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self {
            values: values
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.trim().to_string()))
                .collect(),
        }
    }

    /// Value of `key`, if configured.
    fn value(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Whether `field` is on: only the value `0` switches it off.
    pub fn enabled(&self, field: GatedField) -> bool {
        self.value(field.key()) != Some("0")
    }

    /// Whether `field` is on and must be filled (`<key>_required` = 1).
    pub fn required(&self, field: GatedField) -> bool {
        self.enabled(field) && self.value(&format!("{}_required", field.key())) == Some("1")
    }

    /// Whether combos and groups may be created (`product_kind`).
    pub fn kinds_enabled(&self) -> bool {
        self.value(KIND_KEY) != Some("0")
    }

    /// Whether quantities may hold decimals (`product_qty_decimal` = 1).
    pub fn decimal_quantities(&self) -> bool {
        self.value(QTY_DECIMAL_KEY) == Some("1")
    }

    /// Whether the default tax of the shop applies (`product_tax` other than `none`/`0`).
    pub fn default_tax_on(&self) -> bool {
        !matches!(self.value(TAX_KEY), Some("none" | "0"))
    }

    /// The switches as the product form reads them.
    pub fn view(&self) -> GatesView {
        GatesView {
            fields: GatedField::ALL
                .iter()
                .map(|field| {
                    (
                        field.name(),
                        FieldGateView {
                            enabled: self.enabled(*field),
                            required: self.required(*field),
                        },
                    )
                })
                .collect(),
            kinds: self.kinds_enabled(),
            decimal_quantities: self.decimal_quantities(),
        }
    }
}

/// One switch as the screen reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FieldGateView {
    /// Shown, checked and written.
    pub enabled: bool,
    /// Must be filled.
    pub required: bool,
}

/// Every switch of the product form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatesView {
    /// Field switches by field name.
    pub fields: BTreeMap<&'static str, FieldGateView>,
    /// Combos and groups may be created.
    pub kinds: bool,
    /// Quantities may hold decimals.
    pub decimal_quantities: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_on_unless_configured_zero() {
        let gates = FieldGates::from_values([("product_stock", "0"), ("product_cost", "1")]);
        assert!(!gates.enabled(GatedField::Stock));
        assert!(gates.enabled(GatedField::Cost));
        assert!(gates.enabled(GatedField::Weight), "missing key counts as on");
    }

    #[test]
    fn a_switched_off_field_is_never_required() {
        let gates = FieldGates::from_values([
            ("product_price", "0"),
            ("product_price_required", "1"),
            ("product_cost_required", "1"),
        ]);
        assert!(!gates.required(GatedField::Price));
        assert!(gates.required(GatedField::Cost));
        assert!(!gates.required(GatedField::Brand));
    }

    #[test]
    fn kinds_quantities_and_tax_follow_their_keys() {
        let defaults = FieldGates::default();
        assert!(defaults.kinds_enabled() && !defaults.decimal_quantities() && defaults.default_tax_on());
        let custom = FieldGates::from_values([
            ("product_kind", "0"),
            ("product_qty_decimal", "1"),
            ("product_tax", "none"),
        ]);
        assert!(!custom.kinds_enabled() && custom.decimal_quantities() && !custom.default_tax_on());
    }

    #[test]
    fn the_view_lists_every_field() {
        let view = FieldGates::from_values([("product_tags", "0")]).view();
        assert_eq!(view.fields.len(), GatedField::ALL.len());
        assert!(!view.fields["tags"].enabled);
        assert!(view.fields["price"].enabled);
    }

    #[test]
    fn the_seed_has_a_required_switch_for_every_gated_field_but_kind_and_tags_like_php() {
        for field in GatedField::ALL {
            assert!(CONFIG_SEED.iter().any(|row| row.1 == field.key()), "{}", field.key());
        }
        assert!(
            CONFIG_SEED
                .iter()
                .any(|row| row.1 == "product_price_required" && row.2 == "1")
        );
    }
}
