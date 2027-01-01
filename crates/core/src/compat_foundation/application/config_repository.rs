//! Store configuration (`gp247_admin_config`) with secrets encrypted at rest under `GP247_SECRET_KEY` and a
//! per-process memo refreshed through the shared cache version (ADR-compat-foundation-versioned-runtime-cache).
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-config-secret-at-rest
// @aidlc-story US-CMP-secret-decrypt-diagnosable
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache
// @aidlc-adr ADR-compat-foundation-framework-first

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::cache;
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;

use super::cache_version::{CacheStoreVersion, VersionedMemo, config_group, unavailable};
use crate::kernel::{DomainError, StoreId};

/// Cipher of configuration secrets (Laravel's default AES-256-GCM, with its own key, not the session key).
pub(crate) const SECRET_CIPHER: Cipher = Cipher::Aes256Gcm;

/// One configuration row as stored (`gp247_admin_config`); `secret` rows hold ciphertext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigEntry {
    /// Configuration group (`code` column), named in diagnostics.
    pub group: String,
    /// Configuration key.
    pub key: String,
    /// Stored value (ciphertext when `secret`).
    pub value: String,
    /// Whether the value is encrypted at rest.
    pub secret: bool,
}

/// Encrypts with the current secret key and decrypts with the current or the previous one (not the session key).
///
/// AI-DLC: unit compat-foundation · story US-CMP-config-secret-at-rest
#[derive(Clone)]
pub struct FrameworkSecretCipher {
    current: Option<Encrypter>,
    previous: Option<Encrypter>,
}

impl FrameworkSecretCipher {
    /// Builds the cipher from the configured keys; a missing or invalid key is left out (and logged).
    pub fn from_keys(current: Option<&str>, previous: Option<&str>) -> Self {
        Self {
            current: encrypter("GP247_SECRET_KEY", current),
            previous: encrypter("GP247_SECRET_PREVIOUS_KEY", previous),
        }
    }

    /// Whether a usable current key is configured.
    pub fn has_key(&self) -> bool {
        self.current.is_some()
    }

    /// Whether a usable previous key is configured (a rotation is under way).
    pub fn has_previous_key(&self) -> bool {
        self.previous.is_some()
    }

    /// Number of keys tried when decrypting (current, plus previous when configured).
    pub fn key_count(&self) -> usize {
        self.keys().count()
    }

    /// Encrypts a secret for storage with the current key.
    ///
    /// Errors: [`DomainError`] when no key is configured.
    pub fn encrypt(&self, plain: &str) -> Result<String, DomainError> {
        let encrypter = self
            .current
            .as_ref()
            .ok_or_else(|| DomainError::invalid("secret_key", "GP247_SECRET_KEY is not set"))?;
        encrypter
            .encrypt_string(plain)
            .map_err(|_| DomainError::invalid("secret", "cannot encrypt"))
    }

    /// Decrypts a stored secret; returns the text and the position of the key that worked (0 = current).
    ///
    /// Errors: [`DomainError`] when the value was changed or encrypted with an unknown key.
    pub fn decrypt(&self, payload: &str) -> Result<(String, usize), DomainError> {
        self.keys()
            .enumerate()
            .find_map(|(index, encrypter)| encrypter.decrypt_string(payload).ok().map(|plain| (plain, index)))
            .ok_or_else(|| DomainError::invalid("secret", "cannot decrypt"))
    }

    /// Configured keys, current first.
    fn keys(&self) -> impl Iterator<Item = &Encrypter> {
        self.current.iter().chain(self.previous.iter())
    }
}

/// Encrypter for `key`, or `None` (logged) when the key is missing or invalid.
fn encrypter(name: &str, key: Option<&str>) -> Option<Encrypter> {
    let key = key.filter(|k| !k.is_empty())?;
    match Encrypter::new(key, SECRET_CIPHER) {
        Ok(encrypter) => Some(encrypter),
        Err(error) => {
            tracing::error!(%error, "{name} is invalid; generate a new key with `gp247:secret-key`");
            None
        }
    }
}

/// Logs configuration problems for the operator, repeating a per-row warning at most once per `report_ttl`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-secret-decrypt-diagnosable
#[derive(Debug, Clone, Copy)]
pub struct TracingDiagnostics {
    report_ttl: Duration,
}

impl TracingDiagnostics {
    /// Diagnostics repeating the per-row warning at most once per `report_ttl`.
    pub fn new(report_ttl: Duration) -> Self {
        Self { report_ttl }
    }

    /// A secret row could not be decrypted with any configured key; repeats are throttled through the cache.
    pub async fn secret_unreadable(&self, store: &StoreId, entry: &ConfigEntry, keys_tried: usize) {
        let throttle = format!("gp247:decrypt-report:{store}:{}.{}", entry.group, entry.key);
        // WHY: fail-open on purpose — a broken cache must not hide that a secret is unreadable.
        if cache::add(&throttle, true, self.report_ttl).await.unwrap_or(true) {
            tracing::warn!(
                store_id = %store,
                config_group = %entry.group,
                config_key = %entry.key,
                keys_tried,
                "configuration secret cannot be decrypted with any configured key; using an empty value"
            );
        }
    }

    /// `rows` secret rows exist for `store` but no secret key is configured, so they all read as blank.
    pub fn secret_key_missing(&self, store: &StoreId, rows: usize) {
        tracing::error!(store_id = %store, rows, "configuration secrets exist but GP247_SECRET_KEY is not set; they read as empty");
    }
}

impl Default for TracingDiagnostics {
    /// Repeats a per-row warning at most once an hour.
    fn default() -> Self {
        Self::new(Duration::from_secs(3600))
    }
}

/// Decoded configuration of one store.
pub type ConfigValues = Arc<HashMap<String, String>>;

/// Row of `gp247_admin_config` as read for a store.
#[derive(Debug, db::FromRow)]
struct ConfigRow {
    code: Option<String>,
    key: String,
    value: Option<String>,
    security: Option<i32>,
}

/// Reads store configuration, decrypting secrets, with a memo shared by every request of the process.
///
/// AI-DLC: unit compat-foundation · story US-CMP-worker-runtime-refresh
pub struct ConfigRepository {
    cipher: FrameworkSecretCipher,
    diagnostics: TracingDiagnostics,
    interval_ms: u64,
    memos: Mutex<HashMap<StoreId, Arc<VersionedMemo<ConfigValues>>>>,
}

impl ConfigRepository {
    /// Builds the repository; `interval_ms` bounds how stale another process's change can be.
    pub fn new(cipher: FrameworkSecretCipher, diagnostics: TracingDiagnostics, interval_ms: u64) -> Self {
        Self {
            cipher,
            diagnostics,
            interval_ms,
            memos: Mutex::new(HashMap::new()),
        }
    }

    /// Value of `key` for `store`; secrets come back decrypted, unreadable secrets as `""`.
    ///
    /// Errors: when nothing was loaded yet and the version store or the database cannot be read.
    pub async fn get(&self, store: &StoreId, key: &str) -> Result<Option<String>, DomainError> {
        Ok(self.values(store).await?.get(key).cloned())
    }

    /// Every value of `store`, decoded; a failing refresh keeps serving the previous values.
    ///
    /// Errors: when nothing was loaded yet and the version store or the database cannot be read.
    pub async fn values(&self, store: &StoreId) -> Result<ConfigValues, DomainError> {
        self.memo_for(store)
            .get(&config_group(store), || self.load(store))
            .await
    }

    /// Encrypts a secret before it is written.
    ///
    /// Errors: [`DomainError`] when no key is configured.
    pub fn seal(&self, plain: &str) -> Result<String, DomainError> {
        self.cipher.encrypt(plain)
    }

    /// Decrypts a secret read straight from its row, for a caller that must not act on a value from the memo.
    ///
    /// Errors: [`DomainError`] when no configured key opens it.
    pub fn unseal(&self, sealed: &str) -> Result<String, DomainError> {
        self.cipher.decrypt(sealed).map(|(plain, _)| plain)
    }

    /// Tells every process that `store`'s configuration changed; call after the write committed.
    ///
    /// Errors: [`DomainError`] when the shared version cannot be moved.
    pub async fn invalidate(&self, store: &StoreId) -> Result<(), DomainError> {
        CacheStoreVersion.bump(&config_group(store)).await?;
        self.memo_for(store).expire();
        Ok(())
    }

    /// Memo of `store`, created on first use.
    fn memo_for(&self, store: &StoreId) -> Arc<VersionedMemo<ConfigValues>> {
        let mut memos = self.memos.lock().unwrap_or_else(PoisonError::into_inner);
        memos
            .entry(store.clone())
            .or_insert_with(|| Arc::new(VersionedMemo::new(self.interval_ms)))
            .clone()
    }

    /// Reads and decodes every row of `store`, reporting secrets that cannot be read.
    async fn load(&self, store: &StoreId) -> Result<ConfigValues, DomainError> {
        let (values, unreadable) = reveal_all(load_entries(store).await?, &self.cipher);
        if !unreadable.is_empty() && !self.cipher.has_key() {
            self.diagnostics.secret_key_missing(store, unreadable.len());
        } else {
            for entry in &unreadable {
                self.diagnostics
                    .secret_unreadable(store, entry, self.cipher.key_count())
                    .await;
            }
        }
        Ok(Arc::new(values))
    }
}

/// Every configuration row of `store`.
///
/// Errors: [`DomainError`] when the rows cannot be read (the cause is logged).
async fn load_entries(store: &StoreId) -> Result<Vec<ConfigEntry>, DomainError> {
    let store_id = store.as_str();
    let rows: Vec<ConfigRow> =
        db::query!("SELECT code, key, value, security FROM gp247_admin_config WHERE store_id = {store_id}")
            .select_as()
            .await
            .map_err(|e| unavailable("configuration", &e))?;
    Ok(rows
        .into_iter()
        .map(|r| ConfigEntry {
            group: r.code.unwrap_or_default(),
            key: r.key,
            value: r.value.unwrap_or_default(),
            secret: r.security.unwrap_or(0) != 0,
        })
        .collect())
}

/// Decodes `entries` into values by key; secrets that cannot be decrypted become `""` and are returned too.
fn reveal_all(
    entries: Vec<ConfigEntry>,
    cipher: &FrameworkSecretCipher,
) -> (HashMap<String, String>, Vec<ConfigEntry>) {
    let mut values = HashMap::with_capacity(entries.len());
    let mut unreadable = Vec::new();
    for entry in entries {
        // WHY: fail-safe — a broken secret must not take the page down; the operator is told which row.
        let value = reveal(&entry, cipher).unwrap_or_else(|| {
            unreadable.push(entry.clone());
            String::new()
        });
        values.insert(entry.key, value);
    }
    (values, unreadable)
}

/// Plain value of `entry`, or `None` when it is a secret no configured key decrypts.
fn reveal(entry: &ConfigEntry, cipher: &FrameworkSecretCipher) -> Option<String> {
    if !entry.secret || entry.value.is_empty() {
        return Some(entry.value.clone());
    }
    cipher.decrypt(&entry.value).ok().map(|(plain, _)| plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> String {
        Encrypter::generate_key(SECRET_CIPHER)
    }

    fn entry(key: &str, value: &str, secret: bool) -> ConfigEntry {
        ConfigEntry {
            group: "mail".into(),
            key: key.into(),
            value: value.into(),
            secret,
        }
    }

    #[test]
    fn decryption_tries_the_current_key_then_the_previous_one() {
        let (old, new) = (key(), key());
        let both = FrameworkSecretCipher::from_keys(Some(&new), Some(&old));
        let sealed_old = FrameworkSecretCipher::from_keys(Some(&old), None).encrypt("a").unwrap();
        let sealed_new = both.encrypt("b").unwrap();
        assert_eq!(both.decrypt(&sealed_new).unwrap(), ("b".to_string(), 0));
        assert_eq!(both.decrypt(&sealed_old).unwrap(), ("a".to_string(), 1));
        assert_eq!(both.key_count(), 2);
        assert!(both.decrypt("not a payload").is_err());
    }

    #[test]
    fn a_missing_or_invalid_key_leaves_the_cipher_without_it() {
        let none = FrameworkSecretCipher::from_keys(None, Some(""));
        assert!(!none.has_key() && !none.has_previous_key());
        assert_eq!(none.key_count(), 0);
        assert!(none.encrypt("x").is_err());
        assert!(none.decrypt("x").is_err());
        let invalid = FrameworkSecretCipher::from_keys(Some("base64:not-a-key"), Some("short"));
        assert!(!invalid.has_key() && !invalid.has_previous_key());
    }

    #[test]
    fn secrets_from_the_current_or_previous_key_are_revealed_and_unreadable_ones_are_blank_and_listed() {
        let (old, new, stranger) = (key(), key(), key());
        let cipher = FrameworkSecretCipher::from_keys(Some(&new), Some(&old));
        let seal = |k: &str, plain: &str| FrameworkSecretCipher::from_keys(Some(k), None).encrypt(plain).unwrap();
        let (values, unreadable) = reveal_all(
            vec![
                entry("host", "smtp.test", false),
                entry("password", &seal(&new, "p@ss"), true),
                entry("token", &seal(&old, "tok"), true),
                entry("api_key", &seal(&stranger, "lost"), true),
                entry("unset", "", true),
            ],
            &cipher,
        );
        let get = |k: &str| values.get(k).map(String::as_str);
        assert_eq!(
            (get("host"), get("password"), get("token"), get("api_key"), get("unset")),
            (Some("smtp.test"), Some("p@ss"), Some("tok"), Some(""), Some(""))
        );
        assert_eq!(unreadable, vec![entry("api_key", &unreadable[0].value, true)]);
    }

    #[test]
    fn without_a_key_every_stored_secret_is_unreadable() {
        let sealed = FrameworkSecretCipher::from_keys(Some(&key()), None)
            .encrypt("x")
            .unwrap();
        let (values, unreadable) = reveal_all(
            vec![entry("a", &sealed, true), entry("b", "plain", false)],
            &FrameworkSecretCipher::from_keys(None, None),
        );
        assert_eq!(values.get("a").map(String::as_str), Some(""));
        assert_eq!(values.get("b").map(String::as_str), Some("plain"));
        assert_eq!(unreadable.len(), 1);
    }

    #[test]
    fn log_diagnostics_never_need_the_application() {
        TracingDiagnostics::default().secret_key_missing(&StoreId::root(), 2);
    }
}
