//! Shop services of compat-foundation; they call the framework directly (ADR-compat-foundation-framework-first).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-atomic-stock-movement
// @aidlc-story US-CMP-base-currency-explicit

pub mod api;
pub mod currency;
pub mod currency_rebase;
pub mod settings;
pub mod stock;
