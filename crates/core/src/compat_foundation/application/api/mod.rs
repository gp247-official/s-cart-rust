//! REST API v2: what its routes share, whatever crate mounts them — the answer to a refused request, sign-in sessions and
//! their tokens, the owner's switches, the applications allowed to call, and what is told about a record.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-005
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-adr ADR-compat-foundation-api-route-seam
// @aidlc-adr ADR-compat-foundation-api-token-model

pub mod changes;
pub mod config;
pub mod connections;
pub mod failure;
pub mod query;
pub mod reading;
pub mod resource;
pub mod sessions;
pub mod switches;
