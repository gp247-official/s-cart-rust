//! Shipping services: the provider facade, quoting with fault isolation, the shipping profile of goods, settings and
//! readiness, shipments with tracking and COD, and the adapter of external services.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

pub mod events;
pub mod guard;
pub mod items;
pub mod providers;
pub mod rate_request;
pub mod rate_service;
pub mod request;
pub mod service_adapter;
pub mod settings;
pub mod shipments;
