//! The GP247 marketplace: the client, the connection of this site, per-plugin licenses, update notices and package
//! downloads. The marketplace is a source, never a gate: when it is silent every local operation goes on.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

pub mod client;
pub mod config;
pub mod connection;
pub mod download;
pub mod licenses;
pub mod updates;

pub use client::MarketplaceClient;
pub use config::MarketplaceConfig;
pub use licenses::{LicenseView, licenses, save_license};
pub use updates::{UpdateCheck, cached_update_check, local_items, update_check};
