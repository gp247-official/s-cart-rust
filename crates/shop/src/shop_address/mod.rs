//! Addresses by country (Unit shop-address): the address provider contract and its capability, one set of fields
//! and rules for every address form, the field mapping, server-side normalisation with `address_meta`, read-only
//! data endpoints, the mapping screen and the free-text fallback.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-adr ADR-shop-address-capability-provider-contract

pub mod application;
pub mod contract;
pub mod domain;
pub mod infrastructure;
