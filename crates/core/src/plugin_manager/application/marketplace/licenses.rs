//! Per-plugin licenses, checked with `license/validate` and stored like S-Cart PHP (`gp247_admin_config`
//! `ExtensionLicense`), encrypted. The marketplace decides; a refused stored license only warns.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

use laravel::db::{self, col, values};
use serde::Serialize;

use super::client::MarketplaceClient;
use super::config::MarketplaceConfig;
use super::connection::connection;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::records::{Actor, CONFIG_TABLE, LogEntry, write_log};
use crate::plugin_manager::domain::license::{
    LICENSE_CODE, LICENSE_GROUP, LicenseStatus, license_config_key, masked, valid_license_key,
};
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::update_notice::LocalItem;

/// One stored license, as the screens show it.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LicenseView {
    /// `<Type>.<Key>`.
    pub key: String,
    /// Last characters of the key.
    pub masked: String,
    /// Status the marketplace returned.
    pub status: LicenseStatus,
}

/// Checks the license of `(group, key)` with the marketplace and saves it with the verdict (or clears it, with
/// `None`). A key the marketplace refuses is not saved — the stored one stays — and its status is returned; a
/// marketplace that does not answer leaves the key saved as not checked. A refused stored license only warns.
///
/// # Errors
///
/// `invalid_license` for a malformed key, `GP247_SECRET_KEY` missing, database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn save_license(
    group: ExtensionGroup,
    key: &str,
    license: Option<&str>,
    actor: &Actor,
) -> laravel::Result<Option<LicenseStatus>> {
    let row_key = license_config_key(group, key);
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let Some(license) = license.map(str::trim).filter(|l| !l.is_empty()) else {
        db::table(CONFIG_TABLE).filter(col("key").eq(&row_key)).delete().await?;
        repository.invalidate(&StoreId::global()).await?;
        log_license(actor, group, key, "license_cleared").await;
        return Ok(None);
    };
    if !valid_license_key(license) {
        laravel::abort!(422, "invalid_license");
    }
    let config = laravel::config().section::<MarketplaceConfig>().clone();
    let client = laravel::resolve::<MarketplaceClient>().await?;
    let connection = connection(&config).await?;
    let status = client
        .validate(&config, connection.as_ref(), (group, key), license, None)
        .await;
    if status.checked && !status.valid {
        // WHY: as S-Cart PHP, a key the marketplace refuses is not saved; the license stored before stays.
        log_license(actor, group, key, "license_refused").await;
        return Ok(Some(status));
    }
    keep_license((group, key), license, &status, actor).await?;
    Ok(Some(status))
}

/// Keeps `license` for `(group, key)`, encrypted, with the `status` the marketplace gave it.
///
/// # Errors
///
/// `GP247_SECRET_KEY` missing, database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub(in crate::plugin_manager) async fn keep_license(
    (group, key): (ExtensionGroup, &str),
    license: &str,
    status: &LicenseStatus,
    actor: &Actor,
) -> laravel::Result<()> {
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let sealed = repository.seal(license).map_err(|_| laravel::abort(422))?;
    write_license_row(&license_config_key(group, key), &sealed, status).await?;
    repository.invalidate(&StoreId::global()).await?;
    log_license(actor, group, key, "license_saved").await;
    Ok(())
}

/// Upserts the license row with its status.
async fn write_license_row(row_key: &str, sealed: &str, status: &LicenseStatus) -> laravel::Result<()> {
    let now = laravel::now();
    db::table(CONFIG_TABLE)
        .upsert(
            [values! {
                group: LICENSE_GROUP,
                code: LICENSE_CODE,
                key: row_key,
                value: sealed,
                security: 1_i32,
                store_id: StoreId::GLOBAL,
                sort: 0_i32,
                detail: status.to_detail(),
                created_at: now.clone(),
                updated_at: now,
            }],
            ["key", "store_id"],
            ["value", "security", "detail", "updated_at"],
        )
        .await?;
    Ok(())
}

/// Logs a license change (never the key).
async fn log_license(actor: &Actor, group: ExtensionGroup, key: &str, action: &str) {
    write_log(
        actor,
        LogEntry {
            action,
            group: group.as_str(),
            key,
            version: None,
            store: None,
            outcome: "ok",
            code: None,
            detail: None,
        },
    )
    .await;
}

/// Every stored license with its last characters and status.
///
/// # Errors
///
/// Database and configuration failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn licenses() -> laravel::Result<Vec<LicenseView>> {
    let rows: Vec<(String, Option<String>)> = db::table(CONFIG_TABLE)
        .select(["key", "detail"])
        .filter(col("group").eq(LICENSE_GROUP))
        .filter(col("store_id").eq(StoreId::GLOBAL))
        .order_by(col("key").asc())
        .get()
        .await?;
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let mut views = Vec::new();
    for (key, detail) in rows {
        let plain = repository
            .get(&StoreId::global(), &key)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        views.push(LicenseView {
            masked: masked(&plain),
            status: LicenseStatus::from_detail(detail.as_deref().unwrap_or("")),
            key,
        });
    }
    Ok(views)
}

/// `items` with the license stored for each (decrypted, sent to the marketplace host only).
pub(super) async fn with_licenses(items: Vec<LocalItem>) -> Vec<LocalItem> {
    let Ok(repository) = laravel::resolve::<CoreConfigRepository>().await else {
        return items;
    };
    let mut out = Vec::with_capacity(items.len());
    for mut item in items {
        if let Some(group) = ExtensionGroup::parse(&item.group) {
            let row = license_config_key(group, &item.key);
            item.license = repository
                .get(&StoreId::global(), &row)
                .await
                .ok()
                .flatten()
                .filter(|l| !l.is_empty());
        }
        out.push(item);
    }
    out
}

/// Writes the marketplace's verdicts into the `detail` of the stored licenses (self-healing, PHP #7).
pub(in crate::plugin_manager) async fn store_verdicts(verdicts: &[(String, String, LicenseStatus)]) {
    for (group, key, status) in verdicts {
        let Some(group) = ExtensionGroup::parse(group) else {
            continue;
        };
        let row = license_config_key(group, key);
        let written = db::table(CONFIG_TABLE)
            .filter(col("key").eq(&row))
            .filter(col("store_id").eq(StoreId::GLOBAL))
            .update(values! { detail: status.to_detail(), updated_at: laravel::now() })
            .await;
        if let Err(error) = written {
            tracing::warn!(%error, key, "could not store a license verdict");
        }
    }
}

/// The license stored for `(group, key)`, `None` when there is none or it cannot be read.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub(in crate::plugin_manager) async fn stored_license(group: ExtensionGroup, key: &str) -> Option<String> {
    laravel::resolve::<CoreConfigRepository>()
        .await
        .ok()?
        .get(&StoreId::global(), &license_config_key(group, key))
        .await
        .ok()
        .flatten()
        .filter(|license| !license.is_empty())
}

/// Notes that the marketplace accepted the stored license of `(group, key)`, when it was not known to be valid.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub(in crate::plugin_manager) async fn license_accepted(group: ExtensionGroup, key: &str) {
    let row = license_config_key(group, key);
    let detail: Option<Option<String>> = db::table(CONFIG_TABLE)
        .select(["detail"])
        .filter(col("key").eq(&row))
        .filter(col("store_id").eq(StoreId::GLOBAL))
        .get::<(Option<String>,)>()
        .await
        .ok()
        .and_then(|rows| rows.into_iter().next())
        .map(|(detail,)| detail);
    let Some(detail) = detail else { return };
    if !LicenseStatus::from_detail(detail.as_deref().unwrap_or("")).valid {
        let accepted = LicenseStatus::from_verdict(true, None, None);
        store_verdicts(&[(group.as_str().to_string(), key.to_string(), accepted)]).await;
    }
}
