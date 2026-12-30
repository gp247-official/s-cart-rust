//! Adapters behind the translation store: rows of `gp247_languages`, the embedded default language set
//! (`en`, `vi`, `ja`, same data as S-Cart PHP), the request middleware that keeps the memo current and the
//! `t()` template function.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-language-fallback-en
// @aidlc-story US-CMP-japanese-default-locale
// @aidlc-story US-CMP-language-rows-via-seeder
// @aidlc-story US-CMP-text-stored-as-typed
// @aidlc-adr ADR-compat-foundation-db-backed-translation
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-command-output-envelope

use std::sync::Arc;

use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::context;
use laravel::db;
use laravel::http::{Next, Request, Response, middleware};
use laravel::view::minijinja::{self, Environment, value::Kwargs};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::provider::CoreConfig;
use crate::compat_foundation::application::translation::TranslationStore;
use crate::kernel::Locale;
use crate::system_cli::application::precondition::InstallProbe;
use crate::system_cli::{CommandReport, OutputFormat, Precondition, run_reported};

/// Context key holding the locale of the current request or job (carried into queued jobs and mail).
pub const LOCALE_CONTEXT_KEY: &str = "locale";
/// Default translations, one `[key, text, position, locale]` row each (generated from S-Cart PHP seeders).
const DEFAULT_TRANSLATIONS: &str = include_str!("../../../resources/seed/languages.json");
/// Translations added by the Rust admin shell for keys S-Cart PHP takes from framework files; same row shape,
/// kept apart so `languages.json` stays byte-for-byte the PHP data.
const ADMIN_SHELL_TRANSLATIONS: &str = include_str!("../../../resources/seed/admin_shell_languages.json");
/// Translations of the extension manager (tiers, problems, screens); same row shape.
const PLUGIN_MANAGER_TRANSLATIONS: &str = include_str!("../../../resources/seed/plugin_manager_languages.json");
/// Default languages offered by a fresh install.
const DEFAULT_LANGUAGES: &str = include_str!("../../../resources/seed/admin_languages.json");
/// Rows sent per insert statement, small enough to keep one bound JSON payload well under a megabyte.
const SEED_CHUNK: usize = 1000;

/// Name of the tick refreshing translations in servers, queue workers and long-running commands.
pub const TRANSLATIONS_TICK: &str = "gp247:translations";

/// Translation store registered as a singleton by the core provider.
pub type CoreTranslations = TranslationStore;

/// Builds the process-wide translation store from the core configuration.
pub fn translations(config: &CoreConfig) -> CoreTranslations {
    TranslationStore::new(config.config_check_interval_ms)
}

/// Tick keeping the memo current outside requests, so mail and labels rendered by a worker see admin edits.
///
/// A failing refresh of a loaded catalog is already logged by the memo; a catalog that never loaded
/// was reported at boot, so the tick only notes it at debug level instead of every interval.
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
pub async fn refresh_translation_memo(store: Inject<CoreTranslations>) -> laravel::Result<()> {
    // WHY asked first: before the site is installed there is no table to read, and every try would log an error.
    if store.snapshot().is_empty() && !matches!(InstallProbe::installed().await, Ok(true)) {
        return Ok(());
    }
    if let Err(error) = store.refresh().await {
        tracing::debug!(%error, "translations still not loaded");
    }
    Ok(())
}

/// Locale of the current request or job; `en` when none was chosen.
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
pub fn current_locale() -> Locale {
    context::get::<String>(LOCALE_CONTEXT_KEY)
        .and_then(|code| Locale::parse(&code).ok())
        .unwrap_or_else(Locale::fallback)
}

/// Binds `locale` to the current request or job.
pub fn set_current_locale(locale: &Locale) {
    context::add(LOCALE_CONTEXT_KEY, locale.as_str().to_string());
}

/// Keeps the translation memo current before the request renders anything (at most one version read per interval).
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
#[middleware]
pub async fn refresh_translations(request: Request, next: Next) -> laravel::Result<Response> {
    let store = laravel::resolve::<CoreTranslations>().await?;
    if let Err(error) = store.refresh().await {
        // WHY: labels are not a security boundary; serving the previous catalog (or keys) beats failing the page.
        tracing::warn!(%error, "translations not refreshed; serving the previous catalog");
    }
    Ok(next.run(request).await)
}

/// Adds `t(key, **params)` to a MiniJinja environment; the result is plain text, escaped by autoescape.
///
/// AI-DLC: unit compat-foundation · story US-CMP-text-stored-as-typed
pub fn add_template_functions(environment: &mut Environment<'static>, store: Arc<CoreTranslations>) {
    environment.add_function(
        "t",
        move |key: String, kwargs: Kwargs| -> Result<String, minijinja::Error> {
            let mut params = Vec::new();
            for name in kwargs.args() {
                params.push((name.to_string(), kwargs.get::<minijinja::Value>(name)?.to_string()));
            }
            let borrowed: Vec<(&str, &str)> = params
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str()))
                .collect();
            Ok(store.snapshot().translate(&current_locale(), &key, None, &borrowed))
        },
    );
}

/// Default language row of the embedded seed.
#[derive(Debug, Serialize, Deserialize)]
struct LanguageSeed {
    code: String,
    name: String,
    icon: String,
    status: i16,
    rtl: i16,
    sort: i32,
}

/// Default translation row in the shape `jsonb_to_recordset` reads.
#[derive(Debug, Serialize)]
struct TranslationSeed<'a> {
    code: &'a str,
    text: &'a str,
    position: &'a str,
    location: &'a str,
}

/// Rows added by [`seed_languages`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SeedReport {
    /// Languages added (only on an empty language table).
    pub languages: u64,
    /// Translations added (keys missing for their locale).
    pub translations: u64,
}

/// Adds the default languages when none exist and every missing default translation; never changes or
/// deletes an existing row, so translations an admin edited survive every run.
///
/// Errors: invalid embedded seed, database or cache errors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-rows-via-seeder
pub async fn seed_languages() -> laravel::Result<SeedReport> {
    let languages: Vec<LanguageSeed> = serde_json::from_str(DEFAULT_LANGUAGES)?;
    let payload = serde_json::to_string(&languages)?;
    // WHY: the list is inserted only into an empty table, so a language the owner deleted is never re-created.
    let added_languages = db::query!(
        "INSERT INTO gp247_admin_language (name, code, icon, status, rtl, sort)
         SELECT name, code, icon, status, rtl, sort
         FROM jsonb_to_recordset(CAST({payload} AS jsonb))
              AS x(name varchar, code varchar, icon varchar, status smallint, rtl smallint, sort integer)
         WHERE NOT EXISTS (SELECT 1 FROM gp247_admin_language)
         ORDER BY sort"
    )
    .update()
    .await?;

    let mut rows: Vec<(String, String, String, String)> = serde_json::from_str(DEFAULT_TRANSLATIONS)?;
    rows.extend(serde_json::from_str::<Vec<(String, String, String, String)>>(
        ADMIN_SHELL_TRANSLATIONS,
    )?);
    rows.extend(serde_json::from_str::<Vec<(String, String, String, String)>>(
        PLUGIN_MANAGER_TRANSLATIONS,
    )?);
    let mut added_translations = 0;
    for chunk in rows.chunks(SEED_CHUNK) {
        let seeds: Vec<TranslationSeed<'_>> = chunk
            .iter()
            .map(|(code, text, position, location)| TranslationSeed {
                code,
                text,
                position,
                location,
            })
            .collect();
        let payload = serde_json::to_string(&seeds)?;
        added_translations += db::query!(
            "INSERT INTO gp247_languages (code, text, position, location)
             SELECT code, text, position, location
             FROM jsonb_to_recordset(CAST({payload} AS jsonb))
                  AS x(code varchar, text text, position varchar, location varchar)
             ON CONFLICT (code, location) DO NOTHING"
        )
        .update()
        .await?;
    }
    if added_languages + added_translations > 0 {
        laravel::resolve::<CoreTranslations>().await?.invalidate().await?;
    }
    Ok(SeedReport {
        languages: added_languages,
        translations: added_translations,
    })
}

/// Add the default languages (en, vi, ja) and missing translations; existing rows are never changed.
#[command("gp247:seed-languages")]
pub async fn seed_languages_command(
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-languages", format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts missing rows, never updates or deletes,
        // and a fresh production install needs it.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let seeded = seed_languages().await?;
        let data = json!({ "languages": seeded.languages, "translations": seeded.translations });
        Ok(report.success(console, data, |console| {
            console.info(format!(
                "Added {} language(s) and {} translation(s).",
                seeded.languages, seeded.translations
            ));
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn the_embedded_default_set_has_en_vi_ja_with_the_same_keys_in_each() {
        let languages: Vec<LanguageSeed> = serde_json::from_str(DEFAULT_LANGUAGES).unwrap();
        let codes: Vec<&str> = languages.iter().map(|l| l.code.as_str()).collect();
        assert_eq!(codes, ["en", "vi", "ja"]);
        let ja = languages.iter().find(|l| l.code == "ja").unwrap();
        assert_eq!(
            (ja.name.as_str(), ja.status, ja.icon.as_str()),
            ("日本語", 1, "/GP247/Core/language/flag_jp.png")
        );

        let rows: Vec<(String, String, String, String)> = serde_json::from_str(DEFAULT_TRANSLATIONS).unwrap();
        let mut keys: HashMap<&str, HashSet<&str>> = HashMap::new();
        for (code, _, _, location) in &rows {
            assert!(
                keys.entry(location).or_default().insert(code),
                "duplicate {location}:{code}"
            );
        }
        assert_eq!(keys.len(), 3);
        assert_eq!(keys["en"], keys["vi"], "vi must translate every en key");
        assert_eq!(keys["en"], keys["ja"], "ja must translate every en key");
    }
}
