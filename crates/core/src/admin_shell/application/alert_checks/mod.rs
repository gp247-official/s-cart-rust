//! Health checks of what puts a site's owner at risk (S-Cart PHP `Support/Health`): HTTPS, undeclared reverse proxies,
//! short administrator passwords, password guessing and secrets that no longer decrypt.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-system-alerts
// @aidlc-story US-admin-shell-login-failure-alert
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

mod login_failures;
mod site;

use std::sync::Arc;

use laravel::config::Config;

pub use login_failures::LoginFailuresCheck;
pub use site::{HttpsCheck, PasswordPolicyCheck, SecretsCheck, TrustedProxiesCheck, UNDECLARED_PROXY};

use crate::system_cli::health_checks;

/// Registers the checks.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-system-alerts
pub fn declare(config: &mut Config) {
    health_checks(config)
        .add(Arc::new(HttpsCheck))
        .add(Arc::new(TrustedProxiesCheck))
        .add(Arc::new(PasswordPolicyCheck))
        .add(Arc::new(LoginFailuresCheck))
        .add(Arc::new(SecretsCheck));
}
