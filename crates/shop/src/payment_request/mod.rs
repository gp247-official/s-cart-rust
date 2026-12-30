//! Payment requests: money to collect or pay out outside checkout, recorded once per movement and reported to the
//! business ledger that owns the purpose (S-Cart PHP `GP247\Shop\Payment`).
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-adr ADR-payment-request-module-and-money

pub mod application;
pub mod contract;
pub mod domain;
pub mod infrastructure;
