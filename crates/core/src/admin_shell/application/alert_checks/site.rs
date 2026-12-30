//! Checks of the site's settings.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::time::Duration;

use laravel::cache;
use laravel::config::app::Environment;
use laravel::db;

use crate::admin_shell::application::password_policy::{ADMIN_AUDIENCE, policy_for};
use crate::admin_shell::domain::system_alert::{assess_https, assess_password_length, assess_proxies, assess_secrets};
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::runtime_config::cipher;
use crate::system_cli::domain::health::AlertFix;
use crate::system_cli::{CheckFuture, HealthCheck, Precondition};

/// Cache key of the last undeclared proxy an administrator came through.
pub const UNDECLARED_PROXY: &str = "gp247:alert:undeclared-proxy";

/// `https`: visitors and the session cookie must travel encrypted.
pub struct HttpsCheck;

impl HealthCheck for HttpsCheck {
    fn name(&self) -> &'static str {
        "https"
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let config = laravel::config();
            // WHY the same default as the framework: without a setting the cookie follows `APP_URL`.
            let secure = config
                .session
                .secure
                .unwrap_or_else(|| config.app.url.to_ascii_lowercase().starts_with("https"));
            Ok(assess_https(
                &config.app.url,
                secure,
                config.app.env == Environment::Production,
            ))
        })
    }
}

/// `trusted_proxies`: behind an undeclared proxy every visitor has the proxy's address, in the logs and for the limits
/// of failed sign-ins.
pub struct TrustedProxiesCheck;

impl HealthCheck for TrustedProxiesCheck {
    fn name(&self) -> &'static str {
        "trusted_proxies"
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(assess_proxies(cache::get::<String>(UNDECLARED_PROXY).await?.as_deref())) })
    }
}

/// `password_policy`: how short the passwords of administrators may be.
pub struct PasswordPolicyCheck;

impl HealthCheck for PasswordPolicyCheck {
    fn name(&self) -> &'static str {
        "password_policy"
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "password_policy",
            label: "admin.alerts.fix_password_policy",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async { Ok(assess_password_length(policy_for(ADMIN_AUDIENCE).await?.min())) })
    }
}

/// `secret_decryptable`: mail, payment and services stop when their stored secrets no longer decrypt.
pub struct SecretsCheck;

impl HealthCheck for SecretsCheck {
    fn name(&self) -> &'static str {
        "secret_decryptable"
    }

    fn cache_for(&self) -> Duration {
        Duration::from_secs(3600)
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let rows = db::query!(
                "SELECT key, value FROM gp247_admin_config
                 WHERE security <> 0 AND value IS NOT NULL AND value <> '' ORDER BY key, store_id"
            )
            .select_as::<(String, String)>()
            .await?;
            let cipher = cipher(laravel::config().section::<CoreConfig>());
            let mut unreadable: Vec<String> = rows
                .into_iter()
                .filter(|(_, sealed)| cipher.decrypt(sealed).is_err())
                .map(|(key, _)| key)
                .collect();
            unreadable.dedup();
            Ok(assess_secrets(unreadable))
        })
    }
}
