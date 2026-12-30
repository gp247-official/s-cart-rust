//! Shipping rules without I/O: statuses, request identity, rates and snapshots, units, the shipping profile of goods,
//! tracking, cash on delivery, readiness and settings. Checked against the S-Cart PHP vectors.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-provider-contract
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

pub mod cod;
pub mod item;
pub mod rate;
pub mod readiness;
pub mod settings;
pub mod status;
pub mod tracking;
pub mod units;
