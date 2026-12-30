//! Looks at the server and its settings before installing; writes nothing but a probe file in `storage/`.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-single-binary-install
// @aidlc-story US-DEP-security-production-config
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime

use std::time::Duration;

use laravel::cache::Repository;
use laravel::config::app::Environment;
use laravel::config::cache::StoreConfig;
use laravel::crypt::Encrypter;

use crate::compat_foundation::application::content_cache;
use crate::compat_foundation::domain::store_host::normalize_host;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::runtime_config::cipher;
use crate::installer_deploy::domain::preflight::{self, KeyState};
use crate::system_cli::application::core_checks::AppDebugCheck;
use crate::system_cli::application::doctor::storage_row;
use crate::system_cli::application::precondition::DATABASE_TIMEOUT;
use crate::system_cli::domain::cache_store::assess_cache_store;
use crate::system_cli::domain::health::{DoctorRow, DoctorStatus, HealthReport};
use crate::system_cli::{HealthCheck, InstallProbe};

/// How long the value a connection check writes lives.
const PROBE_TTL: Duration = Duration::from_secs(10);

/// Whether the application runs in production.
pub fn is_production() -> bool {
    laravel::config().app.env == Environment::Production
}

/// `APP_KEY` finding.
pub fn check_app_key() -> HealthReport {
    let app = &laravel::config().app;
    let state = match app.key.as_deref() {
        None => KeyState::Missing,
        Some(_) if Encrypter::from_config(app).is_ok() => KeyState::Valid,
        Some(_) => KeyState::Invalid,
    };
    preflight::app_key(state)
}

/// `GP247_SECRET_KEY` finding.
pub fn check_secret_key() -> HealthReport {
    preflight::secret_key(cipher(laravel::config().section::<CoreConfig>()).has_key())
}

/// `APP_URL` finding.
pub fn check_app_url() -> HealthReport {
    let url = &laravel::config().app.url;
    preflight::app_url(url, normalize_host(url).is_some(), is_production())
}

/// `APP_ENV` finding.
pub fn check_app_env() -> HealthReport {
    preflight::app_env(&laravel::config().app.env.to_string())
}

/// Driver of the default cache store.
fn cache_driver() -> String {
    let config = laravel::config();
    config
        .cache
        .stores
        .get(&config.cache.default)
        .map_or(config.cache.default.as_str(), StoreConfig::driver)
        .to_string()
}

/// Cache store finding, without touching the database (its table may not exist yet).
fn check_cache_store() -> HealthReport {
    assess_cache_store(&cache_driver(), None)
}

/// Whether the shared cache answers: writes and reads a value that expires at once. The other stores have nothing of
/// their own to be down, and the `database` one has no table before the first install.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-docker-compose-stack
pub async fn check_cache_connection() -> HealthReport {
    let driver = cache_driver();
    if driver != "redis" {
        return preflight::cache_connection(&driver, None);
    }
    preflight::cache_connection(&driver, Some(answers(content_cache::default_store()).await))
}

/// Whether the Redis that keeps page content answers.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub async fn check_content_cache() -> HealthReport {
    if !content_cache::uses_redis() {
        return preflight::content_cache(None);
    }
    preflight::content_cache(Some(answers(content_cache::redis()).await))
}

/// Whether `store` gives back a value it was just given.
async fn answers(store: laravel::Result<Repository>) -> bool {
    let key = format!("gp247:probe:{}", laravel::str::random(12));
    let probe = async {
        let store = store?;
        store.put(&key, true, PROBE_TTL).await?;
        store.get::<bool>(&key).await
    };
    match laravel::task::timeout(DATABASE_TIMEOUT, probe).await {
        Ok(Ok(value)) => value == Some(true),
        Ok(Err(error)) => {
            tracing::warn!(error = %format!("{error:#}"), "the cache store does not answer");
            false
        }
        Err(_) => false,
    }
}

/// Everything an install needs, one row each; `fail` rows stop it.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-single-binary-install
pub async fn run_preflight() -> Vec<DoctorRow> {
    let production = is_production();
    let judged = |name: &'static str, report: HealthReport| {
        let blocks = preflight::blocks_install(name, report.level, production);
        let row = DoctorRow::from_report(name, report);
        if blocks {
            DoctorRow {
                status: DoctorStatus::Fail,
                ..row
            }
        } else {
            row
        }
    };
    vec![
        match InstallProbe::database().await {
            Ok(()) => DoctorRow::new("database", DoctorStatus::Pass, "connected"),
            Err(reason) => DoctorRow::new("database", DoctorStatus::Fail, format!("unreachable: {reason}")),
        },
        storage_row(&laravel::config().app.storage_path("")),
        judged("app_key", check_app_key()),
        judged("secret_key", check_secret_key()),
        judged("app_url", check_app_url()),
        judged("app_env", check_app_env()),
        judged(AppDebugCheck.name(), AppDebugCheck::assess()),
        judged("cache_store", check_cache_store()),
        judged("cache_connection", check_cache_connection().await),
        judged("content_cache", check_content_cache().await),
    ]
}

/// Whether a row stops the install.
pub fn has_failure(rows: &[DoctorRow]) -> bool {
    rows.iter().any(|row| row.status == DoctorStatus::Fail)
}
