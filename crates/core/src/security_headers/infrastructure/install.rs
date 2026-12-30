//! Install / update step of the unit: the eight settings with their defaults, added when missing and never changed
//! afterwards (S-Cart PHP `DataDefaultSeeder` with `firstOrCreate`).
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-install-lifecycle
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

use crate::installer_deploy::{InstallContext, InstallStep, StepFuture, StepKind};
use crate::security_headers::application::settings::insert_missing_defaults;

/// Name of the step.
pub const STEP_NAME: &str = "core.security_headers";

/// Adds the missing security header settings at install and at every update.
pub struct SecurityHeaderDefaults;

impl InstallStep for SecurityHeaderDefaults {
    fn name(&self) -> &'static str {
        STEP_NAME
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(insert_missing_defaults())
    }
}
