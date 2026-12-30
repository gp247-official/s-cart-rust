//! Infrastructure layer of `compat-foundation` (core): the only layer allowed to use the framework.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-framework-adapter-layer

pub mod address_limit;
pub mod api;
pub mod provider;
pub mod routes;
pub mod runtime_config;
pub mod schema;
pub mod schema_report;
pub mod session_store;
pub mod smtp_transport;
pub mod store_context;
pub mod translations;
