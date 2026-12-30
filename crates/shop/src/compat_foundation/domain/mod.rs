//! Core shop rules ported from S-Cart PHP, as I/O-free functions over the framework's `Decimal`.
//!
//! Each rule is checked against the shared PHP/Rust test vectors in `crates/shop/tests/vectors/`
//! (canonical copy in the S-Cart PHP docs, `design-artifacts/test-vectors/`).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-domain-port-verified
// @aidlc-adr ADR-compat-foundation-framework-first
// @aidlc-adr ADR-compat-foundation-cross-platform-test-vectors

pub mod currency_rebase;
pub mod discount_allocation;
pub mod line_tax;
pub mod order_totals;
pub mod payment_status;
pub mod stock_policy;
