//! Pure address rules: fields and their rules, switches, mapping, form resolution, the verdict on a submitted
//! address and readiness. No I/O; the application layer loads the inputs.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-adr ADR-shop-address-capability-provider-contract

pub mod field;
pub mod form;
#[cfg(test)]
mod form_vectors;
pub mod mapping;
pub mod readiness;
pub mod resolution;
pub mod switches;
