//! Texts the running declarative plugins and templates bring: `lang/<locale>.json` of each package, read into the shared
//! translations. A package only names its own things (`ext.<Key>.…`); a file or a text that does not fit is left out and
//! logged, never an error, so one package cannot cost the shop its labels.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-CMP-language-fallback-en
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

use std::collections::HashMap;
use std::path::Path;

use super::active::{ActiveExtensions, ActiveSnapshot};
use super::declarative::read_text;
use crate::compat_foundation::application::cache_version::unavailable;
use crate::compat_foundation::application::translation::TranslationEntry;
use crate::kernel::error::DomainError;

/// First part of every translation key a plugin may bring; the plugin's own key follows.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub const TEXT_PREFIX: &str = "ext.";

/// Texts of the declarative plugins and templates turned on in this site, as they are now in the database and on disk.
///
/// # Errors
///
/// [`DomainError`] when the extensions cannot be read (the cause is logged).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn plugin_texts() -> Result<Vec<TranslationEntry>, DomainError> {
    let active = laravel::resolve::<ActiveExtensions>()
        .await
        .map_err(|error| unavailable("running extensions", &error))?;
    // WHY not `current()`: its snapshot may be a second old, and the texts read from it would then stay for as long as
    // the version of the translations does.
    let snapshot = active.load().await?;
    laravel::task::spawn_blocking(move || texts_of(&snapshot))
        .await
        .map_err(|error| unavailable("texts of the extensions", &laravel::Error::from(error)))
}

/// The texts in the language files of `snapshot` (blocking file reads).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn texts_of(snapshot: &ActiveSnapshot) -> Vec<TranslationEntry> {
    let mut entries = Vec::new();
    for file in snapshot.lang_files() {
        let own = format!("{TEXT_PREFIX}{}.", file.key);
        let Some(texts) = read_texts(&file.path) else {
            tracing::warn!(plugin = %file.key, locale = %file.locale, "language file cannot be read; its texts are left out");
            continue;
        };
        let (mine, foreign): (Vec<_>, Vec<_>) = texts.into_iter().partition(|(key, _)| key.starts_with(&own));
        if !foreign.is_empty() {
            tracing::warn!(plugin = %file.key, locale = %file.locale, left_out = foreign.len(), "texts whose key does not start with `{own}` are left out");
        }
        entries.extend(mine.into_iter().map(|(key, text)| TranslationEntry {
            locale: file.locale.as_str().to_string(),
            key,
            text,
        }));
    }
    entries
}

/// The texts of one language file; `None` when it is not a small JSON object of strings.
fn read_texts(path: &Path) -> Option<HashMap<String, String>> {
    serde_json::from_str(&read_text(path, "").ok()?).ok()
}
