//! Unit `installer-deploy` (core part): installing and updating a site from the binary, the registry of
//! install steps every crate adds to, the notice of a site that is not installed, the production settings
//! file and the heartbeat of the background processes (logical design `installer-deploy_logical_design.md`).
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::steps::{InstallContext, InstallStep, RefreshFuture, StepFuture, StepKind, install_steps};
pub use infrastructure::gate::not_installed_gate;
