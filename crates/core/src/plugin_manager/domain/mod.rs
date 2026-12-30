//! Pure rules of `plugin-manager`: manifest, versions, permissions, package paths, checksums, presence and
//! data convergence. No I/O (ADR-compat-foundation-framework-first).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-manifest-contract

pub mod base64;
pub mod checksums;
pub mod circuit;
pub mod config_group;
pub mod converge;
pub mod errors;
pub mod key_ownership;
pub mod license;
pub mod manifest;
pub mod manifest_admin;
pub mod market_catalog;
pub mod markup;
pub mod network_policy;
pub mod package_paths;
pub mod permissions;
pub mod presence;
pub mod publisher;
pub mod sandbox;
pub mod tier;
pub mod update_notice;
pub mod version;
