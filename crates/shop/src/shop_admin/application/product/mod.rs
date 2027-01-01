//! Products (US-SADM-001, S-Cart PHP `ProductWriter`, `ProductDuplicator`): the write service shared by the admin
//! screen, imports and the API, the list and form reads, deleting and duplicating
//! (ADR-shop-admin-catalog-service-layer, ADR-shop-admin-product-field-gates).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-service-layer

use std::collections::BTreeMap;

use serde::Serialize;

pub mod duplicate;
pub mod fields;
pub mod read;
pub mod remove;
pub mod review;
pub mod write;

/// Table of products.
pub const TABLE: &str = "gp247_shop_product";
/// Prefix of product ids (S-Cart PHP `PRD`).
pub const ID_PREFIX: &str = "PRD";
/// Longest sku.
pub const SKU_MAX: usize = 50;
/// Longest product name (PHP rule).
pub const NAME_MAX: usize = 200;
/// Longest keywords.
pub const KEYWORD_MAX: usize = 200;
/// Longest short description.
pub const DESCRIPTION_MAX: usize = 500;
/// Longest content accepted from a form (HTML).
pub const CONTENT_MAX: usize = 200_000;
/// Longest image, download path or class text.
pub const PATH_MAX: usize = 255;
/// Longest variant name.
pub const VARIANT_NAME_MAX: usize = 255;
/// Most tags of one product.
pub const TAGS_MAX: usize = 50;
/// Most images, variants, categories or components of one product.
pub const LIST_MAX: usize = 200;

/// Texts of a product in one language.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, laravel::db::FromRow)]
pub struct ProductText {
    /// Language code.
    #[serde(skip)]
    pub lang: String,
    /// Name.
    pub name: String,
    /// Keywords.
    pub keyword: String,
    /// Short description.
    pub description: String,
    /// Content (HTML, may be empty — US-SADM-product-content-optional).
    pub content: String,
}

/// A variant of a single product as posted.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-attribute-slug
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantInput {
    /// Attribute group id.
    pub attribute_group_id: String,
    /// Value shown (Red, XL…).
    pub name: String,
    /// Price added to the product price.
    pub add_price: String,
    /// Slug of the value.
    pub slug: String,
    /// Sort position.
    pub sort: String,
}

/// A component of a combo or member of a group as posted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentInput {
    /// Product id.
    pub product_id: String,
    /// Units in one combo (ignored for a group).
    pub quantity: String,
}

/// The promotion price as posted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromotionInput {
    /// Promotion price.
    pub price: String,
    /// Start (`YYYY-MM-DD[ HH:MM]`).
    pub date_start: String,
    /// End.
    pub date_end: String,
}

/// A product as the form (or an import) submits it, texts as typed.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductInput {
    /// `0` single, `1` combo, `2` group.
    pub kind: String,
    /// Sku.
    pub sku: String,
    /// Alias; empty derives it from the name of the first language.
    pub alias: String,
    /// Main image path.
    pub image: String,
    /// Brand id (`""`/`0` none).
    pub brand_id: String,
    /// Supplier id (`""`/`0` none).
    pub supplier_id: String,
    /// Tax: `0`, `auto` or a tax id.
    pub tax_id: String,
    /// `physical`, `download` or `""`.
    pub product_type: String,
    /// Path of the downloadable file.
    pub download_path: String,
    /// Price.
    pub price: String,
    /// Cost.
    pub cost: String,
    /// Stock (set, not added).
    pub stock: String,
    /// Stock the editor was shown when they opened the form; blank for a writer that means the number whatever it was.
    pub stock_seen: String,
    /// Minimum order quantity.
    pub minimum: String,
    /// Weight unit.
    pub weight_class: String,
    /// Weight.
    pub weight: String,
    /// Length unit.
    pub length_class: String,
    /// Length.
    pub length: String,
    /// Width.
    pub width: String,
    /// Height.
    pub height: String,
    /// Switch.
    pub status: String,
    /// Approval switch.
    pub approve: String,
    /// Sort position.
    pub sort: String,
    /// Day it goes on sale.
    pub date_available: String,
    /// Category ids.
    pub categories: Vec<String>,
    /// Texts by language code.
    pub descriptions: BTreeMap<String, ProductText>,
    /// Further image paths.
    pub images: Vec<String>,
    /// Variants (single products).
    pub variants: Vec<VariantInput>,
    /// Components (combos).
    pub build: Vec<ComponentInput>,
    /// Members (groups).
    pub group: Vec<ComponentInput>,
    /// The promotion, `None` when it is switched off.
    pub promotion: Option<PromotionInput>,
    /// Tags, comma separated.
    pub tags: String,
    /// SEO panel of the form (`None`: SEO stays as it is).
    pub seo: Option<gp247_front::seo::application::content_meta::SeoPanelInput>,
    /// Custom field values by code (ADR-shop-admin-custom-field-seam).
    pub custom_fields: std::collections::BTreeMap<String, gp247_core::admin_shell::domain::custom_field::Submitted>,
}
