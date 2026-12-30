//! Wiring of the configuration repository from `CoreConfig`, secret-key rotation and the key commands.
//! The repository, cipher, version store and diagnostics live in the application layer and are re-exported
//! here under their established paths.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-config-secret-at-rest
// @aidlc-story US-CMP-secret-decrypt-diagnosable
// @aidlc-story US-CMP-worker-runtime-refresh
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-system-cli-command-output-envelope

use std::collections::BTreeSet;
use std::time::Duration;

use laravel::console::{Console, command};
use laravel::crypt::Encrypter;
use laravel::db;
use serde_json::{Value, json};

use super::provider::CoreConfig;
pub use crate::compat_foundation::application::cache_version::CacheStoreVersion;
use crate::compat_foundation::application::cache_version::config_group;
use crate::compat_foundation::application::config_repository::SECRET_CIPHER;
pub use crate::compat_foundation::application::config_repository::{
    ConfigRepository, FrameworkSecretCipher, TracingDiagnostics,
};
use crate::kernel::StoreId;
use crate::system_cli::{CommandReport, ErrorCode, OutputFormat, Precondition, run_reported};

/// Configuration repository registered as a singleton by the core provider.
pub type CoreConfigRepository = ConfigRepository;

/// Diagnostics configured from the core configuration.
pub fn diagnostics(config: &CoreConfig) -> TracingDiagnostics {
    TracingDiagnostics::new(Duration::from_secs(config.decrypt_report_ttl_secs))
}

/// Cipher configured from the core configuration.
pub fn cipher(config: &CoreConfig) -> FrameworkSecretCipher {
    FrameworkSecretCipher::from_keys(config.secret_key.as_deref(), config.secret_previous_key.as_deref())
}

/// Builds the production repository from the core configuration.
pub fn repository(config: &CoreConfig) -> CoreConfigRepository {
    ConfigRepository::new(cipher(config), diagnostics(config), config.config_check_interval_ms)
}

/// Encrypted configuration row.
#[derive(Debug, db::FromRow)]
struct SecretRow {
    id: i32,
    store_id: String,
    code: Option<String>,
    key: String,
    value: String,
}

/// Outcome of re-encrypting the secrets.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RotationReport {
    /// Rows readable only with the previous key: re-encrypted when executing, else to be re-encrypted.
    pub rotated: usize,
    /// Rows already readable with the current key.
    pub current: usize,
    /// Rows changed by someone else between the read and the write (left as they are now).
    pub skipped: usize,
    /// Rows readable with neither key (left untouched), as `store:group.key`.
    pub unreadable: Vec<String>,
}

/// Re-encrypts under the current key every secret only the previous key can read; writes only when `execute`.
///
/// Errors: database or cache errors.
pub async fn rotate_secrets(cipher: &FrameworkSecretCipher, execute: bool) -> laravel::Result<RotationReport> {
    let rows: Vec<SecretRow> = db::query!(
        "SELECT id, store_id, code, key, value FROM gp247_admin_config WHERE security <> 0 AND value IS NOT NULL AND value <> '' ORDER BY id"
    )
    .select_as()
    .await?;
    let mut report = RotationReport::default();
    let mut stores = BTreeSet::new();
    for row in rows {
        let plain = match cipher.decrypt(&row.value) {
            Ok((_, 0)) => {
                report.current += 1;
                continue;
            }
            Ok((plain, _)) => plain,
            Err(_) => {
                let group = row.code.as_deref().unwrap_or_default();
                report.unreadable.push(format!("{}:{group}.{}", row.store_id, row.key));
                continue;
            }
        };
        if !execute {
            report.rotated += 1;
            continue;
        }
        let sealed = cipher.encrypt(&plain)?;
        let (id, old) = (row.id, row.value);
        // WHY: the `value = old` guard skips a row an admin changed between the read and this write.
        let changed = db::query!("UPDATE gp247_admin_config SET value = {sealed} WHERE id = {id} AND value = {old}")
            .update()
            .await?;
        if changed == 0 {
            report.skipped += 1;
        } else {
            report.rotated += 1;
            stores.insert(row.store_id);
        }
    }
    for store in stores.iter().filter_map(|s| StoreId::parse(s).ok()) {
        CacheStoreVersion.bump(&config_group(&store)).await?;
    }
    Ok(report)
}

/// `gp247:secret-rotate` cannot run: one of the two keys is missing or invalid.
///
/// AI-DLC: unit system-cli · story US-CLI-005
pub const KEYS_MISSING: ErrorCode = ErrorCode::new("keys_missing");
/// Some secrets are readable with neither key (left unchanged).
///
/// AI-DLC: unit system-cli · story US-CLI-005
pub const UNREADABLE_SECRETS: ErrorCode = ErrorCode::new("unreadable_secrets");

/// Print a new random key for GP247_SECRET_KEY (nothing is written).
#[command("gp247:secret-key")]
pub async fn secret_key(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let key = Encrypter::generate_key(SECRET_CIPHER);
    let mut report = CommandReport::new("gp247:secret-key", format);
    Ok(report.success(console, json!({ "key": &key }), |console| console.line(&key)))
}

/// Re-encrypt configuration secrets from GP247_SECRET_PREVIOUS_KEY to GP247_SECRET_KEY (dry run unless --execute).
#[command("gp247:secret-rotate")]
pub async fn secret_rotate(
    /// Write the re-encrypted values; without it the command only reports what it would do.
    #[arg(long)]
    execute: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:secret-rotate", format);
    run_reported(console, &mut report, async |console, report| {
        let cipher = cipher(laravel::config().section::<CoreConfig>());
        if !cipher.has_key() || !cipher.has_previous_key() {
            return Ok(report.failure(
                console,
                KEYS_MISSING,
                "Set both GP247_SECRET_KEY (new) and GP247_SECRET_PREVIOUS_KEY (old) to valid keys.",
                Value::Null,
            ));
        }
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let rotation = rotate_secrets(&cipher, execute).await?;
        let verb = if execute { "Re-encrypted" } else { "Would re-encrypt" };
        console.info(format!(
            "{verb} {} secret(s); {} already use the current key.",
            rotation.rotated, rotation.current
        ));
        if rotation.skipped > 0 {
            report.warn(
                console,
                format!(
                    "Skipped {} secret(s) changed while rotating; run the command again.",
                    rotation.skipped
                ),
            );
        }
        let data = json!({
            "executed": execute,
            "rotated": rotation.rotated,
            "current": rotation.current,
            "skipped": rotation.skipped,
            "unreadable": rotation.unreadable,
        });
        if rotation.unreadable.is_empty() {
            return Ok(report.success(console, data, |_| {}));
        }
        if !report.is_json() {
            for row in &rotation.unreadable {
                console.error(format!("Unreadable with both keys (left unchanged): {row}"));
            }
        }
        let message = format!(
            "{} secret(s) are readable with neither key and were left unchanged.",
            rotation.unreadable.len()
        );
        Ok(report.failure(console, UNREADABLE_SECRETS, &message, data))
    })
    .await
}
