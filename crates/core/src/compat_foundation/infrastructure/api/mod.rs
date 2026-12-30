//! REST API v2 on the framework: how a crate mounts its routes, who is let through, how a refusal is written, the
//! administrators' own routes and the screen of the owner.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-package-route-registration
// @aidlc-adr ADR-compat-foundation-api-route-seam

pub mod admin_gate;
pub mod errors;
pub mod gates;
pub mod guard;
pub mod handlers;
pub mod mount;
pub mod provider;
pub mod route_check;

pub use mount::{ApiRouter, mount_api};
