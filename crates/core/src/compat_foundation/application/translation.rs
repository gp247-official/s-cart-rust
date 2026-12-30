//! Translations stored in the database (ADR-compat-foundation-db-backed-translation) and those the running plugins
//! bring: every locale is held in a
//! per-process memo refreshed through the shared cache version, so rendering a label never queries the database.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-language-fallback-en
// @aidlc-story US-CMP-japanese-default-locale
// @aidlc-adr ADR-compat-foundation-db-backed-translation
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use laravel::db;

use super::cache_version::{CacheStoreVersion, VersionedMemo};
use crate::kernel::{DomainError, Locale};
use crate::plugin_manager::application::texts::plugin_texts;

/// Cache group whose version moves whenever a translation row changes.
pub const LANG_GROUP: &str = "lang";

/// One stored translation (`gp247_languages`: `location`, `code`, `text`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationEntry {
    /// Locale code (`location`).
    pub locale: String,
    /// Translation key (`code`).
    pub key: String,
    /// Text exactly as stored; escaping happens when it is rendered.
    pub text: String,
}

/// Row of `gp247_languages`.
#[derive(Debug, db::FromRow)]
struct TranslationRow {
    location: String,
    code: String,
    text: Option<String>,
}

/// Translations of every locale, keyed by locale then key.
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Catalog {
    texts: HashMap<String, HashMap<String, String>>,
}

impl Catalog {
    /// Builds a catalog from stored rows; locale codes are [normalized](Locale::normalize) like requested ones.
    pub fn from_entries(entries: impl IntoIterator<Item = TranslationEntry>) -> Self {
        let mut texts: HashMap<String, HashMap<String, String>> = HashMap::new();
        for entry in entries {
            texts
                .entry(Locale::normalize(&entry.locale))
                .or_default()
                .insert(entry.key, entry.text);
        }
        Self { texts }
    }

    /// Number of rows across every locale.
    pub fn len(&self) -> usize {
        self.texts.values().map(HashMap::len).sum()
    }

    /// True when no translation is loaded.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Stored text of `key` in `locale` (a normalized code); an empty text counts as missing.
    pub fn text(&self, locale: &str, key: &str) -> Option<&str> {
        self.texts
            .get(locale)?
            .get(key)
            .map(String::as_str)
            .filter(|text| !text.is_empty())
    }

    /// Every key starting with one of `prefixes`, with its text in `locale`, else in `en` — the dictionary a
    /// client screen needs, with placeholders left for the client to fill.
    ///
    /// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
    pub fn dictionary(&self, locale: &Locale, prefixes: &[&str]) -> BTreeMap<String, String> {
        let wanted = |key: &str| prefixes.iter().any(|prefix| key.starts_with(prefix));
        let mut dictionary = BTreeMap::new();
        for code in [Locale::FALLBACK, locale.as_str()] {
            let Some(texts) = self.texts.get(code) else { continue };
            for (key, text) in texts {
                if !text.is_empty() && wanted(key) {
                    dictionary.insert(key.clone(), text.clone());
                }
            }
        }
        dictionary
    }

    /// Text of `key` in `locale`, else in `en`, else `default`, else the key itself; `:name` placeholders are
    /// replaced as in S-Cart PHP (`:name`, `:Name`, `:NAME`).
    ///
    /// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
    pub fn translate(&self, locale: &Locale, key: &str, default: Option<&str>, params: &[(&str, &str)]) -> String {
        let found = self
            .text(locale.as_str(), key)
            .or_else(|| self.text(Locale::FALLBACK, key));
        match found.or(default) {
            Some(text) => replace_placeholders(text, params),
            None => key.to_string(),
        }
    }
}

/// Uppercases the first character (Laravel `Str::ucfirst`).
fn ucfirst(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Replaces `:name` placeholders in one pass, longest placeholder first, never inside a replaced value
/// (PHP `strtr` semantics used by Laravel's translator).
pub fn replace_placeholders(text: &str, params: &[(&str, &str)]) -> String {
    if params.is_empty() || !text.contains(':') {
        return text.to_string();
    }
    let mut pairs: Vec<(String, String)> = params
        .iter()
        .flat_map(|(name, value)| {
            [
                (format!(":{name}"), (*value).to_string()),
                (format!(":{}", ucfirst(name)), ucfirst(value)),
                (format!(":{}", name.to_uppercase()), value.to_uppercase()),
            ]
        })
        .collect();
    pairs.sort_by_key(|pair| std::cmp::Reverse(pair.0.len()));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(':') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        match pairs.iter().find(|(pattern, _)| tail.starts_with(pattern.as_str())) {
            Some((pattern, value)) => {
                out.push_str(value);
                rest = &tail[pattern.len()..];
            }
            None => {
                out.push(':');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Process-wide translations: a memoized [`Catalog`] reloaded when the `lang` version moved.
///
/// AI-DLC: unit compat-foundation · story US-CMP-language-fallback-en
pub struct TranslationStore {
    memo: VersionedMemo<Arc<Catalog>>,
}

impl TranslationStore {
    /// Builds the store; `interval_ms` bounds how stale an edit made by another process can be.
    pub fn new(interval_ms: u64) -> Self {
        Self {
            memo: VersionedMemo::new(interval_ms),
        }
    }

    /// Makes sure the memo is current: re-reads the version at most every interval, reloads when it moved.
    ///
    /// Errors: only before the first successful load; afterwards a failing refresh keeps the previous catalog.
    pub async fn refresh(&self) -> Result<Arc<Catalog>, DomainError> {
        self.memo
            .get(LANG_GROUP, || async {
                // WHY this order: a stored row replaces the text a plugin brings, so what the owner changed stays.
                let mut entries = plugin_texts().await?;
                entries.extend(load_all().await?);
                Ok(Arc::new(Catalog::from_entries(entries)))
            })
            .await
    }

    /// Catalog loaded by the last [`refresh`](Self::refresh); empty before the first one. Never waits.
    pub fn snapshot(&self) -> Arc<Catalog> {
        self.memo.snapshot().unwrap_or_default()
    }

    /// Catalog loaded by the last [`refresh`](Self::refresh) with the version it was loaded at; an empty
    /// catalog at version `0` before the first one. Never waits.
    pub fn versioned_snapshot(&self) -> (Arc<Catalog>, u64) {
        self.memo.versioned_snapshot().unwrap_or_default()
    }

    /// Tells every process that translations changed; call after the write committed.
    ///
    /// Errors: when the version store cannot be written.
    pub async fn invalidate(&self) -> Result<(), DomainError> {
        CacheStoreVersion.bump(LANG_GROUP).await?;
        self.memo.expire();
        Ok(())
    }
}

/// Every stored translation of every locale.
///
/// Errors: [`DomainError`] when the rows cannot be read (the cause is logged).
async fn load_all() -> Result<Vec<TranslationEntry>, DomainError> {
    let rows: Vec<TranslationRow> = db::query!("SELECT location, code, text FROM gp247_languages")
        .select_as()
        .await
        .map_err(|error| {
            tracing::error!(%error, "cannot read translations");
            DomainError::Conflict("translations unavailable".into())
        })?;
    Ok(rows
        .into_iter()
        .map(|row| TranslationEntry {
            locale: row.location,
            key: row.code,
            text: row.text.unwrap_or_default(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(locale: &str, key: &str, text: &str) -> TranslationEntry {
        TranslationEntry {
            locale: locale.into(),
            key: key.into(),
            text: text.into(),
        }
    }

    fn catalog() -> Catalog {
        Catalog::from_entries([
            entry("en", "cart.add", "Add :item to cart"),
            entry("en", "cart.empty", "Your cart is empty"),
            entry("en", "front.only_en", "Hello :name"),
            entry("ja", "cart.add", ":itemをカートに追加"),
            entry("ja", "cart.empty", ""),
        ])
    }

    fn ja() -> Locale {
        Locale::parse("ja").unwrap()
    }

    #[test]
    fn a_dictionary_keeps_the_wanted_prefixes_with_english_filling_the_gaps() {
        let dictionary = catalog().dictionary(&ja(), &["cart."]);
        assert_eq!(
            dictionary.get("cart.add").map(String::as_str),
            Some(":itemをカートに追加")
        );
        assert_eq!(
            dictionary.get("cart.empty").map(String::as_str),
            Some("Your cart is empty")
        );
        assert!(!dictionary.contains_key("front.only_en"));
    }

    #[test]
    fn the_requested_locale_wins_and_a_missing_or_empty_text_falls_back_to_english() {
        let catalog = catalog();
        assert_eq!(
            catalog.translate(&ja(), "cart.add", None, &[("item", "本")]),
            "本をカートに追加"
        );
        assert_eq!(catalog.translate(&ja(), "cart.empty", None, &[]), "Your cart is empty");
        assert_eq!(
            catalog.translate(&ja(), "front.only_en", None, &[("name", "Ana")]),
            "Hello Ana"
        );
    }

    #[test]
    fn a_key_missing_everywhere_returns_the_default_or_the_key() {
        let catalog = catalog();
        assert_eq!(
            catalog.translate(&ja(), "front.nowhere", Some("Hi :name"), &[("name", "Bo")]),
            "Hi Bo"
        );
        assert_eq!(catalog.translate(&ja(), "front.nowhere", None, &[]), "front.nowhere");
        assert_eq!(catalog.len(), 5);
        assert!(Catalog::default().is_empty());
    }

    #[test]
    fn placeholders_follow_php_case_variants_and_longest_name_first() {
        let params = [("name", "ana"), ("name_full", "ana lee")];
        assert_eq!(
            replace_placeholders(":name_full / :Name / :NAME / :name", &params),
            "ana lee / Ana / ANA / ana"
        );
        assert_eq!(
            replace_placeholders("time 10:30 :missing", &params),
            "time 10:30 :missing"
        );
        assert_eq!(
            replace_placeholders(":a", &[("a", ":b"), ("b", "x")]),
            ":b",
            "never replaces inside a value"
        );
        assert_eq!(replace_placeholders("no params", &[]), "no params");
    }

    #[test]
    fn stored_locale_codes_match_requested_ones_whatever_their_case_or_separator() {
        let catalog = Catalog::from_entries([
            entry("pt_BR", "cart.empty", "Vazio"),
            entry("ZH-CN", "cart.empty", "空"),
        ]);
        let pt = Locale::parse("pt-br").unwrap();
        assert_eq!(catalog.translate(&pt, "cart.empty", None, &[]), "Vazio");
        assert_eq!(
            catalog.translate(&Locale::parse("zh_cn").unwrap(), "cart.empty", None, &[]),
            "空"
        );
    }
}
