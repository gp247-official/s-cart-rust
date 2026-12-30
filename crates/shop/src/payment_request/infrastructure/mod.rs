//! HTTP, queue and console side of payment requests: admin screen, public link page, external service adapter and
//! webhook listener, seed command, provider wiring.
// @aidlc-unit payment-request
// @aidlc-story US-payment-request-admin-screen
// @aidlc-adr ADR-payment-request-admin-and-pay-page

pub mod admin;
pub mod pay;
pub mod provider;
pub mod routes;
pub mod seed;
pub mod service_gateway;
pub mod webhook;
