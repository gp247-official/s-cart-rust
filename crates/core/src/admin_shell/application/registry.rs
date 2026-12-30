//! Wiring of the UI slot registry: every crate adds its slots from its provider's `config` hook, the core
//! locks them once in `register` and serves the locked registry to handlers (ADR-admin-shell-ui-slot-registry).
//!
//! The builder lives in the application's [`Config`], not in a global, so each application — and each test
//! application running in parallel — has its own registry.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-story US-admin-shell-config-hub-tab-registry
// @aidlc-adr ADR-admin-shell-ui-slot-registry

use std::ops::Deref;
use std::sync::Arc;

use laravel::config::Config;

use crate::admin_shell::domain::registry::{Registry, RegistryBuilder, RegistryError};

/// Slots declared so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct AdminSlots(RegistryBuilder);

/// Builder of the admin slots of the application being configured; call it from a provider's `config` hook.
///
/// ```ignore
/// fn config(&self, config: &mut Config, _env: &Env) {
///     admin_slots(config)
///         .routes(["reports", "reports/*"])
///         .menu(MenuItem::link("reports", "plugin.reports.title", "reports").parent("system"));
/// }
/// ```
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
pub fn admin_slots(config: &mut Config) -> &mut RegistryBuilder {
    if config.get::<AdminSlots>().is_none() {
        config.set(AdminSlots::default());
    }
    &mut config
        .get_mut::<AdminSlots>()
        .expect("admin slots were inserted just above")
        .0
}

/// Locks every slot declared in `config`.
///
/// # Errors
///
/// Returns every [`RegistryError`] found (duplicate keys, undeclared paths, malformed entries) so a broken
/// plugin stops the application at start instead of showing a half-built admin.
pub fn lock_slots(config: &Config) -> Result<AdminRegistry, Vec<RegistryError>> {
    let builder = config
        .get::<AdminSlots>()
        .map(|slots| slots.0.clone())
        .unwrap_or_default();
    builder.lock().map(|registry| AdminRegistry(Arc::new(registry)))
}

/// Locked registry, registered as an instance by the core provider and resolved by handlers and middleware.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
#[derive(Clone)]
pub struct AdminRegistry(Arc<Registry>);

impl AdminRegistry {
    /// Wraps an already locked registry (tests and tools).
    pub fn new(registry: Registry) -> Self {
        Self(Arc::new(registry))
    }
}

impl Deref for AdminRegistry {
    type Target = Registry;

    /// The locked registry.
    fn deref(&self) -> &Registry {
        &self.0
    }
}

/// Renders lock errors as one line each, for the start-up failure message.
pub fn describe_errors(errors: &[RegistryError]) -> String {
    errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin_shell::domain::admin_path::AdminPath;
    use crate::admin_shell::domain::registry::MenuItem;

    #[test]
    fn slots_added_from_several_hooks_end_up_in_one_registry() {
        let mut config = Config::default();
        admin_slots(&mut config).routes(["reports"]);
        admin_slots(&mut config).menu(MenuItem::link("reports", "Reports", "reports"));
        let registry = lock_slots(&config).expect("valid slots");
        assert!(registry.declares(&AdminPath::parse("reports").unwrap()));
        assert_eq!(registry.menu().len(), 1);
    }

    #[test]
    fn an_application_without_slots_gets_an_empty_registry() {
        let registry = lock_slots(&Config::default()).expect("empty registry");
        assert!(registry.menu().is_empty());
    }

    #[test]
    fn lock_errors_are_reported_together() {
        let mut config = Config::default();
        admin_slots(&mut config).menu(MenuItem::link("a", "A", "missing"));
        admin_slots(&mut config).menu(MenuItem::link("a", "A", "missing"));
        let errors = lock_slots(&config).err().expect("invalid slots");
        assert!(errors.len() >= 2, "{errors:?}");
        assert!(describe_errors(&errors).contains("; "));
    }
}
