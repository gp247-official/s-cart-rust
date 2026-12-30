//! Server info screen (US-UI-009, US-admin-shell-server-info-gp247-versions): the GP247 crates compiled into
//! the site at their release numbers, then the runtime. Nothing from the environment, no secret and no path
//! of the installation is shown (NFR-SEC-server-info-no-secrets).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-story US-admin-shell-server-info-gp247-versions
// @aidlc-adr ADR-admin-shell-gp247-version-display

use laravel::inertia::{self, Page, props};
use serde::Serialize;

use crate::admin_shell::application::registry::AdminRegistry;

/// One line of the GP247 block.
#[derive(Debug, Serialize)]
struct PackageLine {
    package: String,
    version: String,
}

/// The runtime the binary was built for; compile-time constants only.
#[derive(Debug, Serialize)]
struct Runtime {
    framework: &'static str,
    os: &'static str,
    arch: &'static str,
}

/// Shows the Server info screen.
///
/// # Errors
///
/// The registry cannot be resolved (a wiring error).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-server-info-gp247-versions
pub async fn show() -> laravel::Result<Page> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let gp247: Vec<PackageLine> = registry
        .packages()
        .iter()
        .map(|package| PackageLine {
            package: package.name.clone(),
            version: package.version.clone(),
        })
        .collect();
    let runtime = Runtime {
        framework: laravel::VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    };
    Ok(inertia::render("core::system/ServerInfo", props! { gp247, runtime }))
}
