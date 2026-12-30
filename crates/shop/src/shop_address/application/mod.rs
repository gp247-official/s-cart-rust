//! Address use cases: the per-request context, provider selection, guarded provider calls, form resolution,
//! normalisation before writes, mapping storage and readiness.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-adr ADR-shop-address-provider-fault-isolation

pub mod context;
pub mod mapping_store;
pub mod providers;
pub mod service;
pub mod settings;
