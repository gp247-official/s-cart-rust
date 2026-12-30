//! Domain layer of `rbac`: the authorization decision and its rules, no framework I/O
//! (ADR-compat-foundation-framework-first, decision 6).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-001

pub mod api_access;
pub mod decision;
pub mod forms;
pub mod guard;
pub mod http_uri;
