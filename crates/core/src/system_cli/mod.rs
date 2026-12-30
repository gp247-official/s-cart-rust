//! Unit `system-cli` (core part): the output contract every `gp247:*` command uses, runtime preconditions,
//! the confirmation gate, password input, the health check registry and the `doctor`, `info` and
//! `admin-password` commands (logical design `system-cli_logical_design.md`).
// @aidlc-unit system-cli
// @aidlc-story US-CLI-001
// @aidlc-story US-system-cli-single-binary-subcommands

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::confirmation::{Gate, confirm_or_refuse};
pub use application::envelope::ErrorCode;
pub use application::health_checks::{CheckFuture, HealthCheck, HealthChecks, health_checks};
pub use application::password_input::{PasswordInput, read_password};
pub use application::precondition::{InstallProbe, InstallState, Precondition, ensure};
pub use application::report::{CommandReport, OutputFormat, run_reported};
pub use domain::health::{HealthLevel, HealthReport};
