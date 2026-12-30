//! Typed capability registries: a Unit that owns a capability (shipping, payment, address, search, captcha)
//! defines it with [`Capability`]; providers register against version N or N-1 at boot; consumers ask for the
//! providers of a store, filtered by the extensions running there. External services (P2) join through the
//! adapter the owning Unit registers at boot (ADR-plugin-manager-capability-registry, "Sửa B5b").
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-capability-registry

use std::fmt;
use std::sync::Arc;

use laravel::config::Config;
use serde::Serialize;

use super::active::ActiveSnapshot;
use super::kinds::KindFuture;
use super::service_handle::ServiceHandle;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// A capability whose specification its owning Unit versions.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub trait Capability: Send + Sync + 'static {
    /// Name (`shipping`, `payment`, `address`, `search`, `captcha`).
    const NAME: &'static str;
    /// Current specification version N (N-1 is still accepted).
    const VERSION: u32;
    /// Provider interface.
    type Provider: ?Sized + Send + Sync + 'static;

    /// Readiness of `provider` for `store` (configured, reachable…); `Ok` by default.
    fn readiness(provider: Arc<Self::Provider>, store: StoreId) -> KindFuture<'static, Readiness> {
        let _ = (provider, store);
        Box::pin(async { Readiness::Ok })
    }
}

/// Readiness of one provider, worst first when sorted.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "message", rename_all = "snake_case")]
pub enum Readiness {
    /// Cannot work (message key for administrators).
    Error(String),
    /// Works with a limitation.
    Warning(String),
    /// Ready.
    Ok,
}

/// Who brings a provider.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderOwner {
    /// The core: always on.
    Core,
    /// An extension, on where it runs.
    Extension {
        /// Group.
        group: ExtensionGroup,
        /// Key.
        key: String,
    },
}

/// A registered provider.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct RegisteredProvider<C: Capability> {
    /// Unique provider id within the capability.
    pub id: String,
    /// Owner.
    pub owner: ProviderOwner,
    /// Specification version it implements.
    pub spec_version: u32,
    /// Position (ascending, then id).
    pub order: i32,
    /// The provider.
    pub provider: Arc<C::Provider>,
}

impl<C: Capability> Clone for RegisteredProvider<C> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            owner: self.owner.clone(),
            spec_version: self.spec_version,
            order: self.order,
            provider: Arc::clone(&self.provider),
        }
    }
}

impl<C: Capability> fmt::Debug for RegisteredProvider<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredProvider")
            .field("capability", &C::NAME)
            .field("id", &self.id)
            .field("owner", &self.owner)
            .field("spec_version", &self.spec_version)
            .finish()
    }
}

/// Why a provider was not registered.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CapabilityError {
    /// The provider implements a specification version outside N / N-1.
    #[error("provider {id} of {capability} implements version {got}; accepted: {accepted}")]
    UnsupportedVersion {
        /// Capability name.
        capability: &'static str,
        /// Provider id.
        id: String,
        /// Its version.
        got: u32,
        /// Accepted versions.
        accepted: String,
    },
    /// Another provider has the same id.
    #[error("provider {id} of {capability} is registered twice")]
    Duplicate {
        /// Capability name.
        capability: &'static str,
        /// Provider id.
        id: String,
    },
}

/// Builds the provider of capability `C` for one running external service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub type ServiceAdapter<C> = Arc<dyn Fn(ServiceHandle) -> Arc<<C as Capability>::Provider> + Send + Sync>;

/// Position of service providers after the bundled and core ones.
pub const SERVICE_PROVIDER_ORDER: i32 = 1000;

/// Providers of capability `C`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub struct CapabilityRegistry<C: Capability> {
    providers: Vec<RegisteredProvider<C>>,
    service_adapter: Option<ServiceAdapter<C>>,
}

impl<C: Capability> Default for CapabilityRegistry<C> {
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            service_adapter: None,
        }
    }
}

impl<C: Capability> Clone for CapabilityRegistry<C> {
    fn clone(&self) -> Self {
        Self {
            providers: self.providers.clone(),
            service_adapter: self.service_adapter.clone(),
        }
    }
}

impl<C: Capability> fmt::Debug for CapabilityRegistry<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(&self.providers).finish()
    }
}

impl<C: Capability> CapabilityRegistry<C> {
    /// Whether a provider of version `version` is accepted (N or N-1).
    pub fn accepts(version: u32) -> bool {
        version == C::VERSION || version.checked_add(1) == Some(C::VERSION)
    }

    /// Registers `provider`.
    ///
    /// # Errors
    ///
    /// [`CapabilityError::UnsupportedVersion`] outside N / N-1; [`CapabilityError::Duplicate`] for a known id.
    pub fn register(&mut self, provider: RegisteredProvider<C>) -> Result<(), CapabilityError> {
        if !Self::accepts(provider.spec_version) {
            return Err(CapabilityError::UnsupportedVersion {
                capability: C::NAME,
                id: provider.id,
                got: provider.spec_version,
                accepted: format!("{} or {}", C::VERSION, C::VERSION.saturating_sub(1)),
            });
        }
        if self.providers.iter().any(|p| p.id == provider.id) {
            return Err(CapabilityError::Duplicate {
                capability: C::NAME,
                id: provider.id,
            });
        }
        self.providers.push(provider);
        self.providers.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        Ok(())
    }

    /// Every registered provider, in order.
    pub fn all(&self) -> &[RegisteredProvider<C>] {
        &self.providers
    }

    /// Sets the adapter turning a running external service into a provider of `C`.
    pub fn set_service_adapter(&mut self, adapter: ServiceAdapter<C>) {
        self.service_adapter = Some(adapter);
    }

    /// Providers whose owner runs for `store`, in order, then the running external services of `store` that
    /// provide `C` at version N or N-1 (circuit closed — open circuits are not in the snapshot).
    pub fn providers_for(&self, store: &StoreId, active: &ActiveSnapshot) -> Vec<RegisteredProvider<C>> {
        let mut found: Vec<RegisteredProvider<C>> = self
            .providers
            .iter()
            .filter(|p| match &p.owner {
                ProviderOwner::Core => true,
                ProviderOwner::Extension { group, key } => active.is_enabled(*group, key, store),
            })
            .cloned()
            .collect();
        if let Some(adapter) = &self.service_adapter {
            let versions = [C::VERSION, C::VERSION.saturating_sub(1)];
            for service in active.services_providing(store, C::NAME, &versions) {
                let Some(endpoint) = active.service(&service.key) else {
                    continue;
                };
                let spec_version = service
                    .manifest
                    .capabilities
                    .iter()
                    .filter(|c| c.name == C::NAME && versions.contains(&c.version))
                    .map(|c| c.version)
                    .max()
                    .unwrap_or(C::VERSION);
                found.push(RegisteredProvider {
                    id: format!("svc:{}", service.key),
                    owner: ProviderOwner::Extension {
                        group: ExtensionGroup::Plugins,
                        key: service.key.clone(),
                    },
                    spec_version,
                    order: SERVICE_PROVIDER_ORDER,
                    provider: adapter(ServiceHandle::new(&service.key, endpoint)),
                });
            }
        }
        found
    }

    /// Readiness of every provider of `store`; a provider that fails or panics reports an error of its own.
    pub async fn readiness(&self, store: &StoreId, active: &ActiveSnapshot) -> Vec<(String, Readiness)> {
        let mut results = Vec::new();
        for registered in self.providers_for(store, active) {
            let handle = laravel::task::spawn(C::readiness(Arc::clone(&registered.provider), store.clone()));
            let readiness = handle.await.unwrap_or_else(|_| {
                tracing::error!(capability = C::NAME, provider = %registered.id, "provider readiness check panicked");
                Readiness::Error("plugin.capability.readiness_failed".to_string())
            });
            results.push((registered.id, readiness));
        }
        results
    }
}

/// Providers of `C` declared so far, kept in the application's configuration until the core locks them.
struct DeclaredProviders<C: Capability>(CapabilityRegistry<C>);

impl<C: Capability> Clone for DeclaredProviders<C> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Registers `provider` from a provider's `config` hook.
///
/// # Errors
///
/// As [`CapabilityRegistry::register`]; the caller logs it and decides whether its crate can start.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn register_provider<C: Capability>(
    config: &mut Config,
    provider: RegisteredProvider<C>,
) -> Result<(), CapabilityError> {
    if config.get::<DeclaredProviders<C>>().is_none() {
        config.set(DeclaredProviders::<C>(CapabilityRegistry::default()));
    }
    match config.get_mut::<DeclaredProviders<C>>() {
        Some(declared) => declared.0.register(provider),
        None => Ok(()),
    }
}

/// Registers the adapter of `C` for external services from the owning Unit's `config` hook, and records that
/// services may provide `C` at version N / N-1 (checked when a service is registered).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub fn register_service_adapter<C: Capability>(config: &mut Config, adapter: ServiceAdapter<C>) {
    if config.get::<DeclaredProviders<C>>().is_none() {
        config.set(DeclaredProviders::<C>(CapabilityRegistry::default()));
    }
    if let Some(declared) = config.get_mut::<DeclaredProviders<C>>() {
        declared.0.set_service_adapter(adapter);
    }
    if config.get::<ServiceCapabilities>().is_none() {
        config.set(ServiceCapabilities::default());
    }
    if let Some(catalog) = config.get_mut::<ServiceCapabilities>() {
        catalog.0.retain(|(name, _)| *name != C::NAME);
        catalog.0.push((C::NAME, C::VERSION));
    }
}

/// Capabilities external services may provide, with their current version N.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceCapabilities(Vec<(&'static str, u32)>);

impl ServiceCapabilities {
    /// The capabilities registered in `config`.
    pub fn declared(config: &Config) -> Self {
        config.get::<Self>().cloned().unwrap_or_default()
    }

    /// Current version of `name`, when services may provide it.
    pub fn version_of(&self, name: &str) -> Option<u32> {
        self.0
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, version)| *version)
    }

    /// Whether a service may provide `name` at `version` (N or N-1).
    pub fn accepts(&self, name: &str, version: u32) -> Option<bool> {
        self.version_of(name)
            .map(|current| version == current || version.checked_add(1) == Some(current))
    }
}

/// The providers of `C` every crate declared (empty when none did).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn declared_providers<C: Capability>(config: &Config) -> CapabilityRegistry<C> {
    config
        .get::<DeclaredProviders<C>>()
        .map(|d| d.0.clone())
        .unwrap_or_default()
}

/// Captcha capability defined by the core (version 1).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy)]
pub struct CaptchaCapability;

/// What a captcha shows on a form.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptchaWidget {
    /// Markup printed inside the form as it is: the provider escapes what it puts there.
    pub html: String,
    /// Name of the field carrying the answer.
    pub field: String,
}

/// A captcha provider.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub trait CaptchaProvider: Send + Sync {
    /// What to show on form `page`; `None` (the default) for a provider that cannot draw one, whose form then stays
    /// open.
    fn widget<'a>(&'a self, page: &'a str) -> KindFuture<'a, Option<CaptchaWidget>> {
        let _ = page;
        Box::pin(async { None })
    }

    /// Whether `response` answers the challenge for the visitor at `ip`.
    fn verify<'a>(&'a self, response: &'a str, ip: Option<&'a str>) -> KindFuture<'a, bool>;
}

impl Capability for CaptchaCapability {
    const NAME: &'static str = "captcha";
    const VERSION: u32 = 1;
    type Provider = dyn CaptchaProvider;
}
