//! Infrastructure layer of `rbac`: wiring into the core provider, the refusal responses, events and the
//! landing pages.
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization

pub mod commands;
pub mod denial;
pub mod events;
pub mod handlers;
pub mod provider;
pub mod route_fence;
pub mod routes;
