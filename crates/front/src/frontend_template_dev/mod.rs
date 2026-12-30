//! Jinja template standard of the storefront: sandboxed engine, package format and validation, screen
//! resolution with the platform base screens, blocks and hooks, and the shared data map.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format

pub mod application;
pub mod domain;
pub mod infrastructure;
#[cfg(feature = "testing")]
pub mod testing;

pub use application::extensions::{ThemeExtensions, theme_extensions};
pub use application::render::{RenderRequest, ThemeEngine, render_screen};
pub use domain::common_context::CommonContext;
pub use domain::screen::ScreenId;

/// Runs this process as a sandbox process of the storefront when the server started it as one; an application calls it
/// first in `main`, before it is built. Without this call installed templates and plugin partials are not shown.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation
pub fn run_sandbox_process() -> Option<std::process::ExitCode> {
    gp247_core::plugin_manager::infrastructure::sandbox::worker::run_if_requested(
        application::sandbox_tasks::sandbox_tasks,
    )
}
