//! `gp247:info`: versions of the GP247 crates, drivers in use and install state; read-only.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-004
// @aidlc-adr ADR-system-cli-runtime-precondition-guard

use std::collections::BTreeMap;

use laravel::config::session::Driver as SessionDriver;
use serde::Serialize;

use super::precondition::{InstallProbe, InstallState};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::domain::server_info::Gp247Package;

/// GP247 crates reported by name, in this order; a crate not in the binary is `null`.
pub const REPORTED_CRATES: [&str; 4] = ["core", "front", "shop", "mcp"];

/// What `gp247:info` prints (`data` of the envelope).
///
/// AI-DLC: unit system-cli · story US-CLI-004
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InfoReport {
    /// Application name (`APP_NAME`).
    pub app: String,
    /// Version of each reported GP247 crate.
    pub versions: BTreeMap<String, Option<String>>,
    /// Whether the site is installed; `null` when the database cannot be reached.
    pub installed: Option<bool>,
    /// Migrations still to run; `null` when unknown.
    pub pending_migrations: Option<usize>,
    /// Drivers in use: `database` (connection), `cache`, `queue`, `session`.
    pub drivers: BTreeMap<&'static str, String>,
    /// Installed extensions (filled by the plugin manager, B5a).
    pub extensions: Vec<String>,
}

/// Name of a session driver as `SESSION_DRIVER` spells it.
fn session_driver(driver: &SessionDriver) -> String {
    match driver {
        SessionDriver::File => "file".into(),
        SessionDriver::Database => "database".into(),
        SessionDriver::Redis => "redis".into(),
        SessionDriver::Cookie => "cookie".into(),
        SessionDriver::Memory => "memory".into(),
        SessionDriver::Custom(name) => name.clone(),
    }
}

/// GP247 crates the binary declares, from the admin registry (empty when it cannot be resolved).
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub async fn gp247_packages() -> Vec<Gp247Package> {
    match laravel::resolve::<AdminRegistry>().await {
        Ok(registry) => registry.packages().to_vec(),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "admin registry unavailable");
            Vec::new()
        }
    }
}

/// Builds the report; database questions answer `null` when the database cannot be reached.
///
/// AI-DLC: unit system-cli · story US-CLI-004
pub async fn collect_info() -> InfoReport {
    let config = laravel::config();
    let packages = gp247_packages().await;
    let versions = REPORTED_CRATES
        .iter()
        .map(|name| {
            let crate_name = format!("gp247-{name}");
            let version = packages
                .iter()
                .find(|package| package.name == crate_name)
                .map(|package| package.version.clone());
            ((*name).to_string(), version)
        })
        .collect();
    let (state, pending_migrations) = match InstallProbe::database().await {
        Ok(()) => (
            InstallProbe::state().await.ok(),
            InstallProbe::pending_migrations().await.ok(),
        ),
        Err(_) => (None, None),
    };
    let cache = config
        .cache
        .stores
        .get(&config.cache.default)
        .map_or_else(|| config.cache.default.clone(), |store| store.driver().to_string());
    let queue = config.queue.connections.get(&config.queue.default).map_or_else(
        || config.queue.default.clone(),
        |connection| connection.driver().to_string(),
    );
    let drivers = BTreeMap::from([
        ("database", config.database.default.clone()),
        ("cache", cache),
        ("queue", queue),
        ("session", session_driver(&config.session.driver)),
    ]);
    InfoReport {
        app: config.app.name.clone(),
        versions,
        installed: state.map(|state| state == InstallState::Installed),
        pending_migrations,
        drivers,
        extensions: if matches!(state, Some(InstallState::Installed | InstallState::Prepared)) {
            installed_extensions().await
        } else {
            Vec::new()
        },
    }
}

/// Running extensions as `<group>/<key>@<version>` (empty when they cannot be read).
async fn installed_extensions() -> Vec<String> {
    match crate::plugin_manager::application::records::all_records().await {
        Ok(records) => records
            .into_iter()
            .filter_map(|r| {
                r.active_version
                    .map(|version| format!("{}/{}@{version}", r.group, r.key))
            })
            .collect(),
        Err(error) => {
            tracing::warn!(error = %format!("{error:#}"), "installed extensions unavailable");
            Vec::new()
        }
    }
}
