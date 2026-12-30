//! Settings of `plugin-manager`, read from the application's environment.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-zip-intake-hardening
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use std::path::PathBuf;

use laravel::config::Section;

use crate::plugin_manager::domain::package_paths::MAX_ZIP_BYTES;

/// Smallest number of versions kept per extension (the active one and the previous one, for rollback).
pub const MIN_KEEP_VERSIONS: u32 = 2;

/// Where extension packages live and how much an upload may weigh.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Section)]
pub struct PluginManagerConfig {
    /// Directory of declarative plugin versions (`<dir>/<Key>/<version>/`).
    #[env("GP247_PLUGIN_STORAGE", default = "storage/extensions/plugins")]
    pub plugin_storage: String,
    /// Directory where packages are extracted and checked before they are installed.
    #[env("GP247_EXTENSION_STAGING", default = "storage/extensions/.staging")]
    pub staging: String,
    /// Largest uploaded package, in megabytes (capped at 25).
    #[env("GP247_EXTENSION_UPLOAD_MB", default = 25)]
    pub upload_mb: u32,
    /// Versions kept per extension (at least 2).
    #[env("GP247_EXTENSION_KEEP_VERSIONS", default = 2)]
    pub keep_versions: u32,
    /// Consecutive counted failures that hide an external service (B5b).
    #[env("GP247_SERVICE_FAILURE_THRESHOLD", default = 3)]
    pub failure_threshold: u32,
    /// Webhook calls accepted per service and minute (B5b).
    #[env("GP247_WEBHOOK_RATE_PER_MINUTE", default = 120)]
    pub webhook_rate_per_minute: u32,
}

impl PluginManagerConfig {
    /// Directory of declarative plugin versions.
    pub fn plugin_dir(&self) -> PathBuf {
        PathBuf::from(&self.plugin_storage)
    }

    /// Staging directory.
    pub fn staging_dir(&self) -> PathBuf {
        PathBuf::from(&self.staging)
    }

    /// Largest upload in bytes: the setting, never above the zip limit nor below 1 MB.
    pub fn upload_limit_bytes(&self) -> u64 {
        (u64::from(self.upload_mb.max(1)) * 1024 * 1024).min(MAX_ZIP_BYTES)
    }

    /// Largest upload in whole megabytes (for the route's upload limit).
    pub fn upload_limit_mb(&self) -> u64 {
        self.upload_limit_bytes() / (1024 * 1024)
    }

    /// Versions kept per extension.
    pub fn keep(&self) -> usize {
        usize::try_from(self.keep_versions.max(MIN_KEEP_VERSIONS)).unwrap_or(2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(upload_mb: u32, keep_versions: u32) -> PluginManagerConfig {
        PluginManagerConfig {
            plugin_storage: "p".into(),
            staging: "s".into(),
            upload_mb,
            keep_versions,
            failure_threshold: 3,
            webhook_rate_per_minute: 120,
        }
    }

    #[test]
    fn limits_stay_within_the_package_rules() {
        assert_eq!(config(100, 2).upload_limit_mb(), 25);
        assert_eq!(config(0, 2).upload_limit_mb(), 1);
        assert_eq!(config(10, 0).keep(), 2);
        assert_eq!(config(10, 5).keep(), 5);
        assert_eq!(config(10, 5).plugin_dir(), PathBuf::from("p"));
        assert_eq!(config(10, 5).staging_dir(), PathBuf::from("s"));
    }
}
