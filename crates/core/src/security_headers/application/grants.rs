//! Browser features an extension crate keeps usable on the site (a store locator needs location): declared from a
//! provider's `config` hook, locked when the application starts; the core never names an extension.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-defaults
// @aidlc-adr ADR-security-headers-global-policy-middleware

use std::collections::BTreeSet;
use std::sync::Arc;

use laravel::config::Config;

use crate::security_headers::domain::policy::BrowserFeature;

/// One feature an extension asked for.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FeatureGrant {
    /// The feature kept usable.
    pub feature: BrowserFeature,
    /// Name of the crate that asked, shown to the owner.
    pub source: String,
}

/// Collects grants before the application starts.
///
/// ```ignore
/// fn config(&self, config: &mut Config, _env: &Env) {
///     security_header_grants(config).allow(BrowserFeature::Geolocation, env!("CARGO_PKG_NAME"));
/// }
/// ```
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, Default)]
pub struct SecurityHeaderGrantBuilder {
    grants: BTreeSet<FeatureGrant>,
}

impl SecurityHeaderGrantBuilder {
    /// Keeps `feature` usable on the site's own pages, on behalf of `source`.
    pub fn allow(&mut self, feature: BrowserFeature, source: impl Into<String>) -> &mut Self {
        self.grants.insert(FeatureGrant {
            feature,
            source: source.into(),
        });
        self
    }
}

/// Builder of the grants of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
pub fn security_header_grants(config: &mut Config) -> &mut SecurityHeaderGrantBuilder {
    if config.get::<SecurityHeaderGrantBuilder>().is_none() {
        config.set(SecurityHeaderGrantBuilder::default());
    }
    config
        .get_mut::<SecurityHeaderGrantBuilder>()
        .expect("grant builder was inserted just above")
}

/// Locked grants, registered as an instance by the core provider.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
#[derive(Debug, Clone, Default)]
pub struct SecurityHeaderGrants(Arc<Vec<FeatureGrant>>);

impl SecurityHeaderGrants {
    /// Locks the grants declared in `config`.
    pub fn lock(config: &Config) -> Self {
        let grants = config
            .get::<SecurityHeaderGrantBuilder>()
            .map(|builder| builder.grants.iter().cloned().collect())
            .unwrap_or_default();
        Self(Arc::new(grants))
    }

    /// Every grant, by feature then source.
    pub fn all(&self) -> &[FeatureGrant] {
        &self.0
    }

    /// The features kept usable, each once.
    pub fn features(&self) -> Vec<BrowserFeature> {
        let features: BTreeSet<BrowserFeature> = self.0.iter().map(|grant| grant.feature).collect();
        features.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_are_kept_once_and_sorted() {
        let mut config = Config::default();
        security_header_grants(&mut config)
            .allow(BrowserFeature::Geolocation, "store-locator")
            .allow(BrowserFeature::Camera, "scanner");
        security_header_grants(&mut config).allow(BrowserFeature::Geolocation, "store-locator");
        let grants = SecurityHeaderGrants::lock(&config);
        assert_eq!(grants.all().len(), 2);
        assert_eq!(grants.features(), [BrowserFeature::Camera, BrowserFeature::Geolocation]);
    }

    #[test]
    fn no_grant_keeps_every_feature_off() {
        assert!(SecurityHeaderGrants::lock(&Config::default()).features().is_empty());
        assert!(SecurityHeaderGrants::default().all().is_empty());
    }
}
