//! Storage of external service plugins (P2): one row per service in `gp247_admin_extension_service` next to its
//! `gp247_admin_extension` record, and the shared key as a secret row of `gp247_admin_config` (encrypted with
//! `GP247_SECRET_KEY`, re-encrypted by `gp247:secret-rotate` with the other configuration secrets).
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-extension-state-storage

use laravel::db::{self, col, values};
use laravel::time::Timestamp;

use super::records::CONFIG_TABLE;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::domain::circuit::Circuit;
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// Table of the service rows.
pub const SERVICE_TABLE: &str = "gp247_admin_extension_service";
/// `code` of the shared-key rows in `gp247_admin_config`.
pub const SECRET_CODE: &str = "extension_service";

/// Columns read for a service.
const SERVICE_COLUMNS: [&str; 11] = [
    "key",
    "base_url",
    "manifest",
    "pending_manifest",
    "allow_private_network",
    "circuit",
    "opened_at",
    "last_ok_at",
    "last_checked_at",
    "last_error",
    "reported_version",
];

/// Key of the shared-key row of service `key`.
pub fn secret_config_key(key: &str) -> String {
    format!("{key}_service_secret")
}

/// One row of `gp247_admin_extension_service`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq, db::FromRow)]
pub struct ServiceRow {
    /// Service key (`configKey`).
    pub key: String,
    /// Base URL the core calls.
    pub base_url: String,
    /// Manifest approved by an administrator (JSON as served).
    pub manifest: Option<String>,
    /// Manifest waiting for approval.
    pub pending_manifest: Option<String>,
    /// The service may live on a private network.
    pub allow_private_network: bool,
    /// `closed` or `open`.
    pub circuit: String,
    /// When the circuit opened.
    pub opened_at: Option<Timestamp>,
    /// Last successful health check.
    pub last_ok_at: Option<Timestamp>,
    /// Last health check.
    pub last_checked_at: Option<Timestamp>,
    /// Code of the last failure.
    pub last_error: Option<String>,
    /// Manifest version the service reported in its last health answer.
    pub reported_version: Option<String>,
}

impl ServiceRow {
    /// State of the circuit (unknown is open).
    pub fn circuit(&self) -> Circuit {
        Circuit::parse(&self.circuit)
    }
}

/// Every service row.
///
/// # Errors
///
/// Database failures.
pub async fn all_services() -> laravel::Result<Vec<ServiceRow>> {
    db::table(SERVICE_TABLE)
        .select(SERVICE_COLUMNS)
        .order_by(col("key").asc())
        .get::<ServiceRow>()
        .await
}

/// The service row of `key`.
///
/// # Errors
///
/// Database failures.
pub async fn find_service(key: &str) -> laravel::Result<Option<ServiceRow>> {
    db::table(SERVICE_TABLE)
        .select(SERVICE_COLUMNS)
        .filter(col("key").eq(key))
        .first::<ServiceRow>()
        .await
}

/// Where a service is and what it served, before approval.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceEndpointInput<'a> {
    /// Service key.
    pub key: &'a str,
    /// Base URL.
    pub base_url: &'a str,
    /// Private network allowed.
    pub allow_private_network: bool,
    /// Manifest JSON waiting for approval.
    pub pending_manifest: &'a str,
}

/// Creates or updates the service row with a manifest waiting for approval (call inside a transaction).
///
/// # Errors
///
/// Database failures.
pub async fn save_pending_service(input: &ServiceEndpointInput<'_>) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(SERVICE_TABLE)
        .upsert(
            [values! {
                key: input.key,
                base_url: input.base_url,
                pending_manifest: input.pending_manifest,
                allow_private_network: input.allow_private_network,
                circuit: Circuit::Closed.as_str(),
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            ["key"],
            ["base_url", "pending_manifest", "allow_private_network", "updated_at"],
        )
        .await?;
    Ok(())
}

/// Makes the pending manifest of `key` the approved one (call inside a transaction).
///
/// # Errors
///
/// Database failures.
pub async fn promote_service_manifest(key: &str, manifest: &str) -> laravel::Result<()> {
    db::table(SERVICE_TABLE)
        .filter(col("key").eq(key))
        .update(values! {
            manifest: manifest,
            pending_manifest: None::<&str>,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Drops the pending manifest of `key`.
///
/// # Errors
///
/// Database failures.
pub async fn clear_pending_manifest(key: &str) -> laravel::Result<()> {
    db::table(SERVICE_TABLE)
        .filter(col("key").eq(key))
        .update(values! { pending_manifest: None::<&str>, updated_at: laravel::now() })
        .await?;
    Ok(())
}

/// Moves the circuit of `key` to `to` when it is not there yet; returns whether this call changed it.
///
/// # Errors
///
/// Database failures.
pub async fn move_circuit(key: &str, to: Circuit, error: Option<&str>) -> laravel::Result<bool> {
    let from = match to {
        Circuit::Open => Circuit::Closed,
        Circuit::Closed => Circuit::Open,
    };
    // WHY a conditional update: when several processes cross the threshold together, only one writes the
    // transition (and its log entry).
    let changed = db::table(SERVICE_TABLE)
        .filter(col("key").eq(key))
        .filter(col("circuit").eq(from.as_str()))
        .update(values! {
            circuit: to.as_str(),
            opened_at: if to == Circuit::Open { Some(laravel::now()) } else { None },
            last_error: error,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(changed > 0)
}

/// Health result of `key` to store.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthRecord<'a> {
    /// The service answered `ok`.
    pub ok: bool,
    /// Failure code.
    pub error: Option<&'a str>,
    /// Version it reported.
    pub reported_version: Option<&'a str>,
}

/// Stores a health result of `key`.
///
/// # Errors
///
/// Database failures.
pub async fn record_health(key: &str, health: &HealthRecord<'_>) -> laravel::Result<()> {
    let now = laravel::now();
    let query = db::table(SERVICE_TABLE).filter(col("key").eq(key));
    if health.ok {
        query
            .update(values! {
                last_checked_at: now.clone(),
                last_ok_at: now,
                last_error: None::<&str>,
                reported_version: health.reported_version,
            })
            .await?;
    } else {
        query
            .update(values! { last_checked_at: now, last_error: health.error })
            .await?;
    }
    Ok(())
}

/// Changes where `key` lives and whether it may be on a private network.
///
/// # Errors
///
/// Database failures.
pub async fn set_endpoint(key: &str, base_url: &str, allow_private_network: bool) -> laravel::Result<()> {
    db::table(SERVICE_TABLE)
        .filter(col("key").eq(key))
        .update(values! {
            base_url: base_url,
            allow_private_network: allow_private_network,
            updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Writes the (already sealed) shared key of `key`.
///
/// # Errors
///
/// Database failures.
pub async fn save_secret(key: &str, sealed: &str) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: ExtensionGroup::Plugins.as_str(),
                code: SECRET_CODE,
                key: secret_config_key(key),
                value: sealed,
                security: 1_i32,
                store_id: StoreId::GLOBAL,
                sort: 0_i32,
                detail: "",
                created_at: now.clone(),
                updated_at: now,
            }],
            ["key", "store_id"],
            ["value", "security", "updated_at"],
        )
        .await?;
    Ok(())
}

/// Deletes the service row and the shared key of `key` (call inside a transaction).
///
/// # Errors
///
/// Database failures.
pub async fn delete_service(key: &str) -> laravel::Result<()> {
    db::table(SERVICE_TABLE).filter(col("key").eq(key)).delete().await?;
    db::table(CONFIG_TABLE)
        .filter(col("key").eq(secret_config_key(key)))
        .delete()
        .await?;
    Ok(())
}
