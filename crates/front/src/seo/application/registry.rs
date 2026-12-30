//! What crates and compiled-in plugins add to SEO — content types, noindex routes and filter parameters, `og:type`
//! per route, JSON-LD extensions, product rating resolvers, sitemap sources, redirect sources — declared in the
//! application's [`Config`] from a provider's `config` hook and locked when the front provider registers.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-type-registry
// @aidlc-story US-SEO-jsonld-extenders
// @aidlc-story US-SEO-plugin-redirect-source
// @aidlc-story US-SEO-robots-meta
// @aidlc-adr ADR-seo-extension-registries

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use gp247_core::kernel::StoreId;
use laravel::config::Config;
use serde_json::{Map, Value};

use crate::seo::domain::og::is_og_type;
use crate::seo::domain::route_pattern::{PatternError, RoutePattern};
use crate::seo::domain::sitemap_plan::is_source_key;

/// Future returned by the asynchronous extension points.
pub type SeoFuture<'a, T> = Pin<Box<dyn Future<Output = laravel::Result<T>> + Send + 'a>>;

/// Where a content type's records live, for the audit (all identifiers `[a-z0-9_]`).
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSource {
    /// Table of the records (with `id`, `store_id`, `status`, `updated_at`).
    pub table: &'static str,
    /// Per-language table, when names live there.
    pub description_table: Option<&'static str>,
    /// Column of the per-language table pointing at the record.
    pub foreign_key: &'static str,
    /// Column holding the name.
    pub name_column: &'static str,
    /// Column holding the description, when any.
    pub description_column: Option<&'static str>,
    /// Admin path of the edit screen, `{id}` replaced (`product/edit/{id}`).
    pub edit_path: Option<&'static str>,
}

/// Builds the public URL of a content from its alias (route URL, no language, no suffix).
pub type AliasUrl = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A content type with SEO of its own.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
#[derive(Clone)]
pub struct ContentType {
    /// Type key (`product`, `page`).
    pub key: String,
    /// Translation key of its label.
    pub label: String,
    /// Name of its detail route for templates (`product.detail`).
    pub route: Option<&'static str>,
    /// URL of a content from its alias; types without it get no automatic redirect.
    pub url: Option<AliasUrl>,
    /// Records, for the audit.
    pub source: Option<ContentSource>,
}

/// Which JSON-LD block an extension adds to.
///
/// AI-DLC: unit seo · story US-SEO-jsonld-extenders
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsonLdScope {
    /// The product.
    Product,
    /// The product's offer.
    Offer,
    /// The store's organization.
    Organization,
}

/// What an extension knows about the page.
///
/// AI-DLC: unit seo · story US-SEO-jsonld-extenders
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonLdContext {
    /// Store of the page.
    pub store: StoreId,
    /// Product id (product and offer blocks).
    pub product_id: Option<String>,
    /// Price shown (product and offer blocks).
    pub price: Option<String>,
    /// Currency of the price.
    pub currency: Option<String>,
    /// Page URL.
    pub url: String,
}

/// Adds fields to a JSON-LD block; fields already present stay as they are.
///
/// AI-DLC: unit seo · story US-SEO-jsonld-extenders
pub trait JsonLdExtender: Send + Sync + 'static {
    /// Fields to add.
    ///
    /// # Errors
    ///
    /// Any failure; the page renders without this extension's fields.
    fn fields(&self, context: &JsonLdContext) -> laravel::Result<Map<String, Value>>;
}

/// A product's aggregate rating, from a review plugin.
///
/// AI-DLC: unit seo · story US-SEO-005
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rating {
    /// Average.
    pub value: f64,
    /// Number of reviews.
    pub count: i64,
    /// Best possible value.
    pub best: Option<f64>,
}

/// Answers a product's rating.
///
/// AI-DLC: unit seo · story US-SEO-005
pub trait ProductRatingResolver: Send + Sync + 'static {
    /// The rating of `product_id` in `store`, when the plugin has one.
    fn rating<'a>(&'a self, product_id: &'a str, store: &'a StoreId) -> SeoFuture<'a, Option<Rating>>;
}

/// What a sitemap source is asked for.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitemapQuery {
    /// Store of the sitemap.
    pub store: StoreId,
    /// Anchored regular expressions of excluded aliases (PostgreSQL `~`).
    pub excluded: Vec<String>,
}

/// One URL a source lists.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitemapItem {
    /// Ordering key, for the next batch (`id`).
    pub key: String,
    /// Alias, for exclusion patterns (empty for the home page).
    pub alias: String,
    /// Route URL without language or suffix; plugins give the final URL and set `localized: false`.
    pub url: String,
    /// Whether the URL gets a language and suffix and is repeated per language.
    pub localized: bool,
    /// Whether it carries the content suffix.
    pub suffixed: bool,
    /// Last change (`Y-m-d…`).
    pub lastmod: Option<String>,
    /// `changefreq`.
    pub changefreq: Option<String>,
    /// `priority`.
    pub priority: Option<String>,
}

/// A source of sitemap URLs: the platform's pages, products, categories, brands, a plugin's content.
///
/// AI-DLC: unit seo · story US-SEO-004
pub trait SitemapSource: Send + Sync + 'static {
    /// Whether its URLs are repeated per language with alternates (plugins giving final URLs answer `false`).
    fn localized(&self) -> bool {
        true
    }

    /// Number of URLs (before language expansion).
    fn count<'a>(&'a self, query: &'a SitemapQuery) -> SeoFuture<'a, u64>;

    /// Up to `limit` URLs after `after` (ordering key), or skipping `skip` when starting.
    fn batch<'a>(
        &'a self,
        query: &'a SitemapQuery,
        after: Option<&'a str>,
        skip: u64,
        limit: u64,
    ) -> SeoFuture<'a, Vec<SitemapItem>>;
}

/// A registered sitemap source.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Clone)]
pub struct RegisteredSource {
    /// Source key (`products`).
    pub key: String,
    /// Translation key of its label on the Sitemap screen.
    pub label: String,
    /// Setting switching it off when `0`.
    pub toggle_key: String,
    /// The source.
    pub source: Arc<dyn SitemapSource>,
}

/// Extension points declared so far; refused declarations are kept as errors until the lock.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
#[derive(Clone, Default)]
pub struct SeoExtensions {
    content_types: Vec<ContentType>,
    noindex_routes: Vec<RoutePattern>,
    noindex_params: Vec<String>,
    og_types: Vec<(RoutePattern, String)>,
    extenders: Vec<(JsonLdScope, Arc<dyn JsonLdExtender>)>,
    raters: Vec<Arc<dyn ProductRatingResolver>>,
    sitemap_sources: Vec<RegisteredSource>,
    redirect_sources: Vec<(String, String)>,
    reserved_paths: Vec<String>,
    errors: Vec<String>,
}

/// Redirect sources the platform itself writes.
pub const BUILT_IN_REDIRECT_SOURCES: [&str; 3] = ["manual", "auto", "import"];

impl SeoExtensions {
    /// Declares a content type.
    pub fn content_type(&mut self, content_type: ContentType) -> &mut Self {
        let key = &content_type.key;
        let valid = !key.is_empty()
            && key.len() <= 50
            && key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if !valid {
            self.errors
                .push(format!("seo content type `{key}` must be 1-50 of a-z 0-9 _ -"));
        } else if self.content_types.iter().any(|known| known.key == *key) {
            self.errors.push(format!("seo content type `{key}` is declared twice"));
        } else if let Some(source) = &content_type.source
            && !source_identifiers_ok(source)
        {
            self.errors.push(format!(
                "seo content type `{key}` has a source with an invalid identifier"
            ));
        } else {
            self.content_types.push(content_type);
        }
        self
    }

    /// Declares a route (or `prefix*`) whose pages are `noindex, follow`.
    pub fn noindex_route(&mut self, pattern: &str) -> &mut Self {
        match RoutePattern::parse(pattern) {
            Ok(parsed) => {
                if !self.noindex_routes.contains(&parsed) {
                    self.noindex_routes.push(parsed);
                }
            }
            // WHY (PHP parity): a pattern matching every route is dropped with a warning, not a boot error.
            Err(PatternError::MatchesEverything(raw)) => {
                tracing::warn!(pattern = %raw, "ignoring a noindex route pattern that would match every page");
            }
            Err(PatternError::Empty) => self.errors.push("an empty noindex route pattern".to_string()),
        }
        self
    }

    /// Declares a query parameter that makes a listing a filtered page (`noindex, follow`).
    pub fn noindex_param(&mut self, name: &str) -> &mut Self {
        let name = name.trim();
        if name.is_empty() {
            self.errors.push("an empty noindex query parameter".to_string());
        } else if !self.noindex_params.iter().any(|known| known == name) {
            self.noindex_params.push(name.to_string());
        }
        self
    }

    /// Declares the `og:type` of a route (or `prefix*`).
    pub fn og_type(&mut self, pattern: &str, og_type: &str) -> &mut Self {
        match (RoutePattern::parse(pattern), is_og_type(og_type)) {
            (Ok(parsed), true) => self.og_types.push((parsed, og_type.to_string())),
            _ => self
                .errors
                .push(format!("og:type `{og_type}` for `{pattern}` is invalid")),
        }
        self
    }

    /// Adds a JSON-LD extension.
    pub fn jsonld_extender(&mut self, scope: JsonLdScope, extender: Arc<dyn JsonLdExtender>) -> &mut Self {
        self.extenders.push((scope, extender));
        self
    }

    /// Adds a product rating resolver.
    pub fn rating_resolver(&mut self, resolver: Arc<dyn ProductRatingResolver>) -> &mut Self {
        self.raters.push(resolver);
        self
    }

    /// Adds a sitemap source, switched off by `toggle_key` set to `0`.
    pub fn sitemap_source(
        &mut self,
        key: &str,
        label: &str,
        toggle_key: &str,
        source: Arc<dyn SitemapSource>,
    ) -> &mut Self {
        if !is_source_key(key) {
            self.errors
                .push(format!("sitemap source `{key}` must be 1-30 of a-z 0-9"));
        } else if self.sitemap_sources.iter().any(|known| known.key == key) {
            self.errors.push(format!("sitemap source `{key}` is declared twice"));
        } else {
            self.sitemap_sources.push(RegisteredSource {
                key: key.to_string(),
                label: label.to_string(),
                toggle_key: toggle_key.to_string(),
                source,
            });
        }
        self
    }

    /// Declares an address of the site (`cart`, `locale`), and everything below it, that no import or plugin may
    /// turn into a redirect: the routes of a crate that are not content pages, whatever their method.
    pub fn reserved_path(&mut self, path: &str) -> &mut Self {
        let path = path.trim_matches('/');
        if path.is_empty() {
            self.errors.push("an empty reserved path".to_string());
        } else if !self.reserved_paths.iter().any(|known| known == path) {
            self.reserved_paths.push(path.to_string());
        }
        self
    }

    /// Declares a plugin's redirect source (`[a-z0-9_-]{1,10}`, not a built-in one).
    pub fn redirect_source(&mut self, code: &str, label: &str) -> &mut Self {
        let valid = !code.is_empty()
            && code.len() <= 10
            && code
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            && !BUILT_IN_REDIRECT_SOURCES.contains(&code);
        if !valid || self.redirect_sources.iter().any(|(known, _)| known == code) {
            self.errors
                .push(format!("redirect source `{code}` is invalid or declared twice"));
        } else {
            self.redirect_sources.push((code.to_string(), label.to_string()));
        }
        self
    }

    /// Locks the declarations.
    ///
    /// # Errors
    ///
    /// Every refused declaration.
    pub fn lock(self) -> Result<SeoRegistry, Vec<String>> {
        if self.errors.is_empty() {
            Ok(SeoRegistry(Arc::new(self)))
        } else {
            Err(self.errors)
        }
    }
}

/// Whether every SQL identifier of a source is `[a-z0-9_]+` (they are written into audit queries).
fn source_identifiers_ok(source: &ContentSource) -> bool {
    let ok = |id: &str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    ok(source.table)
        && ok(source.foreign_key)
        && ok(source.name_column)
        && source.description_table.is_none_or(ok)
        && source.description_column.is_none_or(ok)
}

/// The locked SEO extension points.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
#[derive(Clone, Default)]
pub struct SeoRegistry(Arc<SeoExtensions>);

impl SeoRegistry {
    /// Content types, in declaration order.
    pub fn content_types(&self) -> &[ContentType] {
        &self.0.content_types
    }

    /// The content type `key`, when declared.
    pub fn content_type(&self, key: &str) -> Option<&ContentType> {
        self.0.content_types.iter().find(|known| known.key == key)
    }

    /// Noindex route patterns.
    pub fn noindex_routes(&self) -> &[RoutePattern] {
        &self.0.noindex_routes
    }

    /// Filter parameters.
    pub fn noindex_params(&self) -> &[String] {
        &self.0.noindex_params
    }

    /// `og:type` per route pattern.
    pub fn og_types(&self) -> &[(RoutePattern, String)] {
        &self.0.og_types
    }

    /// Extensions of `scope`, in declaration order.
    pub fn extenders(&self, scope: JsonLdScope) -> impl Iterator<Item = &Arc<dyn JsonLdExtender>> {
        self.0
            .extenders
            .iter()
            .filter(move |(known, _)| *known == scope)
            .map(|(_, extender)| extender)
    }

    /// Rating resolvers, in declaration order.
    pub fn rating_resolvers(&self) -> &[Arc<dyn ProductRatingResolver>] {
        &self.0.raters
    }

    /// Sitemap sources, in declaration order.
    pub fn sitemap_sources(&self) -> &[RegisteredSource] {
        &self.0.sitemap_sources
    }

    /// Whether `path` is a reserved address of the site, or below one.
    pub fn is_reserved_path(&self, path: &str) -> bool {
        let path = path.trim_start_matches('/');
        self.0.reserved_paths.iter().any(|reserved| {
            path.strip_prefix(reserved.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    /// Plugin redirect sources `(code, label)`.
    pub fn redirect_sources(&self) -> &[(String, String)] {
        &self.0.redirect_sources
    }
}

/// SEO extension points of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub fn seo_extensions(config: &mut Config) -> &mut SeoExtensions {
    if config.get::<SeoExtensions>().is_none() {
        config.set(SeoExtensions::default());
    }
    config
        .get_mut::<SeoExtensions>()
        .expect("seo extensions were inserted just above")
}

/// The locked registry of the running application (empty outside one).
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub async fn registry() -> SeoRegistry {
    laravel::resolve::<SeoRegistry>()
        .await
        .map(|registry| SeoRegistry::clone(&registry))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_type(key: &str) -> ContentType {
        ContentType {
            key: key.to_string(),
            label: "admin.seo.type_page".into(),
            route: Some("front.page.detail"),
            url: None,
            source: None,
        }
    }

    #[test]
    fn declarations_are_checked_when_locked() {
        let mut ok = SeoExtensions::default();
        ok.content_type(page_type("page"))
            .noindex_route("front.search")
            .noindex_route("*")
            .noindex_param("keyword")
            .noindex_param("keyword")
            .og_type("news.*", "article")
            .redirect_source("news", "News");
        let registry = ok.lock().expect("valid declarations");
        assert_eq!(registry.noindex_routes().len(), 1);
        assert_eq!(registry.noindex_params(), ["keyword"]);
        assert!(registry.content_type("page").is_some());

        let mut bad = SeoExtensions::default();
        bad.content_type(page_type("Page"))
            .content_type(page_type("p"))
            .content_type(page_type("p"))
            .og_type("x", "Bad")
            .redirect_source("auto", "x")
            .content_type(ContentType {
                source: Some(ContentSource {
                    table: "x; drop",
                    description_table: None,
                    foreign_key: "id",
                    name_column: "name",
                    description_column: None,
                    edit_path: None,
                }),
                ..page_type("q")
            });
        assert_eq!(bad.lock().err().map(|errors| errors.len()), Some(5));
    }
}
