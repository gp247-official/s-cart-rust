//! Translated labels for messages the admin shell builds on the server (flash messages, validation errors).
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use crate::compat_foundation::infrastructure::translations::{CoreTranslations, current_locale};

/// Text of `key` in the locale of the current request, with `:name` placeholders filled from `params`;
/// the key itself when no translation exists.
///
/// # Errors
///
/// Returns an error when the translation store cannot be resolved from the container.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn trans(key: &str, params: &[(&str, &str)]) -> laravel::Result<String> {
    let store = laravel::resolve::<CoreTranslations>().await?;
    Ok(store.snapshot().translate(&current_locale(), key, None, params))
}

/// The catalog and locale of the current request, for a screen that translates many labels at once.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub struct Translator {
    catalog: std::sync::Arc<crate::compat_foundation::application::translation::Catalog>,
    locale: crate::kernel::Locale,
}

impl Translator {
    /// Text of `key` with `:name` placeholders filled from `params`; the key itself when untranslated.
    pub fn get(&self, key: &str, params: &[(&str, &str)]) -> String {
        self.catalog.translate(&self.locale, key, None, params)
    }
}

/// A [`Translator`] for the current request.
///
/// # Errors
///
/// Returns an error when the translation store cannot be resolved from the container.
pub async fn translator() -> laravel::Result<Translator> {
    let store = laravel::resolve::<CoreTranslations>().await?;
    Ok(Translator {
        catalog: store.snapshot(),
        locale: current_locale(),
    })
}
