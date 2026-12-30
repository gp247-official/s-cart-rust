//! Dictionary of admin labels sent to the React client, versioned by the translation cache version so a
//! browser keeps it until a translation changes (ADR-admin-shell-admin-client-i18n).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use std::collections::BTreeMap;

use super::registry::AdminRegistry;
use crate::admin_shell::domain::registry::FIXED_TRANSLATION_PREFIXES;
use crate::compat_foundation::infrastructure::translations::CoreTranslations;
use crate::kernel::Locale;

/// Version of the translations this process serves: the one its catalog was loaded at. The dictionary URL
/// names it, so a URL always matches the texts behind it, and no shared store is read per page.
///
/// # Errors
///
/// Returns an error when the translation store cannot be resolved (a wiring error).
pub async fn version() -> laravel::Result<u64> {
    let store = laravel::resolve::<CoreTranslations>().await?;
    Ok(store.versioned_snapshot().1)
}

/// Admin labels in `locale` (English where `locale` has no text) with the version they were loaded at: the
/// fixed groups plus those the crates declared; storefront texts nobody declared are never sent.
///
/// # Errors
///
/// Returns an error when the translation store or the admin registry cannot be resolved (a wiring error).
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn dictionary(locale: &Locale) -> laravel::Result<(BTreeMap<String, String>, u64)> {
    let store = laravel::resolve::<CoreTranslations>().await?;
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let prefixes: Vec<&str> = FIXED_TRANSLATION_PREFIXES
        .into_iter()
        .chain(registry.translation_prefixes().iter().map(String::as_str))
        .collect();
    let (catalog, version) = store.versioned_snapshot();
    Ok((catalog.dictionary(locale, &prefixes), version))
}
