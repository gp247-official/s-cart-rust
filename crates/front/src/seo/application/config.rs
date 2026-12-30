//! SEO configuration: the URL scheme from the environment (`GP247_SUFFIX_URL`, `GP247_SEO_LANG`) and the store's
//! `seo.*` settings, read through the core configuration memo (no query on the hot path).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-003
// @aidlc-adr ADR-seo-url-scheme

use std::collections::HashMap;

use gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use gp247_core::kernel::StoreId;
use laravel::config::Section;

/// URL scheme of the storefront, read from the application environment.
///
/// AI-DLC: unit seo · story US-SEO-002
#[derive(Debug, Clone, Section)]
pub struct FrontSeoConfig {
    /// Suffix of content pages (`domain/x.html`); empty for none. S-Cart PHP default.
    #[env("GP247_SUFFIX_URL", default = ".html")]
    pub suffix: String,
    /// Whether storefront URLs start with the language (`/vi/x.html`).
    #[env("GP247_SEO_LANG", default = false)]
    pub lang_in_url: bool,
    /// Directory of the built sitemap files; relative paths start at the application base path.
    #[env("GP247_SEO_SITEMAP_STORAGE", default = "storage/app/seo/sitemaps")]
    pub sitemap_storage: String,
}

/// The scheme of the running application (defaults outside an application, as in unit tests).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn scheme() -> FrontSeoConfig {
    let php_default = || FrontSeoConfig {
        suffix: ".html".to_string(),
        lang_in_url: false,
        sitemap_storage: "storage/app/seo/sitemaps".to_string(),
    };
    if laravel::context::Context::current().is_none() {
        return php_default();
    }
    laravel::config()
        .get::<FrontSeoConfig>()
        .cloned()
        .unwrap_or_else(php_default)
}

/// Setting keys of the seo screens (`gp247_admin_config.key`, per store).
pub mod keys {
    /// Custom robots.txt.
    pub const ROBOTS_TXT: &str = "seo.robots_txt";
    /// JSON-LD on / off (`0` = off).
    pub const JSONLD_ENABLED: &str = "seo.jsonld_enabled";
    /// Google verification token.
    pub const VERIFY_GOOGLE: &str = "seo.verify_google";
    /// Bing verification token.
    pub const VERIFY_BING: &str = "seo.verify_bing";
    /// Prefix of title templates (`seo.title_template.<type>` / `.default`).
    pub const TITLE_TEMPLATE: &str = "seo.title_template.";
    /// Newline-separated alias patterns kept out of the sitemap.
    pub const SITEMAP_EXCLUDE: &str = "seo.sitemap_exclude_aliases";
    /// Automatic 301 on alias change (`0` = off).
    pub const AUTO_REDIRECT: &str = "seo.auto_redirect_alias";
    /// 404 log on (`1`).
    pub const LOG_404: &str = "seo.log_404";
    /// IndexNow on (`1`).
    pub const INDEXNOW_ENABLED: &str = "seo.indexnow_enabled";
    /// IndexNow key.
    pub const INDEXNOW_KEY: &str = "seo.indexnow_key";
}

/// The `seo.*` settings of one store.
///
/// AI-DLC: unit seo · story US-SEO-title-template
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeoSettings(HashMap<String, String>);

impl SeoSettings {
    /// Settings built from raw `key → value` pairs (tests, the admin preview).
    pub fn from_pairs<I, K, V>(pairs: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        Self(pairs.into_iter().map(|(k, v)| (k.into(), v.into())).collect())
    }

    /// Raw value of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    /// Trimmed value of `key`, empty when missing.
    pub fn text(&self, key: &str) -> String {
        self.get(key).unwrap_or_default().trim().to_string()
    }

    /// A switch that is on unless set to `0` (PHP default `'1'`).
    pub fn on_unless_zero(&self, key: &str) -> bool {
        self.get(key).is_none_or(|value| value.trim() != "0")
    }

    /// A switch that is on only when set to `1` (PHP default `'0'`).
    pub fn on_when_one(&self, key: &str) -> bool {
        self.get(key).is_some_and(|value| value.trim() == "1")
    }

    /// Title template of `content_type` (`default` for pages without a content type).
    pub fn title_template(&self, content_type: &str) -> String {
        self.text(&format!("{}{content_type}", keys::TITLE_TEMPLATE))
    }
}

/// The `seo.*` settings of `store` (missing ones are absent; an unreadable configuration gives none).
///
/// AI-DLC: unit seo · story US-SEO-title-template
pub async fn settings(store: &StoreId) -> SeoSettings {
    let Ok(repository) = laravel::resolve::<CoreConfigRepository>().await else {
        return SeoSettings::default();
    };
    match repository.values(store).await {
        Ok(values) => SeoSettings(
            values
                .iter()
                .filter(|(key, _)| key.starts_with("seo."))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        ),
        Err(error) => {
            tracing::warn!(%error, "seo settings unavailable; defaults apply");
            SeoSettings::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_follow_the_php_defaults() {
        let settings = SeoSettings::from_pairs([("a", "0"), ("b", "1"), ("t", " x ")]);
        assert!(!settings.on_unless_zero("a"));
        assert!(settings.on_unless_zero("missing"));
        assert!(settings.on_when_one("b"));
        assert!(!settings.on_when_one("missing"));
        assert_eq!(settings.text("t"), "x");
        assert_eq!(
            SeoSettings::from_pairs([("seo.title_template.product", "{title}")]).title_template("product"),
            "{title}"
        );
    }
}
