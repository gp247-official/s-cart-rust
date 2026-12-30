//! Marketplace settings, read from the environment.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use std::fmt;

use laravel::config::Section;
use laravel::http::client::reqwest::Url;

use super::client::MarketplaceError;

/// Marketplace settings; the connection license never appears in `Debug`.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[derive(Clone, Section)]
pub struct MarketplaceConfig {
    /// Marketplace API base URL (`…/api/v2`); `off` turns the marketplace off (an empty value means the default).
    /// Nothing is sent to it before an administrator connects the site.
    #[env("GP247_LIBRARY_API", default = "https://api.gp247.net/api/v2")]
    pub library_api: String,
    /// License of the site's connection to the marketplace API (PHP `GP247_API_LICENSE`); wins over the one an
    /// administrator registered.
    #[env("GP247_API_LICENSE")]
    pub api_license: Option<String>,
    /// Hours an update check is kept.
    #[env("GP247_UPDATE_CHECK_TTL_HOURS", default = 6)]
    pub update_check_ttl_hours: u32,
}

impl fmt::Debug for MarketplaceConfig {
    /// Lists the settings with the connection license redacted.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MarketplaceConfig")
            .field("library_api", &self.library_api)
            .field("api_license", &self.api_license.as_ref().map(|_| "<redacted>"))
            .field("update_check_ttl_hours", &self.update_check_ttl_hours)
            .finish()
    }
}

impl MarketplaceConfig {
    /// The base address when it may be used: `https`, or `http` on the loopback interface only (the licenses must
    /// not travel in clear text), without credentials.
    fn base(&self) -> Option<Url> {
        let url = Url::parse(self.library_api.trim()).ok()?;
        let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        let usable = url.scheme() == "https" || (url.scheme() == "http" && local);
        (usable && url.has_host() && url.username().is_empty() && url.password().is_none()).then_some(url)
    }

    /// Whether a usable marketplace is configured.
    pub fn enabled(&self) -> bool {
        self.base().is_some()
    }

    /// Address of `path` under the versioned API.
    ///
    /// # Errors
    ///
    /// [`MarketplaceError::Off`] without a usable marketplace.
    pub(super) fn endpoint(&self, path: &str) -> Result<Url, MarketplaceError> {
        let mut url = self.base().ok_or(MarketplaceError::Off)?;
        let full = format!("{}{path}", url.path().trim_end_matches('/'));
        url.set_path(&full);
        url.set_query(None);
        url.set_fragment(None);
        Ok(url)
    }

    /// Address of `path` at the root of the marketplace host (outside the versioned API).
    ///
    /// # Errors
    ///
    /// [`MarketplaceError::Off`] without a usable marketplace.
    pub(super) fn root_endpoint(&self, path: &str) -> Result<Url, MarketplaceError> {
        let mut url = self.endpoint("")?;
        url.set_path(path);
        Ok(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(library_api: &str) -> MarketplaceConfig {
        MarketplaceConfig {
            library_api: library_api.into(),
            api_license: Some("secret-license".into()),
            update_check_ttl_hours: 6,
        }
    }

    #[test]
    fn only_https_or_the_loopback_interface_may_be_used() {
        for good in [
            "https://api.example/api/v2",
            "http://127.0.0.1:8000/api/v2",
            "http://localhost/api",
        ] {
            assert!(config(good).enabled(), "{good}");
        }
        for bad in [
            "",
            "off",
            "http://api.example/api/v2",
            "http://localhost.evil.example/api",
            "http://127.0.0.1.evil.example/",
            "https://user:pw@api.example/",
            "ftp://api.example/",
            "not a url",
        ] {
            assert!(!config(bad).enabled(), "{bad}");
        }
    }

    #[test]
    fn addresses_are_built_from_the_configured_host() {
        let config = config("https://api.example/api/v2/?x=1#y");
        assert_eq!(
            config.endpoint("/plugins").unwrap().as_str(),
            "https://api.example/api/v2/plugins"
        );
        assert_eq!(
            config.root_endpoint("/process/filev3").unwrap().as_str(),
            "https://api.example/process/filev3"
        );
        assert!(!format!("{config:?}").contains("secret-license"));
    }
}
