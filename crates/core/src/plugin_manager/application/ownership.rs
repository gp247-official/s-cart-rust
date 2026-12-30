//! Before a package is stored: its key and every configuration key it derives must be free or already its own —
//! never a row of the core (`smtp_host`…) or of another extension, and never a key that derives the settings of
//! another extension. A clash is refused (`key_reserved`) before any side effect.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use super::lifecycle_support::{LifecycleError, LifecycleResult};
use super::records::{VERSION_CODE, all_records, config_rows};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::domain::config_form::ConfigFormSpec;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::key_ownership::{foreign_rows, keys_overlap, managed_keys};
use crate::plugin_manager::domain::manifest::Manifest;

/// Refuses `manifest` when its key or a configuration key it derives belongs to someone else.
///
/// # Errors
///
/// `key_reserved` naming every clashing key; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn check_ownership(manifest: &Manifest) -> LifecycleResult<()> {
    let (group, key) = (manifest.group, manifest.key.as_str());
    let mut clashes: Vec<String> = all_records()
        .await?
        .into_iter()
        .filter(|record| !(record.group == group.as_str() && record.key == key))
        .filter(|record| keys_overlap(&record.key, key))
        .map(|record| format!("{}/{}", record.group, record.key))
        .collect();
    let params: Vec<String> = manifest
        .admin
        .config
        .iter()
        .flat_map(|section| section.fields.iter().map(|field| field.param.clone()))
        .collect();
    let keys = managed_keys(key, &params);
    // WHY not only the saved rows: a setting of the core or the shop nobody saved yet has none, and a plugin called `smtp`
    // writes the very `code` the mail settings use, so its rows would look like its own.
    let registry = laravel::resolve::<AdminRegistry>().await?;
    clashes.extend(
        registry
            .config_forms()
            .iter()
            .flat_map(ConfigFormSpec::fields)
            .filter(|field| keys.contains(&field.key))
            .map(|field| field.key.clone()),
    );
    let rows = config_rows(&keys).await?;
    clashes.extend(foreign_rows(group, key, &params, &rows, VERSION_CODE));
    clashes.sort();
    clashes.dedup();
    if clashes.is_empty() {
        Ok(())
    } else {
        Err(LifecycleError::Refused(
            clashes
                .into_iter()
                .map(|clash| PackageProblem::new(ProblemCode::KeyReserved, clash))
                .collect(),
        ))
    }
}
