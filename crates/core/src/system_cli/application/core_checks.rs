//! Health checks the core registers: the cache store and debug mode in production.
// @aidlc-unit system-cli
// @aidlc-story US-CLI-doctor-cache-store
// @aidlc-story US-CLI-doctor-registered-checks
// @aidlc-adr ADR-system-cli-health-check-registry

use laravel::config::app::Environment;
use laravel::config::cache::StoreConfig;
use laravel::db::{self, col};

use super::health_checks::{CheckFuture, HealthCheck};
use super::precondition::Precondition;
use crate::system_cli::domain::cache_store::assess_cache_store;
use crate::system_cli::domain::health::{HealthLevel, HealthReport};

/// `cache_store`: values must be shared between the web processes and the workers.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-cache-store
pub struct CacheStoreCheck;

impl HealthCheck for CacheStoreCheck {
    fn name(&self) -> &'static str {
        "cache_store"
    }

    /// Runs with the database up: the `database` store counts its expired rows.
    fn needs(&self) -> Precondition {
        Precondition::Database
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let config = laravel::config();
            let store = config.cache.stores.get(&config.cache.default);
            let driver = store.map_or(config.cache.default.as_str(), StoreConfig::driver);
            let expired = match store {
                Some(StoreConfig::Database(database)) => Some(expired_rows(database).await?),
                _ => None,
            };
            Ok(assess_cache_store(driver, expired))
        })
    }
}

/// Expired rows of the `database` cache store's table.
async fn expired_rows(store: &laravel::config::cache::DatabaseStore) -> laravel::Result<u64> {
    let connection = match &store.connection {
        Some(name) => db::connection(name)?,
        None => db::default_connection()?,
    };
    let count = connection
        .table(store.table.as_str())
        .filter(col("expiration").le(laravel::now()))
        .count()
        .await?;
    Ok(count)
}

/// `app_debug`: debug pages must be off in production, or errors show configuration and source code.
///
/// AI-DLC: unit system-cli · story US-CLI-doctor-registered-checks
pub struct AppDebugCheck;

impl AppDebugCheck {
    /// Judges the debug switch against the environment.
    pub fn assess() -> HealthReport {
        let app = &laravel::config().app;
        match (&app.env, app.debug) {
            (Environment::Production, true) => HealthReport::new(
                HealthLevel::Critical,
                "APP_DEBUG=true in production shows configuration and code in error pages; set APP_DEBUG=false",
            ),
            (_, true) => HealthReport::new(HealthLevel::Info, "debug mode on (not production)"),
            (_, false) => HealthReport::new(HealthLevel::Ok, "debug mode off"),
        }
    }
}

impl HealthCheck for AppDebugCheck {
    fn name(&self) -> &'static str {
        "app_debug"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(Self::assess()) })
    }
}
