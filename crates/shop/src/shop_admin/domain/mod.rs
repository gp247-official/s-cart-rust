//! Catalog rules of the shop admin without I/O: field switches, text and number rules, combo / category / tax
//! structure and the copy matrix of a duplicated product.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-adr ADR-shop-admin-catalog-service-layer

pub mod catalog_rules;
pub mod currency_rules;
pub mod customer_fields;
pub mod duplicate;
pub mod field_gates;
pub mod order;
pub mod problems;
pub mod product_numbers;
pub mod report;
pub mod shop_settings;
pub mod tax_rules;
pub mod text;
