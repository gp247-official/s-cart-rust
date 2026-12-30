//! Installing and updating from the marketplace, one way for the screens and the command line: the site looks the
//! item up itself, downloads it from the marketplace host, compares its checksum, then hands it to the same
//! pipeline as an upload, which accepts it only when the marketplace signed it. Nothing changes on this site
//! before every check has passed.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use std::fs;

use laravel::cache;
use laravel::prelude::*;
use serde::Serialize;

use super::catalog::{CatalogEntry, catalog};
use super::intake::Staging;
use super::lifecycle::{ExtensionLifecycle, LifecycleError, LifecycleResult, Staged};
use super::lifecycle_support::{blocking, log_outcome, orphan_notice};
use super::marketplace::client::{ListingQuery, MarketplaceClient, MarketplaceError};
use super::marketplace::config::MarketplaceConfig;
use super::marketplace::connection::{Connection, connected, ensure_secrets_can_be_kept, readiness};
use super::marketplace::download::{Download, DownloadError};
use super::marketplace::licenses::{keep_license, license_accepted, store_verdicts, stored_license};
use super::online_catalog::local_state;
use super::records::Actor;
use super::trusted_keys::load_trusted_keys;
use super::verifier::sha256_hex;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::license::{LicenseStatus, valid_license_key};
use crate::plugin_manager::domain::manifest::valid_key;
use crate::plugin_manager::domain::market_catalog::{LocalState, MarketItem, needed_core};
use crate::plugin_manager::domain::presence::Presence;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// Longest time one install may keep others of the same extension waiting, in seconds.
const LOCK_SECONDS: i64 = 180;
/// Pages of the listing looked through for one key (the search also matches names).
const MAX_LOOKUP_PAGES: u32 = 5;
/// Items per page of that search (the most the marketplace sends).
const LOOKUP_PAGE_SIZE: u32 = 30;
/// Name of the downloaded file in its staging directory.
const DOWNLOAD_NAME: &str = "download.zip";

/// Whether the extension is expected to be here already.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnlineIntent {
    /// Install it; an older version running here is updated.
    Install,
    /// Update what runs here; nothing newer is a normal outcome.
    Update,
}

/// What an online install or update ended with.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum OnlineOutcome {
    /// Downloaded and checked: running, or waiting for approval ([`Staged::status`]).
    Staged(Staged),
    /// This version was already downloaded and waits for approval.
    AlreadyPending {
        /// Version waiting.
        version: String,
    },
    /// The marketplace has nothing newer.
    UpToDate {
        /// Version running.
        version: String,
    },
}

/// Installs or updates `(group, key)` from the marketplace; `license` is a per-plugin license typed for a paid
/// item (the stored one is used otherwise).
///
/// # Errors
///
/// [`LifecycleError::Refused`]: why the marketplace cannot be used (`marketplace_*`), the item cannot be installed
/// (`not_found`, `not_installed` for an update, `not_compatible`, `platform_unsupported`, `downgrade_refused`, `orphan_source_missing`,
/// `key_reserved`, `busy`), the license does not cover it (`license_required`, `license_refused`), or the package
/// fails a check of the pipeline. Nothing changes then.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub async fn install_online(
    service: &ExtensionLifecycle,
    (group, key): (ExtensionGroup, &str),
    license: Option<&str>,
    intent: OnlineIntent,
    actor: &Actor,
) -> LifecycleResult<OnlineOutcome> {
    if !valid_key(key) {
        return Err(LifecycleError::refused(ProblemCode::NotFound, ""));
    }
    let name = format!("gp247:extension-online:{}:{key}", group.as_str());
    let outcome = cache::lock(&name, LOCK_SECONDS.seconds())?
        // WHY boxed: the whole install in one future overflows the 1 MB main thread of the command line on Windows.
        .get(async || Ok(Box::pin(run(service, (group, key), license, intent, actor)).await))
        .await?;
    outcome.unwrap_or_else(|| Err(LifecycleError::refused(ProblemCode::Busy, key)))
}

/// The steps of [`install_online`], under its lock.
async fn run(
    service: &ExtensionLifecycle,
    (group, key): (ExtensionGroup, &str),
    license: Option<&str>,
    intent: OnlineIntent,
    actor: &Actor,
) -> LifecycleResult<OnlineOutcome> {
    let fetched = Box::pin(fetch(service, (group, key), license, intent, actor)).await;
    let staging = match fetched {
        Ok(Fetched::Package(staging)) => staging,
        Ok(Fetched::Nothing(outcome)) => return Ok(outcome),
        Err(error) => {
            // WHY logged here: the pipeline logs only what reaches it.
            let failed = Err(error);
            log_outcome(actor, "online_install", (group.as_str(), key, None), None, &failed).await;
            return failed;
        }
    };
    let zip = staging.path().join(DOWNLOAD_NAME);
    Box::pin(service.stage_from_marketplace(zip, group, key, actor))
        .await
        .map(OnlineOutcome::Staged)
}

/// What [`fetch`] brought.
enum Fetched {
    /// A checked download, removed when dropped.
    Package(Staging),
    /// There was nothing to download.
    Nothing(OnlineOutcome),
}

/// Looks the item up, refuses what cannot be installed, then downloads it.
async fn fetch(
    service: &ExtensionLifecycle,
    (group, key): (ExtensionGroup, &str),
    license: Option<&str>,
    intent: OnlineIntent,
    actor: &Actor,
) -> LifecycleResult<Fetched> {
    if let Some(blocker) = readiness().await?.blocker() {
        return Err(LifecycleError::refused(blocker, ""));
    }
    let local = local_of(service, group, key, intent).await?;
    let (config, connection) = connected().await?.map_err(PackageProblem::from)?;
    let item = match (
        find_item(service, &config, &connection, (group, key)).await?,
        &local.active,
    ) {
        (Some(item), _) => item,
        // WHY a normal outcome, as in S-Cart PHP: what the marketplace does not list has no update there.
        (None, Some(active)) if intent == OnlineIntent::Update => {
            return Ok(Fetched::Nothing(OnlineOutcome::UpToDate {
                version: active.as_str().to_string(),
            }));
        }
        (None, _) => return Err(LifecycleError::refused(ProblemCode::NotFound, key)),
    };
    if let Some(outcome) = check_item(service, &item, &local, intent).await? {
        return Ok(Fetched::Nothing(outcome));
    }
    let license = if item.free {
        None
    } else {
        Some(license_for((&config, &connection), (group, &item), license, actor).await?)
    };
    let what = match &license {
        None => Download::Free { sku: &item.sku },
        Some(license) => Download::Paid {
            group,
            key,
            license,
            connection: &connection,
        },
    };
    let client = laravel::resolve::<MarketplaceClient>().await?;
    let bytes = match client.download(&config, &what, service.core_version().as_str()).await {
        Ok(bytes) => bytes,
        Err(error) => return Err(refused_download((group, key), error).await),
    };
    if license.is_some() {
        license_accepted(group, key).await;
    }
    keep(service, &item, bytes).await.map(Fetched::Package)
}

/// What this site has of `(group, key)`; what can never be installed over is refused before any request.
async fn local_of(
    service: &ExtensionLifecycle,
    group: ExtensionGroup,
    key: &str,
    intent: OnlineIntent,
) -> LifecycleResult<LocalState> {
    let entries: Vec<CatalogEntry> = catalog(service.active(), Some(group)).await?;
    let code = [Tier::Bundled.as_str(), Tier::Service.as_str()];
    if entries.iter().any(|e| e.key == key && code.contains(&e.tier.as_str())) {
        return Err(LifecycleError::refused(ProblemCode::KeyReserved, key));
    }
    let local = local_state(&entries, key, false);
    if local.presence == Some(Presence::Orphan) {
        let storage = service
            .active()
            .kinds()
            .of_group(group)
            .next()
            .map(|kind| kind.storage().to_path_buf())
            .unwrap_or_default();
        return Err(LifecycleError::refused(
            ProblemCode::OrphanSourceMissing,
            orphan_notice(group, key, &storage).await,
        ));
    }
    if intent == OnlineIntent::Update && local.active.is_none() {
        return Err(LifecycleError::refused(ProblemCode::NotInstalled, key));
    }
    Ok(local)
}

/// The item of exactly this group and key, when the marketplace lists it.
async fn find_item(
    service: &ExtensionLifecycle,
    config: &MarketplaceConfig,
    connection: &Connection,
    (group, key): (ExtensionGroup, &str),
) -> LifecycleResult<Option<MarketItem>> {
    let client = laravel::resolve::<MarketplaceClient>().await?;
    for page in 1..=MAX_LOOKUP_PAGES {
        let query = ListingQuery {
            keyword: key.to_string(),
            page,
            per_page: LOOKUP_PAGE_SIZE,
            ..ListingQuery::default()
        };
        let found = client
            .listing(config, connection, group, &query, service.core_version().as_str())
            .await
            .map_err(PackageProblem::from)?;
        if let Some(item) = found.items.into_iter().find(|item| item.key == key) {
            return Ok(Some(item));
        }
        if page >= found.last_page {
            break;
        }
    }
    Ok(None)
}

/// Refuses early what the pipeline would refuse after the download; `Some` when there is nothing to do.
async fn check_item(
    service: &ExtensionLifecycle,
    item: &MarketItem,
    local: &LocalState,
    intent: OnlineIntent,
) -> LifecycleResult<Option<OnlineOutcome>> {
    let refuse = |code, detail: &str| Err(LifecycleError::refused(code, detail));
    let Some(offered) = Version::parse(&item.version) else {
        return refuse(ProblemCode::MarketplaceBadResponse, "version");
    };
    if let Some(active) = &local.active {
        let version = active.as_str().to_string();
        match (offered.cmp(active), intent) {
            (std::cmp::Ordering::Greater, _) => {}
            // WHY not an error for an update: the marketplace simply has nothing newer for this core.
            (_, OnlineIntent::Update) => return Ok(Some(OnlineOutcome::UpToDate { version })),
            (std::cmp::Ordering::Equal, _) => return refuse(ProblemCode::AlreadyInstalled, &version),
            (std::cmp::Ordering::Less, _) => return refuse(ProblemCode::DowngradeRefused, &item.version),
        }
    }
    if !item.compatible {
        let core = service.core_version();
        let detail = needed_core(&item.cores, core).map_or_else(|| item.cores.join(", "), |needed| needed + "+");
        return refuse(ProblemCode::NotCompatible, &detail);
    }
    if !item.on_platform {
        return refuse(ProblemCode::PlatformUnsupported, "");
    }
    if local.pending.as_ref() == Some(&offered) {
        return Ok(Some(OnlineOutcome::AlreadyPending {
            version: item.version.clone(),
        }));
    }
    if let Some(signer) = &item.signer
        && !load_trusted_keys().await?.is_marketplace_key(signer)
    {
        return refuse(ProblemCode::SignatureUntrusted, signer);
    }
    Ok(None)
}

/// The license to download `item` with: the typed one once the marketplace accepted and this site kept it,
/// else the stored one.
async fn license_for(
    (config, connection): (&MarketplaceConfig, &Connection),
    (group, item): (ExtensionGroup, &MarketItem),
    typed: Option<&str>,
    actor: &Actor,
) -> LifecycleResult<String> {
    let key = item.key.as_str();
    let typed = typed.map(str::trim).filter(|license| !license.is_empty());
    let Some(typed) = typed else {
        return stored_license(group, key)
            .await
            .ok_or_else(|| LifecycleError::refused(ProblemCode::LicenseRequired, key));
    };
    if !valid_license_key(typed) {
        return Err(LifecycleError::refused(ProblemCode::LicenseRefused, "invalid"));
    }
    ensure_secrets_can_be_kept().await?;
    let client = laravel::resolve::<MarketplaceClient>().await?;
    let status = client
        .validate(config, Some(connection), (group, key), typed, Some(&item.version))
        .await;
    if !status.checked {
        // WHY not kept: a mistyped license must not replace a good one while the marketplace cannot tell.
        return Err(PackageProblem::from(MarketplaceError::Unreachable).into());
    }
    if !status.valid {
        return Err(refused_license(&status));
    }
    keep_license((group, key), typed, &status, actor).await?;
    Ok(typed.to_string())
}

/// A refusal naming why the license does not cover the item.
fn refused_license(status: &LicenseStatus) -> LifecycleError {
    LifecycleError::refused(ProblemCode::LicenseRefused, status.reason.as_str())
}

/// The refusal for a download that brought nothing; a verdict on the license is kept with it.
async fn refused_download((group, key): (ExtensionGroup, &str), error: DownloadError) -> LifecycleError {
    match error {
        DownloadError::Market(error) => PackageProblem::from(error).into(),
        DownloadError::NotServed => LifecycleError::refused(ProblemCode::MarketplaceBadResponse, "package"),
        DownloadError::TooLarge => LifecycleError::refused(ProblemCode::PackageTooLarge, "zip"),
        DownloadError::License(status) => {
            let refusal = refused_license(&status);
            store_verdicts(&[(group.as_str().to_string(), key.to_string(), status)]).await;
            refusal
        }
    }
}

/// Compares the download with the checksum of the listing and writes it to a staging directory of its own.
async fn keep(service: &ExtensionLifecycle, item: &MarketItem, bytes: Vec<u8>) -> LifecycleResult<Staging> {
    let Some(expected) = item.checksum.clone() else {
        return Err(LifecycleError::refused(ProblemCode::MarketplaceBadResponse, "checksum"));
    };
    let root = service.config().staging_dir();
    blocking(move || {
        if sha256_hex(&bytes) != expected {
            return Err(LifecycleError::refused(ProblemCode::ChecksumMismatch, "zip"));
        }
        let staging = Staging::create(&root)?;
        fs::write(staging.path().join(DOWNLOAD_NAME), &bytes)?;
        Ok(staging)
    })
    .await?
}
