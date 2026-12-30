//! Application layer of `rbac`: services that call the framework directly
//! (ADR-compat-foundation-framework-first).
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization

pub mod access;
pub mod admin_users;
pub mod fence;
pub mod manage;
pub mod permissions;
pub mod roles;
pub mod route_picker;
pub mod seed;
pub mod snapshot;
