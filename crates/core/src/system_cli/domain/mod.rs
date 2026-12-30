//! Pure rules of the command line: doctor lines, cache store assessment and generated
//! passwords. No I/O (ADR-compat-foundation-framework-first, decision 6).
// @aidlc-unit system-cli
// @aidlc-story US-CLI-001
// @aidlc-story US-CLI-004

pub mod cache_store;
pub mod generated_password;
pub mod health;
