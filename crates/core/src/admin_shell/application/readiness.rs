//! Conditions of the configuration forms: a crate registers a function for a form, and the form shows what it finds for
//! the store being edited. Such a function reads settings only — it never calls the network — and one that fails leaves
//! the form usable.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-config-form-readiness
// @aidlc-adr ADR-admin-shell-alerts-from-health-checks

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use laravel::config::Config;

use super::translator::Translator;
use crate::admin_shell::domain::readiness::{ReadinessItem, ReadinessState, pressing_first};
use crate::kernel::StoreId;

/// Future a readiness function returns.
pub type ReadinessFuture = Pin<Box<dyn Future<Output = laravel::Result<Vec<ReadinessItem>>> + Send>>;

/// The conditions of a form for a store.
pub type ReadinessFn = fn(StoreId) -> ReadinessFuture;

/// Readiness functions by form key.
#[derive(Clone, Default)]
pub struct FormReadiness(BTreeMap<String, ReadinessFn>);

/// Registers the conditions of configuration form `form`; call it in a provider's `config` hook.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
pub fn form_readiness(config: &mut Config, form: impl Into<String>, conditions: ReadinessFn) {
    let mut known = config.get::<FormReadiness>().cloned().unwrap_or_default();
    known.0.insert(form.into(), conditions);
    config.set(known);
}

impl FormReadiness {
    /// The conditions of `form` for `store`, what is missing first; nothing for a form without any.
    ///
    /// AI-DLC: unit admin-shell · story US-admin-shell-config-form-readiness
    pub async fn of(&self, form: &str, store: &StoreId, labels: &Translator) -> Vec<ReadinessItem> {
        let Some(conditions) = self.0.get(form) else {
            return Vec::new();
        };
        match conditions(store.clone()).await {
            Ok(items) => pressing_first(items),
            Err(error) => {
                tracing::error!(form, error = %format!("{error:#}"), "readiness of a form could not be checked");
                vec![ReadinessItem {
                    key: "unchecked".to_owned(),
                    state: ReadinessState::Warning,
                    message: labels.get("admin.config_form.readiness_failed", &[]),
                    fix_url: None,
                    fix_label: None,
                }]
            }
        }
    }
}
