//! HTTP calls to the marketplace: one host, no redirect, bounded answers. Every address is built here from
//! `GP247_LIBRARY_API`; none comes from an answer or from a browser.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use laravel::http::client::reqwest::{Method, Url};
use laravel::http::client::{Client, Error, PendingRequest, StreamedResponse};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use serde_json::{Value, json};

use super::config::MarketplaceConfig;
use super::connection::Connection;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::license::LicenseStatus;
use crate::plugin_manager::domain::market_catalog::{MarketPage, listing_path, parse_page};
use crate::plugin_manager::domain::tier::ExtensionGroup;
use crate::plugin_manager::domain::update_notice::{
    LocalItem, PLATFORM, RemoteItem, UpdateNotice, license_verdicts, notices,
};

/// Time allowed to open a connection, in milliseconds.
const CONNECT_TIMEOUT_MS: i64 = 3_000;
/// Time limit of a call that returns data, in milliseconds.
const CALL_TIMEOUT_MS: i64 = 10_000;
/// Time limit of a whole package download, in milliseconds.
const DOWNLOAD_TIMEOUT_MS: i64 = 60_000;
/// Largest JSON answer read, in bytes.
const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;

/// Why the marketplace gave nothing usable.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MarketplaceError {
    /// No usable address is configured.
    #[error("the marketplace is turned off")]
    Off,
    /// This site has no connection license yet.
    #[error("this site is not connected to the marketplace")]
    NotConnected,
    /// No answer, a server error, or too many requests.
    #[error("the marketplace did not answer")]
    Unreachable,
    /// The connection license or the site address is not accepted.
    #[error("the marketplace refused the connection of this site")]
    Refused,
    /// The answer is not what the API promises.
    #[error("the marketplace gave an unexpected answer")]
    BadResponse,
}

impl MarketplaceError {
    /// Code shown by the screens and the command line.
    pub const fn code(self) -> ProblemCode {
        match self {
            Self::Off => ProblemCode::MarketplaceOff,
            Self::NotConnected => ProblemCode::MarketplaceNotConnected,
            Self::Unreachable => ProblemCode::MarketplaceUnreachable,
            Self::Refused => ProblemCode::MarketplaceRefused,
            Self::BadResponse => ProblemCode::MarketplaceBadResponse,
        }
    }
}

impl From<MarketplaceError> for PackageProblem {
    fn from(error: MarketplaceError) -> Self {
        Self::new(error.code(), "")
    }
}

/// Filters of a listing, as the API names them.
///
/// AI-DLC: unit plugin-manager · story US-PLG-online-catalog-all-cores
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListingQuery {
    /// Words looked for in the name and the key.
    pub keyword: String,
    /// Free items only.
    pub free_only: bool,
    /// Only items this core runs (every item otherwise, marked).
    pub compatible_only: bool,
    /// Order (`download`, `rating`, `sort_price_asc`, `sort_price_desc`).
    pub sort: String,
    /// Raw categories to include.
    pub codes: Vec<String>,
    /// Raw categories to leave out.
    pub codes_not: Vec<String>,
    /// Page, from 1.
    pub page: u32,
    /// Items per page (the marketplace caps it at 30).
    pub per_page: u32,
}

/// The marketplace client: its own pool, time limits, license headers only towards the marketplace host.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub struct MarketplaceClient {
    http: Client,
    call_ms: i64,
    download_ms: i64,
}

impl Default for MarketplaceClient {
    fn default() -> Self {
        Self::new()
    }
}

impl MarketplaceClient {
    /// A client that follows no redirect: neither the licenses nor a download may leave the marketplace host.
    pub fn new() -> Self {
        Self::with_limits(CALL_TIMEOUT_MS, DOWNLOAD_TIMEOUT_MS)
    }

    /// The same client with other time limits, in milliseconds: `call_ms` for a call that returns data,
    /// `download_ms` for a package, each from the first byte sent to the last one read.
    pub fn with_limits(call_ms: i64, download_ms: i64) -> Self {
        Self {
            call_ms,
            download_ms,
            http: Client::new()
                .connect_timeout(CONNECT_TIMEOUT_MS.milliseconds())
                .timeout(CALL_TIMEOUT_MS.milliseconds())
                .user_agent("GP247-Rust-Marketplace/1")
                .configure_transport(|transport| {
                    transport
                        .redirect(laravel::http::client::reqwest::redirect::Policy::none())
                        // WHY: as for external services, a call that ran out of time takes its connection with it.
                        .http1_only()
                }),
        }
    }

    /// A request to `url`, with the license headers when `connection` is given.
    pub(super) fn request(&self, method: Method, url: &Url, connection: Option<&Connection>) -> PendingRequest {
        let request = self.http.request(method, url.as_str());
        match connection {
            Some(connection) => request
                .header("GP247-API-Domain", site_address())
                .header("GP247-API-License", connection.license()),
            None => request,
        }
    }

    /// Time limit of a whole download, in milliseconds.
    pub(super) fn download_limit(&self) -> i64 {
        self.download_ms
    }

    /// Sends a call of the versioned API and reads its JSON answer.
    async fn call(&self, request: PendingRequest, what: &str) -> Result<Value, MarketplaceError> {
        let body = within(self.call_ms, what, async {
            let response = open(request.accept_json(), what).await?;
            read_capped(response, MAX_JSON_BYTES).await
        })
        .await?;
        serde_json::from_slice(&body).map_err(|_| {
            tracing::warn!(what, "the marketplace answered with something that is not JSON");
            MarketplaceError::BadResponse
        })
    }

    /// POSTs `body` to `path` of the API; an answer without `status: success` is not usable.
    async fn post(
        &self,
        config: &MarketplaceConfig,
        connection: &Connection,
        path: &str,
        body: Value,
    ) -> Result<Value, MarketplaceError> {
        let url = config.endpoint(path)?;
        let request = self.request(Method::POST, &url, Some(connection)).json(body);
        success(self.call(request, path).await?)
    }

    /// Asks for a connection license for this site's address; no license is needed to ask.
    ///
    /// # Errors
    ///
    /// [`MarketplaceError`].
    ///
    /// AI-DLC: unit plugin-manager · story US-CLI-register-license
    pub async fn register(&self, config: &MarketplaceConfig) -> Result<String, MarketplaceError> {
        let url = config.endpoint("/register-license")?;
        let request = self
            .request(Method::POST, &url, None)
            .header("GP247-API-Domain", site_address())
            .json(json!({}));
        let answer = success(self.call(request, "/register-license").await?)?;
        answer
            .pointer("/data/license")
            .and_then(Value::as_str)
            .filter(|license| crate::plugin_manager::domain::license::valid_license_key(license))
            .map(str::to_string)
            .ok_or(MarketplaceError::BadResponse)
    }

    /// One page of the plugins or templates offered to this platform.
    ///
    /// # Errors
    ///
    /// [`MarketplaceError`].
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-002
    pub async fn listing(
        &self,
        config: &MarketplaceConfig,
        connection: &Connection,
        group: ExtensionGroup,
        query: &ListingQuery,
        core: &str,
    ) -> Result<MarketPage, MarketplaceError> {
        let mut url = config.endpoint(listing_path(group))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("version", core)
                .append_pair("platform", PLATFORM)
                .append_pair("compat", if query.compatible_only { "compatible" } else { "all" })
                .append_pair("page[number]", &query.page.max(1).to_string())
                .append_pair("page[size]", &query.per_page.to_string());
            if query.free_only {
                pairs.append_pair("is_free", "1");
            }
            if !query.sort.is_empty() {
                pairs.append_pair("type_sort", &query.sort);
            }
            if !query.keyword.is_empty() {
                pairs.append_pair("keyword", &query.keyword);
            }
            for code in &query.codes {
                pairs.append_pair("code[]", code);
            }
            for code in &query.codes_not {
                pairs.append_pair("code_not[]", code);
            }
        }
        let request = self.request(Method::GET, &url, Some(connection));
        parse_page(&self.call(request, listing_path(group)).await?).ok_or(MarketplaceError::BadResponse)
    }

    /// Asks whether `license` covers `(group, key)` — and its `version`, when given: a license is for one major
    /// version. Unchecked when the marketplace cannot be asked.
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-005
    pub async fn validate(
        &self,
        config: &MarketplaceConfig,
        connection: Option<&Connection>,
        (group, key): (ExtensionGroup, &str),
        license: &str,
        version: Option<&str>,
    ) -> LicenseStatus {
        let Some(connection) = connection else {
            return LicenseStatus::unchecked();
        };
        let mut body = json!({ "key": key, "type": group.as_str(), "license": license, "platform": PLATFORM });
        if let Some(version) = version {
            body["version"] = json!(version);
        }
        match self.post(config, connection, "/license/validate", body).await {
            Ok(answer) => LicenseStatus::from_verdict(
                answer["allowed"].as_bool().unwrap_or(false),
                answer["reason"].as_str(),
                answer["expire_at"].as_str().map(str::to_string),
            ),
            Err(_) => LicenseStatus::unchecked(),
        }
    }

    /// Asks for newer releases of `items` and the verdicts on their licenses.
    ///
    /// # Errors
    ///
    /// [`MarketplaceError`].
    ///
    /// AI-DLC: unit plugin-manager · story US-PLG-005
    pub async fn check(
        &self,
        config: &MarketplaceConfig,
        connection: &Connection,
        items: &[LocalItem],
        core: &str,
    ) -> Result<(Vec<UpdateNotice>, Vec<(String, String, LicenseStatus)>), MarketplaceError> {
        if items.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let body = json!({ "gp247_version": core, "items": items, "platform": PLATFORM });
        let answer = self.post(config, connection, "/check-update", body).await?;
        let remote: Vec<RemoteItem> =
            serde_json::from_value(answer["data"].clone()).map_err(|_| MarketplaceError::BadResponse)?;
        Ok((notices(items, &remote), license_verdicts(items, &remote)))
    }
}

/// Address this site is registered with.
///
/// AI-DLC: unit plugin-manager · story US-CLI-register-license
pub fn site_address() -> String {
    laravel::config().section::<laravel::config::app::App>().url.clone()
}

/// `answer` when it says `status: success`.
fn success(answer: Value) -> Result<Value, MarketplaceError> {
    if answer["status"] == "success" {
        Ok(answer)
    } else {
        Err(MarketplaceError::BadResponse)
    }
}

/// `work` finished within `limit_ms`, or given up as unanswered.
///
/// WHY not the client's own limits: once a body is read piece by piece they only bound the wait for the next piece, so a
/// server sending one byte now and then would hold the request for hours.
pub(super) async fn within<T, E: From<MarketplaceError>>(
    limit_ms: i64,
    what: &str,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    laravel::task::timeout(limit_ms.milliseconds(), work)
        .await
        .unwrap_or_else(|_| {
            tracing::warn!(what, "the marketplace took too long");
            Err(MarketplaceError::Unreachable.into())
        })
}

/// Sends `request` and sorts the status out; the body is still to be read. `what` names the call in the log.
///
/// WHY the error itself is never logged: it carries the address, and a paid download has the license in it.
pub(super) async fn open(request: PendingRequest, what: &str) -> Result<StreamedResponse, MarketplaceError> {
    let response = match request.stream().await {
        Ok(response) => response,
        Err(Error::Status(response)) => StreamedResponse::from(*response),
        Err(_) => {
            tracing::warn!(what, "the marketplace did not answer");
            return Err(MarketplaceError::Unreachable);
        }
    };
    let status = response.status().as_u16();
    let error = match status {
        200..=299 => return Ok(response),
        401 | 403 => MarketplaceError::Refused,
        429 | 500..=599 => MarketplaceError::Unreachable,
        _ => MarketplaceError::BadResponse,
    };
    tracing::warn!(status, what, "the marketplace refused a call");
    Err(error)
}

/// Reads a body of at most `limit` bytes; more is not an answer worth reading.
pub(super) async fn read_capped(response: StreamedResponse, limit: usize) -> Result<Vec<u8>, MarketplaceError> {
    let mut body = Vec::new();
    let mut chunks = response.chunks();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| MarketplaceError::Unreachable)?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(MarketplaceError::BadResponse);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
