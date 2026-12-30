//! Checks a template package before it is installed: every view compiles and every screen and block view renders, in a
//! sandbox process with limited memory and time. The plugin manager's template kind (`TemplateKind`) runs this check
//! on its staged copy; staging, signatures, placing the files and the install record belong to the plugin manager
//! (ADR-plugin-manager-extension-tier-model).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-template-package-format
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::path::Path;
use std::time::Duration;

use gp247_core::plugin_manager::application::sandbox::pool::SandboxError;

use super::render::ThemeEngine;
use super::sandbox_tasks::check_in_sandbox;
use super::theme_engine::RenderError;
use super::validator::{ValidatedPackage, validate_package};

/// Longest a package check may take (every view compiles, every screen and block view renders).
const VALIDATION_TIMEOUT: Duration = Duration::from_secs(60);

/// Why a package was refused.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The package failed validation; every problem found is listed.
    #[error("the template package is invalid: {}", .0.join("; "))]
    Invalid(Vec<String>),
    /// The check of a template shipped with the product did not complete.
    #[error("the template package check did not complete: {0}")]
    Interrupted(#[from] RenderError),
    /// The package used more memory or time than a check may.
    #[error("the template package uses too much memory or time to be checked")]
    LimitExceeded,
    /// No sandbox process could check the package.
    #[error("the template package could not be checked")]
    Unchecked,
}

/// Checks the package in `dir`, which someone wants to install, in a sandbox process (used by the plugin manager's
/// template kind).
///
/// # Errors
///
/// [`InstallError::Invalid`] with every problem; [`InstallError::LimitExceeded`]; [`InstallError::Unchecked`] when no
/// process could do it — nothing is installed unchecked.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn check_package(engine: &ThemeEngine, dir: &Path) -> Result<ValidatedPackage, InstallError> {
    let Some(sandbox) = engine.sandbox() else {
        return Err(InstallError::Unchecked);
    };
    let limits = &engine.settings().limits;
    check_in_sandbox(sandbox, engine.services(), dir, limits, VALIDATION_TIMEOUT)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "a template package could not be checked");
            match error {
                SandboxError::LimitExceeded(_) => InstallError::LimitExceeded,
                _ => InstallError::Unchecked,
            }
        })?
        .map_err(InstallError::Invalid)
}

/// Checks the package in `dir`, compiled into this binary, on the server's render threads.
///
/// # Errors
///
/// [`InstallError::Invalid`] with every problem; [`InstallError::Interrupted`] when the check timed out.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub async fn check_shipped_package(engine: &ThemeEngine, dir: &Path) -> Result<ValidatedPackage, InstallError> {
    let services = engine.services().clone();
    let limits = engine.settings().limits;
    let dir = dir.to_path_buf();
    engine
        .pool()
        .run("template package", VALIDATION_TIMEOUT, move || {
            Ok(validate_package(&dir, services, &limits))
        })
        .await?
        .map_err(InstallError::Invalid)
}
