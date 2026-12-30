//! Services of payment requests: reading and writing requests and movements, purposes, gateways, links, readiness.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-adr ADR-payment-request-movement-seam

pub mod currency;
pub mod digest;
pub mod gateway_flow;
pub mod gateways;
pub mod guard;
pub mod ledger;
pub mod public_link;
pub mod purposes;
pub mod queries;
pub mod records;
pub mod service;
pub mod settings;
