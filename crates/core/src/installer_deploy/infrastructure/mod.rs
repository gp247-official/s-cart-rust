//! Framework adapters of the unit `installer-deploy`: commands, the not-installed notice, health checks, wiring.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003

pub mod checks;
pub mod commands;
pub mod gate;
pub mod provider;
