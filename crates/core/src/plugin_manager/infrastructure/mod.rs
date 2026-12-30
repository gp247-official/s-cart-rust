//! Framework adapters of `plugin-manager`: provider, routes, handlers, commands and health checks.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers

pub mod checks;
pub mod commands;
pub mod commands_online;
pub mod commands_services;
pub mod handlers;
pub mod middleware;
pub mod provider;
pub mod routes;
pub mod sandbox;
pub mod webhook;
