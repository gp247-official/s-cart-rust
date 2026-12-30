//! Shop settings in force for a store, read the same way by every screen and write service of the shop admin:
//! the shared reader of the shop crate (GLOBAL base, the store's own rows on top).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

pub use crate::compat_foundation::application::settings::effective;
