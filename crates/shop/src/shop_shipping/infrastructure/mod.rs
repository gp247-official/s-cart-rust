//! Wiring of the shipping Unit: provider registry, routes, carrier webhook, external-service listener, tracking
//! schedule and admin screens.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

pub mod admin_settings;
pub mod admin_shipment;
pub mod listener;
pub mod provider;
pub mod routes;
pub mod schedule;
pub mod seed;
pub mod webhook;
