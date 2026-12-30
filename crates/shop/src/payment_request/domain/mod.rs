//! Decisions of payment requests without I/O: values, field rules, recording money, refunds, links, readiness.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-generic-money-request
// @aidlc-adr ADR-payment-request-module-and-money

pub mod currency;
pub mod link;
pub mod model;
pub mod movement;
pub mod readiness;
pub mod refund;
pub mod rules;
