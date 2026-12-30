//! Doctor lines of the unit: production settings and the background processes.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-security-production-config
// @aidlc-story US-installer-deploy-docker-compose-stack
// @aidlc-adr ADR-installer-deploy-process-heartbeat-health
// @aidlc-adr ADR-installer-deploy-generated-environment-secrets

use crate::installer_deploy::application::heartbeat::age_secs;
use crate::installer_deploy::application::preflight;
use crate::installer_deploy::domain::heartbeat::Process;
use crate::system_cli::{CheckFuture, HealthCheck, HealthReport, Precondition};

/// A check of the settings; runs without a database.
pub struct SettingCheck {
    name: &'static str,
    run: fn() -> HealthReport,
}

impl SettingCheck {
    /// The settings checks, in the order the doctor prints them.
    pub const ALL: [Self; 4] = [
        Self {
            name: "app_key",
            run: preflight::check_app_key,
        },
        Self {
            name: "secret_key",
            run: preflight::check_secret_key,
        },
        Self {
            name: "app_url",
            run: preflight::check_app_url,
        },
        Self {
            name: "app_env",
            run: preflight::check_app_env,
        },
    ];
}

impl HealthCheck for SettingCheck {
    fn name(&self) -> &'static str {
        self.name
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok((self.run)()) })
    }
}

/// Whether the shared cache answers.
pub struct CacheConnectionCheck;

impl HealthCheck for CacheConnectionCheck {
    fn name(&self) -> &'static str {
        "cache_connection"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(preflight::check_cache_connection().await) })
    }
}

/// Whether the Redis that keeps page content answers.
pub struct ContentCacheCheck;

impl HealthCheck for ContentCacheCheck {
    fn name(&self) -> &'static str {
        "content_cache"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(preflight::check_content_cache().await) })
    }
}

/// Whether a background process still shows signs of life.
pub struct ProcessCheck(pub Process);

impl HealthCheck for ProcessCheck {
    fn name(&self) -> &'static str {
        match self.0 {
            Process::Worker => "queue_worker",
            Process::Scheduler => "scheduler",
        }
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(self.0.assess(age_secs(self.0).await?)) })
    }
}
