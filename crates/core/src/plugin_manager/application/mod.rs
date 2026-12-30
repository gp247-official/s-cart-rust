//! Application services of `plugin-manager`.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers

pub mod active;
pub mod bundled;
pub mod capabilities;
pub mod catalog;
pub mod config;
pub mod declarative;
pub mod events;
pub mod intake;
pub mod kinds;
pub mod lifecycle;
pub mod lifecycle_bundled;
pub mod lifecycle_keys;
pub mod lifecycle_online;
pub mod lifecycle_services;
pub mod lifecycle_staging;
pub mod lifecycle_support;
pub mod marketplace;
pub mod online_catalog;
pub mod online_install;
pub mod ownership;
pub mod records;
pub mod sandbox;
pub mod service_client;
pub mod service_handle;
pub mod service_health;
pub mod service_records;
pub mod service_signature;
pub mod signing;
pub mod texts;
pub mod trusted_keys;
pub mod verifier;

#[cfg(test)]
#[path = "package_tests.rs"]
mod package_tests;

#[cfg(test)]
#[path = "runtime_tests.rs"]
mod runtime_tests;
