//! Application layer of `compat-foundation`: services calling the framework directly (runtime caches,
//! configuration, store hosts, translations).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-framework-first-layering
// @aidlc-adr ADR-compat-foundation-framework-first

pub mod api;
pub mod cache_version;
pub mod change_origin;
pub mod config_repository;
pub mod content_cache;
pub mod keyed_mac;
pub mod minute_counter;
pub mod outbound;
pub mod session_limit;
pub mod session_upkeep;
pub mod store_directory;
pub mod store_state;
pub mod translation;
