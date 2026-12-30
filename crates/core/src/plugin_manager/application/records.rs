//! Storage of the extension state: one row per extension in `gp247_admin_extension`, the PHP rows of
//! `gp247_admin_config` (installed / enabled flag per store, `<Key>_installed_version`) and the action log.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use laravel::db::{self, col, values};
use serde::Serialize;

use crate::compat_foundation::application::cache_version::{CacheStoreVersion, config_group};
use crate::compat_foundation::infrastructure::translations::CoreTranslations;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::key_ownership::{self, ConfigRow};
use crate::plugin_manager::domain::permissions::PermissionSet;
use crate::plugin_manager::domain::presence::RecordView;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// Extension records.
pub const EXTENSION_TABLE: &str = "gp247_admin_extension";
/// Action log.
pub const LOG_TABLE: &str = "gp247_admin_extension_log";
/// Shared configuration table (PHP rows).
pub const CONFIG_TABLE: &str = "gp247_admin_config";
/// `code` of the `<Key>_installed_version` rows.
pub const VERSION_CODE: &str = "extension_version";
/// Group whose cache version moves whenever an extension changes.
pub const EXTENSIONS_CACHE_GROUP: &str = "extensions";

/// Columns read for a record.
const RECORD_COLUMNS: [&str; 15] = [
    "group",
    "key",
    "tier",
    "active_version",
    "pending_version",
    "checksum",
    "pending_checksum",
    "key_id",
    "pending_key_id",
    "permissions",
    "permissions_hash",
    "pending_permissions",
    "pending_permissions_hash",
    "approved_by",
    "approved_at",
];

/// One row of `gp247_admin_extension`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct ExtensionRecord {
    /// `Plugins` / `Templates`.
    pub group: String,
    /// Extension key.
    pub key: String,
    /// Tier name.
    pub tier: String,
    /// Version served.
    pub active_version: Option<String>,
    /// Checked version waiting for approval.
    pub pending_version: Option<String>,
    /// SHA-256 of `checksums.json` of the active version.
    pub checksum: Option<String>,
    /// Same for the pending version.
    pub pending_checksum: Option<String>,
    /// Signing key of the active version.
    pub key_id: Option<String>,
    /// Signing key of the pending version.
    pub pending_key_id: Option<String>,
    /// Approved permissions (canonical JSON).
    pub permissions: Option<String>,
    /// Hash of the approved permissions.
    pub permissions_hash: Option<String>,
    /// Permissions of the pending version.
    pub pending_permissions: Option<String>,
    /// Hash of the pending permissions.
    pub pending_permissions_hash: Option<String>,
    /// Administrator who approved.
    pub approved_by: Option<String>,
    /// When it was approved.
    pub approved_at: Option<laravel::time::Timestamp>,
}

impl ExtensionRecord {
    /// Group of the record.
    pub fn group(&self) -> Option<ExtensionGroup> {
        ExtensionGroup::parse(&self.group)
    }

    /// Tier of the record.
    pub fn tier(&self) -> Option<Tier> {
        Tier::parse(&self.tier)
    }

    /// Active version.
    pub fn active(&self) -> Option<Version> {
        self.active_version.as_deref().and_then(Version::parse)
    }

    /// Pending version.
    pub fn pending(&self) -> Option<Version> {
        self.pending_version.as_deref().and_then(Version::parse)
    }

    /// Versions as the presence rules see them.
    pub fn view(&self) -> RecordView {
        RecordView {
            active: self.active(),
            pending: self.pending(),
        }
    }

    /// Approved permissions (empty when unreadable).
    pub fn approved_permissions(&self) -> PermissionSet {
        self.permissions
            .as_deref()
            .and_then(PermissionSet::from_canonical)
            .unwrap_or_default()
    }

    /// Permissions waiting for approval.
    pub fn pending_permissions(&self) -> Option<PermissionSet> {
        self.pending_permissions
            .as_deref()
            .and_then(PermissionSet::from_canonical)
    }
}

/// Every extension record.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn all_records() -> laravel::Result<Vec<ExtensionRecord>> {
    db::table(EXTENSION_TABLE)
        .select(RECORD_COLUMNS)
        .order_by(col("key").asc())
        .get::<ExtensionRecord>()
        .await
}

/// The record of `(group, key)`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn find_record(group: ExtensionGroup, key: &str) -> laravel::Result<Option<ExtensionRecord>> {
    db::table(EXTENSION_TABLE)
        .select(RECORD_COLUMNS)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .first::<ExtensionRecord>()
        .await
}

/// A pending version to record.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingVersion {
    /// Group.
    pub group: ExtensionGroup,
    /// Key.
    pub key: String,
    /// Tier.
    pub tier: Tier,
    /// Version.
    pub version: Version,
    /// SHA-256 of its `checksums.json`.
    pub checksum: String,
    /// Signing key.
    pub key_id: String,
    /// Declared permissions.
    pub permissions: PermissionSet,
    /// Their hash.
    pub permissions_hash: String,
}

/// Records `pending` as the version waiting for approval (creating the record when missing).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn save_pending(pending: &PendingVersion) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(EXTENSION_TABLE)
        .upsert(
            [values! {
                group: pending.group.as_str(),
                key: pending.key.as_str(),
                tier: pending.tier.as_str(),
                pending_version: pending.version.as_str(),
                pending_checksum: pending.checksum.as_str(),
                pending_key_id: pending.key_id.as_str(),
                pending_permissions: pending.permissions.canonical(),
                pending_permissions_hash: pending.permissions_hash.as_str(),
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            ["group", "key"],
            [
                "tier",
                "pending_version",
                "pending_checksum",
                "pending_key_id",
                "pending_permissions",
                "pending_permissions_hash",
                "updated_at",
            ],
        )
        .await?;
    Ok(())
}

/// Makes the pending version of `(group, key)` the active one (call inside a transaction).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn promote_pending(record: &ExtensionRecord, approved_by: Option<&str>) -> laravel::Result<()> {
    db::table(EXTENSION_TABLE)
        .filter(col("group").eq(record.group.as_str()))
        .filter(col("key").eq(record.key.as_str()))
        .update(values! {
            active_version: record.pending_version.as_deref(),
            checksum: record.pending_checksum.as_deref(),
            key_id: record.pending_key_id.as_deref(),
            permissions: record.pending_permissions.as_deref(),
            permissions_hash: record.pending_permissions_hash.as_deref(),
            pending_version: None::<&str>,
            pending_checksum: None::<&str>,
            pending_key_id: None::<&str>,
            pending_permissions: None::<&str>,
            pending_permissions_hash: None::<&str>,
            approved_by: approved_by,
            approved_at: laravel::now(),
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Points `(group, key)` at `version` with its checksum and signing key (rollback; permissions stay the approved
/// ones).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn set_active(
    group: ExtensionGroup,
    key: &str,
    version: &Version,
    checksum: &str,
    key_id: &str,
) -> laravel::Result<()> {
    db::table(EXTENSION_TABLE)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .update(values! {
            active_version: version.as_str(),
            checksum: checksum,
            key_id: key_id,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Drops the pending version of `(group, key)`; deletes the record when nothing is active.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn clear_pending(group: ExtensionGroup, key: &str) -> laravel::Result<()> {
    db::table(EXTENSION_TABLE)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .filter(col("active_version").is_null())
        .delete()
        .await?;
    db::table(EXTENSION_TABLE)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .update(values! {
            pending_version: None::<&str>,
            pending_checksum: None::<&str>,
            pending_key_id: None::<&str>,
            pending_permissions: None::<&str>,
            pending_permissions_hash: None::<&str>,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Deletes everything the core manages for `(group, key)`: the record, the flag of every store and
/// `<Key>_installed_version`. `<Key>_<param>` settings and the log stay (call inside a transaction).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn delete_managed(group: ExtensionGroup, key: &str) -> laravel::Result<Vec<String>> {
    let stores: Vec<String> = db::table(CONFIG_TABLE)
        .select(["store_id"])
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .get::<(String,)>()
        .await?
        .into_iter()
        .map(|(s,)| s)
        .collect();
    db::table(CONFIG_TABLE)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .delete()
        .await?;
    db::table(CONFIG_TABLE)
        .filter(col("code").eq(VERSION_CODE))
        .filter(col("key").eq(installed_version_key(key)))
        .delete()
        .await?;
    db::table(EXTENSION_TABLE)
        .filter(col("group").eq(group.as_str()))
        .filter(col("key").eq(key))
        .delete()
        .await?;
    Ok(stores)
}

/// `<Key>_installed_version`.
pub fn installed_version_key(key: &str) -> String {
    key_ownership::installed_version_key(key)
}

/// Existing configuration rows among `keys`, in any store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn config_rows(keys: &[String]) -> laravel::Result<Vec<ConfigRow>> {
    let rows = db::table(CONFIG_TABLE)
        .select(["key", "group", "code"])
        .filter(col("key").is_in(keys.iter().map(String::as_str)))
        .get::<(String, Option<String>, Option<String>)>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(key, group, code)| ConfigRow {
            key,
            group: group.unwrap_or_default(),
            code: code.unwrap_or_default(),
        })
        .collect())
}

/// Writes the flag row of `(group, key)` for `store` (`1` enabled, `0` disabled) keeping PHP's columns.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn set_flag(
    group: ExtensionGroup,
    code: &str,
    key: &str,
    store: &StoreId,
    enabled: bool,
) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: group.as_str(),
                code: code,
                key: key,
                value: if enabled { "1" } else { "0" },
                security: 0_i32,
                store_id: store.as_str(),
                sort: 0_i32,
                detail: "",
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            ["key", "store_id"],
            ["group", "code", "value", "updated_at"],
        )
        .await?;
    Ok(())
}

/// Writes `<Key>_installed_version` (GLOBAL) = `version`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
pub async fn set_installed_version(key: &str, version: &Version) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: "",
                code: VERSION_CODE,
                key: installed_version_key(key),
                value: version.as_str(),
                security: 0_i32,
                store_id: StoreId::GLOBAL,
                sort: 0_i32,
                detail: "",
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            ["key", "store_id"],
            ["value", "updated_at"],
        )
        .await?;
    Ok(())
}

/// Flag rows of every extension: `(group, key, store, enabled)`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn all_flags() -> laravel::Result<Vec<(String, String, String, bool)>> {
    let rows = db::table(CONFIG_TABLE)
        .select(["group", "key", "store_id", "value"])
        .filter(col("group").is_in([ExtensionGroup::Plugins.as_str(), ExtensionGroup::Templates.as_str()]))
        .get::<(Option<String>, String, String, Option<String>)>()
        .await?;
    Ok(rows
        .into_iter()
        .map(|(group, key, store, value)| (group.unwrap_or_default(), key, store, value.as_deref() == Some("1")))
        .collect())
}

/// `<Key>_installed_version` of `key`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-update-data-converge
pub async fn installed_version(key: &str) -> laravel::Result<Option<String>> {
    let row = db::table(CONFIG_TABLE)
        .select(["value"])
        .filter(col("key").eq(installed_version_key(key)))
        .filter(col("store_id").eq(StoreId::GLOBAL))
        .first::<(Option<String>,)>()
        .await?;
    Ok(row.and_then(|(v,)| v))
}

/// Announces that extensions changed: the `extensions` group, the translations (plugins bring texts of their own) and the
/// configuration of `stores`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn announce_change(stores: &[StoreId]) {
    if let Err(error) = CacheStoreVersion.bump(EXTENSIONS_CACHE_GROUP).await {
        tracing::warn!(%error, "could not announce an extension change; other processes catch up later");
    }
    match laravel::resolve::<CoreTranslations>().await {
        Ok(translations) => {
            if let Err(error) = translations.invalidate().await {
                tracing::warn!(%error, "could not announce the texts of an extension change");
            }
        }
        Err(error) => tracing::warn!(%error, "no translations to refresh after an extension change"),
    }
    for store in stores {
        if let Err(error) = CacheStoreVersion.bump(&config_group(store)).await {
            tracing::warn!(%error, "could not announce a configuration change");
        }
    }
}

/// Who acts and from where.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// Administrator id, `None` from the command line.
    pub admin_id: Option<String>,
    /// `admin` or `cli`.
    pub source: ActorSource,
}

impl Actor {
    /// The command line.
    pub fn cli() -> Self {
        Self {
            admin_id: None,
            source: ActorSource::Cli,
        }
    }

    /// An administrator in the admin screens.
    pub fn admin(id: impl Into<String>) -> Self {
        Self {
            admin_id: Some(id.into()),
            source: ActorSource::Admin,
        }
    }
}

/// Origin of an action.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorSource {
    /// Admin screens.
    Admin,
    /// Command line.
    Cli,
}

impl ActorSource {
    /// Stored name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Cli => "cli",
        }
    }
}

/// One log entry.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry<'a> {
    /// Action name (`staged`, `approved`, `rejected`, …).
    pub action: &'a str,
    /// Group name (may be empty when the package was refused before its manifest was read).
    pub group: &'a str,
    /// Key (may be empty, as above).
    pub key: &'a str,
    /// Version concerned.
    pub version: Option<&'a str>,
    /// Store concerned.
    pub store: Option<&'a StoreId>,
    /// `ok`, `rejected` or `failed`.
    pub outcome: &'a str,
    /// Problem code.
    pub code: Option<&'a str>,
    /// JSON detail (relative paths only, no secrets).
    pub detail: Option<String>,
}

/// Appends `entry` to the log; a failure is reported, never returned (the log must not block the action).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn write_log(actor: &Actor, entry: LogEntry<'_>) {
    // WHY a transaction: on its own, the insert is sent again when the connection is lost, and the action would read as
    // done twice. Inside the caller's transaction it is a savepoint, so a failed entry does not undo the action.
    let result = db::transaction(async |_| {
        db::table(LOG_TABLE)
            .insert(values! {
                action: entry.action,
                group: entry.group,
                key: entry.key,
                version: entry.version,
                store_id: entry.store.map(StoreId::as_str),
                outcome: entry.outcome,
                code: entry.code,
                detail: entry.detail.as_deref(),
                admin_id: actor.admin_id.as_deref(),
                source: actor.source.as_str(),
                created_at: laravel::now(),
            })
            .await
    })
    .await;
    if let Err(error) = result {
        tracing::error!(%error, action = entry.action, key = entry.key, "could not write the extension log");
    }
}
