//! Shipping by capability (Unit shop-shipping): the Shipping Provider contract and its capability, quoting with fault
//! isolation and a rate snapshot, the shipping profile of goods, shipments with tracking from webhooks, external
//! services and periodic sync, cash on delivery, the pick-up address and the readiness checks.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

pub mod application;
pub mod contract;
pub mod domain;
pub mod infrastructure;
