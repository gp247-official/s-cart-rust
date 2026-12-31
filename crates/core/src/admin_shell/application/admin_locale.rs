//! Admin language of the current request (ADR-admin-shell-admin-client-i18n decision 5): kept in the session under
//! the same key as S-Cart PHP, chosen among the active rows of `gp247_admin_language`.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-007
// @aidlc-adr ADR-admin-shell-admin-client-i18n

use std::time::Duration;

use laravel::db::{self, col};
use serde::{Deserialize, Serialize};

use super::i18n::version;

use crate::admin_shell::domain::admin_locale::choose_locale;
use crate::compat_foundation::application::content_cache;
use crate::compat_foundation::infrastructure::translations::set_current_locale;
use crate::kernel::{Locale, StoreId};

/// Session key of the chosen admin language (PHP: `session('locale')`).
pub const LOCALE_SESSION_KEY: &str = "locale";
/// How long a process trusts the cached language list when the translation version did not move.
const LANGUAGES_TTL: Duration = Duration::from_secs(300);

/// An admin language the administrator may switch to.
///
/// AI-DLC: unit admin-shell · story US-UI-007
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct AdminLanguage {
    /// Locale code (`en`, `vi`).
    pub code: String,
    /// Name shown in the switcher, in its own language.
    pub name: String,
    /// Whether the language is written right to left.
    pub rtl: bool,
}

/// Active admin languages in display order.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn active_languages() -> laravel::Result<Vec<AdminLanguage>> {
    // WHY: every admin page needs the list; the key follows the translation version so a language change that
    // reloads the dictionaries also reloads the list, and the TTL bounds staleness for direct table edits.
    content_cache::remember_at(&[version().await?], "gp247:admin_languages", LANGUAGES_TTL, async || {
        db::query!(
            "SELECT code, name, COALESCE(rtl, 0) = 1 AS rtl FROM gp247_admin_language WHERE status = 1 ORDER BY sort, code"
        )
        .select_as::<AdminLanguage>()
        .await
    })
    .await
}

/// Language set on `store`, if any.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn store_language(store: &StoreId) -> laravel::Result<Option<String>> {
    let languages = db::table("gp247_admin_store")
        .filter(col("id").eq(store.as_str()))
        .pluck::<String>("language")
        .await?;
    Ok(languages.into_iter().next())
}

/// Chooses the admin language from `chosen` (the session value), binds it to the request and returns it with the
/// languages offered in the switcher. A database or cache failure falls back to English with no switcher, so the
/// admin (and its error pages) still render.
///
/// # Errors
///
/// None today; the `Result` keeps the signature open for failures that must stop the request.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn apply_admin_locale(chosen: Option<String>) -> laravel::Result<(Locale, Vec<AdminLanguage>)> {
    let languages = active_languages().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "admin languages unavailable; using the fallback language");
        Vec::new()
    });
    let offered: Vec<&str> = languages.iter().map(|language| language.code.as_str()).collect();
    let chosen = chosen.filter(|code| offered.contains(&code.as_str()));
    // WHY: the store's language is read only when the session holds no offered choice (most requests skip it).
    let store_default = match chosen {
        Some(_) => None,
        None if offered.is_empty() => None,
        None => store_language(&StoreId::root()).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "store language unavailable; using the first active language");
            None
        }),
    };
    let locale = choose_locale(chosen.as_deref(), store_default.as_deref(), &offered);
    set_current_locale(&locale);
    Ok((locale, languages))
}

/// Whether `code` is an active admin language.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-007
pub async fn is_offered(code: &str) -> laravel::Result<bool> {
    Ok(active_languages().await?.iter().any(|language| language.code == code))
}
