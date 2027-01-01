//! Catalog services of the shop admin: write context, configuration switches, plugin hooks, events and the
//! write services shared by the screens, imports and the API (ADR-shop-admin-catalog-service-layer).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-catalog-service-layer

pub mod attribute_group;
pub mod brand;
pub mod category;
pub mod context;
pub mod currency;
pub mod customer;
pub mod customer_address;
pub mod events;
pub mod gates;
pub mod hooks;
pub mod order;
pub mod product;
pub mod product_tag;
pub mod records;
pub mod report;
pub mod settings;
pub mod shop_config;
pub mod subscribe;
pub mod supplier;
pub mod sync_events;
pub mod tax;
