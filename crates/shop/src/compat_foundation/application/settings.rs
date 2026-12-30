//! Shop settings in force for a store: the GLOBAL base overridden by the store's own rows (S-Cart PHP
//! `gp247_config`, which falls back to the global row when the store has none). Every reader of a shop setting
//! goes through here, so a switch saved for every store reaches the stores that never overrode it.
// @aidlc-unit compat-foundation
// @aidlc-story US-SADM-shop-config-scope-levels
// @aidlc-adr ADR-shop-admin-shop-config-hub-tabs

use std::collections::BTreeMap;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;

/// Whether switch `key` is on in `values`: saved and neither blank nor `0` (as S-Cart PHP reads them); a switch never
/// saved is off.
///
/// AI-DLC: unit compat-foundation · story US-SADM-shop-config-scope-levels
pub fn is_on(values: &BTreeMap<String, String>, key: &str) -> bool {
    values.get(key).is_some_and(|value| !matches!(value.trim(), "" | "0"))
}

/// Every setting in force for `store`: GLOBAL values, then the store's own on top.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit compat-foundation · story US-SADM-shop-config-scope-levels
pub async fn effective(store: &StoreId) -> laravel::Result<BTreeMap<String, String>> {
    let config = laravel::resolve::<CoreConfigRepository>().await?;
    let global = config.values(&StoreId::global()).await?;
    let mut values: BTreeMap<String, String> = global.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
    if !store.is_global() {
        let own = config.values(store).await?;
        values.extend(own.iter().map(|(key, value)| (key.clone(), value.clone())));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_on_when_saved_and_not_zero() {
        let values: BTreeMap<String, String> = [("a", "1"), ("b", "0"), ("c", " "), ("d", "yes")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        assert!(is_on(&values, "a") && is_on(&values, "d"));
        assert!(!is_on(&values, "b") && !is_on(&values, "c") && !is_on(&values, "never_saved"));
    }
}
