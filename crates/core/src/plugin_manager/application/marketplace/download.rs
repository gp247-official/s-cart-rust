//! Downloading a package: a bounded zip from the marketplace host and nothing else. The address is built from the
//! configured host; a redirect, another content type, an oversized body or a slow trickle ends the download.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use laravel::http::client::PendingRequest;
use laravel::http::client::reqwest::{Method, Url};
use serde_json::Value;

use super::client::{MarketplaceClient, MarketplaceError, open, read_capped, within};
use super::config::MarketplaceConfig;
use super::connection::Connection;
use crate::plugin_manager::domain::license::LicenseStatus;
use crate::plugin_manager::domain::package_paths::MAX_ZIP_BYTES;
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::update_notice::PLATFORM;

/// Largest error body read, in bytes.
const MAX_ERROR_BYTES: usize = 64 * 1024;
/// What the API answers when the license does not cover a download.
const LICENSE_REFUSED: &str = "License not available";

/// What to download.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub enum Download<'a> {
    /// A free product, by its code.
    Free {
        /// Product code.
        sku: &'a str,
    },
    /// A paid product, by its key and license.
    Paid {
        /// Group.
        group: ExtensionGroup,
        /// Extension key.
        key: &'a str,
        /// Per-plugin license.
        license: &'a str,
        /// Connection of this site.
        connection: &'a Connection,
    },
}

/// Why no package came.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// The marketplace could not serve it.
    Market(MarketplaceError),
    /// The license does not cover this version.
    License(LicenseStatus),
    /// The marketplace has no such package for this core.
    NotServed,
    /// The file is larger than any package may be.
    TooLarge,
}

impl From<MarketplaceError> for DownloadError {
    fn from(error: MarketplaceError) -> Self {
        Self::Market(error)
    }
}

impl MarketplaceClient {
    /// The bytes of the package `what` names, for a site running `core`.
    ///
    /// # Errors
    ///
    /// [`DownloadError`].
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-002
    pub async fn download(
        &self,
        config: &MarketplaceConfig,
        what: &Download<'_>,
        core: &str,
    ) -> Result<Vec<u8>, DownloadError> {
        let url = address(config, what, core)?;
        // WHY no license header on a free download: that address is public and needs none.
        let connection = match what {
            Download::Free { .. } => None,
            Download::Paid { connection, .. } => Some(*connection),
        };
        let request = self.request(Method::GET, &url, connection);
        within(self.download_limit(), "package download", receive(request)).await
    }
}

/// Sends `request` and reads the package it answers with.
async fn receive(request: PendingRequest) -> Result<Vec<u8>, DownloadError> {
    let response = open(request, "package download").await?;
    let limit = usize::try_from(MAX_ZIP_BYTES).unwrap_or(usize::MAX);
    let kind = response.header("content-type").unwrap_or_default().to_ascii_lowercase();
    if !kind.starts_with("application/zip") {
        return Err(refusal(&read_capped(response, MAX_ERROR_BYTES).await?));
    }
    let declared = response.header("content-length").and_then(|l| l.parse::<usize>().ok());
    if declared.is_some_and(|size| size > limit) {
        return Err(DownloadError::TooLarge);
    }
    match read_capped(response, limit).await {
        Err(MarketplaceError::BadResponse) => Err(DownloadError::TooLarge),
        other => Ok(other?),
    }
}

/// Address of `what`, on the configured host.
fn address(config: &MarketplaceConfig, what: &Download<'_>, core: &str) -> Result<Url, MarketplaceError> {
    let mut url = match what {
        Download::Free { .. } => config.root_endpoint("/process/filev3")?,
        Download::Paid { .. } => config.endpoint("/extension/download")?,
    };
    {
        let mut pairs = url.query_pairs_mut();
        match what {
            Download::Free { sku } => pairs.append_pair("key", sku).append_pair("version", core),
            Download::Paid {
                group, key, license, ..
            } => pairs
                .append_pair("type", group.as_str())
                .append_pair("key", key)
                .append_pair("gp247_version", core)
                .append_pair("license", license),
        }
        .append_pair("platform", PLATFORM);
    }
    Ok(url)
}

/// What an answer that is not a package means: the API reports its refusals as JSON with status 200.
fn refusal(body: &[u8]) -> DownloadError {
    let Ok(answer) = serde_json::from_slice::<Value>(body) else {
        return MarketplaceError::BadResponse.into();
    };
    if answer["error"].as_u64() != Some(1) {
        return MarketplaceError::BadResponse.into();
    }
    if answer["msg"] == LICENSE_REFUSED {
        return DownloadError::License(LicenseStatus::from_verdict(
            false,
            answer["detail"].as_str(),
            answer["expire"].as_str().map(str::to_string),
        ));
    }
    DownloadError::NotServed
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::plugin_manager::domain::license::LicenseReason;

    fn config() -> MarketplaceConfig {
        MarketplaceConfig {
            library_api: "https://api.example/api/v2".into(),
            api_license: None,
            update_check_ttl_hours: 6,
        }
    }

    #[test]
    fn addresses_stay_on_the_configured_host_and_escape_what_they_carry() {
        let free = address(&config(), &Download::Free { sku: "a&b=//evil" }, "1.0.0").unwrap();
        assert_eq!(
            free.as_str(),
            "https://api.example/process/filev3?key=a%26b%3D%2F%2Fevil&version=1.0.0&platform=rust"
        );
        let connection = Connection::new("site").unwrap();
        let paid = Download::Paid {
            group: ExtensionGroup::Plugins,
            key: "Pay",
            license: "K&Y",
            connection: &connection,
        };
        assert_eq!(
            address(&config(), &paid, "1.0.0").unwrap().as_str(),
            "https://api.example/api/v2/extension/download?type=Plugins&key=Pay&gp247_version=1.0.0&license=K%26Y&platform=rust"
        );
    }

    #[test]
    fn json_answers_say_why_no_package_came() {
        let body = |value: Value| value.to_string().into_bytes();
        let refused = refusal(&body(
            json!({ "error": 1, "msg": LICENSE_REFUSED, "detail": "version", "expire": "2027-01-01" }),
        ));
        assert!(matches!(refused, DownloadError::License(status)
            if status.reason == LicenseReason::Version && status.expire.as_deref() == Some("2027-01-01")));
        assert_eq!(
            refusal(&body(
                json!({ "error": 1, "msg": "Download error", "detail": "Product invalid" })
            )),
            DownloadError::NotServed
        );
        let bad = DownloadError::Market(MarketplaceError::BadResponse);
        assert_eq!(refusal(b"<html>"), bad);
        assert_eq!(refusal(&body(json!({ "status": "success" }))), bad);
    }
}
