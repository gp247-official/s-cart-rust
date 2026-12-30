//! The marketplace catalog as the screens and the command line show it: one page of the listing, each line matched
//! with what this site already has.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-online-catalog-all-cores
// @aidlc-story US-PLG-config-code-filter
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use serde::Serialize;

use super::catalog::{CatalogEntry, catalog};
use super::lifecycle::ExtensionLifecycle;
use super::marketplace::client::{ListingQuery, MarketplaceClient, MarketplaceError};
use super::marketplace::connection::connected;
use super::marketplace::licenses::licenses;
use crate::plugin_manager::domain::config_group::{config_group, counts_of_codes, group_codes};
use crate::plugin_manager::domain::license::license_config_key;
use crate::plugin_manager::domain::market_catalog::{LocalState, MarketItem, MarketPage, RowState, row_state};
use crate::plugin_manager::domain::presence::Presence;
use crate::plugin_manager::domain::tier::{ExtensionGroup, Tier};
use crate::plugin_manager::domain::version::Version;

/// Lines on one page of the screen, as in S-Cart PHP.
const PER_PAGE: u32 = 20;
/// Orders the marketplace knows; the first is the default.
pub const SORTS: [&str; 4] = ["download", "rating", "sort_price_asc", "sort_price_desc"];

/// What an administrator looks for.
///
/// AI-DLC: unit plugin-manager · story US-PLG-online-catalog-all-cores
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowseFilters {
    /// Words in the name or the key.
    pub keyword: String,
    /// Free items only.
    pub free_only: bool,
    /// Only what this core runs.
    pub compatible_only: bool,
    /// One of [`SORTS`]; anything else is the default order.
    pub sort: String,
    /// Configuration groups (plugins only).
    pub groups: Vec<String>,
    /// Page, from 1.
    pub page: u32,
}

/// One line of the catalog.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CatalogRow {
    /// What the marketplace offers.
    #[serde(flatten)]
    pub item: MarketItem,
    /// Configuration group of the item.
    pub config_group: &'static str,
    /// What can be done with it here.
    #[serde(flatten)]
    pub state: RowState,
}

/// One page of the catalog.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct CatalogView {
    /// Lines, in the order the marketplace sent them.
    pub rows: Vec<CatalogRow>,
    /// Page shown.
    pub page: u32,
    /// Last page.
    pub last_page: u32,
    /// Items over every page.
    pub total: u64,
    /// Items per configuration group over the whole result, when the marketplace counts them.
    pub groups: Option<Vec<(&'static str, u64)>>,
}

/// What this site has of extension `key`, from the catalog lines of its group. A template can be there twice, shipped
/// with S-Cart and installed; the storefront serves the higher version, so that one counts as running.
pub(super) fn local_state(entries: &[CatalogEntry], key: &str, licensed: bool) -> LocalState {
    let of_key = || entries.iter().filter(|entry| entry.key == key);
    let version = |text: &Option<String>| text.as_deref().and_then(Version::parse);
    let service = of_key().any(|entry| entry.tier == Tier::Service.as_str());
    LocalState {
        bundled: of_key().any(|entry| entry.tier == Tier::Bundled.as_str()),
        // WHY: a service registered under this key is managed on the extension screen, like files put there by hand.
        presence: if service {
            Some(Presence::LocalOnly)
        } else {
            of_key().find_map(|entry| entry.presence)
        },
        active: of_key().filter_map(|entry| version(&entry.active_version)).max(),
        pending: of_key().find_map(|entry| version(&entry.pending_version)),
        licensed,
    }
}

/// One page of the marketplace for `group`, with what each line offers here.
///
/// # Errors
///
/// Database and file system failures; the inner error when the marketplace gave nothing usable.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub async fn browse(
    service: &ExtensionLifecycle,
    group: ExtensionGroup,
    filters: &BrowseFilters,
) -> laravel::Result<Result<CatalogView, MarketplaceError>> {
    let (config, connection) = match connected().await? {
        Ok(found) => found,
        Err(error) => return Ok(Err(error)),
    };
    let chosen: &[String] = if group == ExtensionGroup::Plugins {
        &filters.groups
    } else {
        &[]
    };
    let (codes, codes_not) = group_codes(chosen);
    let query = ListingQuery {
        keyword: filters.keyword.trim().to_string(),
        free_only: filters.free_only,
        compatible_only: filters.compatible_only,
        sort: SORTS
            .iter()
            .find(|sort| **sort == filters.sort)
            .unwrap_or(&SORTS[0])
            .to_string(),
        codes,
        codes_not,
        page: filters.page,
        per_page: PER_PAGE,
    };
    let client = laravel::resolve::<MarketplaceClient>().await?;
    let core = service.core_version();
    match client.listing(&config, &connection, group, &query, core.as_str()).await {
        Ok(page) => Ok(Ok(view(service, group, page).await?)),
        Err(error) => Ok(Err(error)),
    }
}

/// `page` matched with what is installed here.
async fn view(service: &ExtensionLifecycle, group: ExtensionGroup, page: MarketPage) -> laravel::Result<CatalogView> {
    let entries = catalog(service.active(), Some(group)).await?;
    let accepted: Vec<String> = licenses()
        .await?
        .into_iter()
        .filter(|license| license.status.valid)
        .map(|license| license.key)
        .collect();
    let rows = page
        .items
        .into_iter()
        .map(|item| {
            let licensed = accepted.contains(&license_config_key(group, &item.key));
            CatalogRow {
                state: row_state(
                    &item,
                    &local_state(&entries, &item.key, licensed),
                    service.core_version(),
                ),
                config_group: config_group(&item.code),
                item,
            }
        })
        .collect();
    Ok(CatalogView {
        rows,
        page: page.page,
        last_page: page.last_page,
        total: page.total,
        groups: page
            .code_counts
            .filter(|_| group == ExtensionGroup::Plugins)
            .map(|counts| counts_of_codes(&counts)),
    })
}
