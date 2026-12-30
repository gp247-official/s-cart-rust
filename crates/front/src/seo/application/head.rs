//! The `<head>` of a storefront page — title, description, robots, canonical, Open Graph, Twitter, hreflang,
//! verification codes and JSON-LD — decided before rendering and handed to the template as the `seo` variable;
//! the layout only prints it (ADR-seo-head-resolution, PHP `MetaHead` + `SeoMeta`).
// @aidlc-unit seo
// @aidlc-story US-SEO-001
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-003
// @aidlc-story US-SEO-005
// @aidlc-story US-SEO-robots-meta
// @aidlc-story US-SEO-site-verification
// @aidlc-story US-SEO-content-meta
// @aidlc-story US-SEO-content-index-control
// @aidlc-story US-SEO-title-template
// @aidlc-story US-SEO-jsonld-extenders
// @aidlc-adr ADR-seo-head-resolution

use std::panic::{AssertUnwindSafe, catch_unwind};

use gp247_core::kernel::StoreId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::config::{FrontSeoConfig, SeoSettings, keys, scheme, settings};
use super::content_meta::{self, ContentSeo};
use super::registry::{JsonLdContext, JsonLdScope, SeoRegistry, registry};
use super::urls::localized_url_with;
use crate::seo::domain::canonical::{canonical_url, is_plain_first_page, listing_page};
use crate::seo::domain::jsonld::{self, Crumb, ProductFacts};
use crate::seo::domain::og::{DEFAULT_OG_TYPE, og_type_for, page_image};
use crate::seo::domain::robots::{content_directive, registry_directive};
use crate::seo::domain::title::apply_template;
use crate::seo::domain::verification::printable;
use crate::storefront::application::context::PreparedPage;

/// Hidden context key of the request facts the SEO middleware keeps for the head.
pub const REQUEST_CONTEXT_KEY: &str = "gp247.seo.request";

/// Request facts the head needs, kept by the SEO middleware.
///
/// AI-DLC: unit seo · story US-SEO-002
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeoRequest {
    /// Path as received (before the suffix and language were taken off).
    #[serde(default)]
    pub path: String,
    /// Query parameters as received.
    pub query: Vec<(String, String)>,
    /// Language given by the URL, when any.
    pub url_locale: Option<String>,
}

/// The request facts of the current request (none outside the SEO middleware).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn current_request() -> SeoRequest {
    laravel::context::get_hidden::<SeoRequest>(REQUEST_CONTEXT_KEY).unwrap_or_default()
}

/// What a handler says about its page.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Debug, Clone, Default)]
pub struct SeoPage {
    /// Route name (`product.detail`), matched against the noindex and `og:type` registries.
    pub route: &'static str,
    /// Route URL without language or suffix.
    pub url: String,
    /// Whether the public URL carries the suffix.
    pub suffixed: bool,
    /// Whether the page exists in every language (hreflang alternates); not for the home page.
    pub localized: bool,
    /// Title before the template.
    pub title: String,
    /// Description.
    pub description: Option<String>,
    /// Keywords.
    pub keyword: Option<String>,
    /// Absolute URL of the page's own image.
    pub image: Option<String>,
    /// Content shown: `(type, id)`.
    pub subject: Option<(String, String)>,
    /// Breadcrumb steps, absolute URLs.
    pub breadcrumbs: Vec<Crumb>,
    /// The product of a product page, with its id.
    pub product: Option<(String, ProductFacts)>,
    /// Further JSON-LD blocks.
    pub jsonld: Vec<Map<String, Value>>,
    /// Robots directive forced by the handler.
    pub robots: Option<String>,
    /// Canonical URL forced by the handler.
    pub canonical: Option<String>,
    /// `og:type` forced by the handler.
    pub og_type: Option<String>,
}

impl SeoPage {
    /// A page of route `route` at route URL `url`, titled `title`.
    pub fn new(route: &'static str, url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            route,
            url: url.into(),
            title: title.into(),
            localized: true,
            ..Self::default()
        }
    }
}

/// An `hreflang` alternate.
///
/// AI-DLC: unit seo · story US-SEO-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alternate {
    /// Language code or `x-default`.
    pub hreflang: String,
    /// URL.
    pub href: String,
}

/// Open Graph values.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OpenGraph {
    /// `og:type`.
    #[serde(rename = "type")]
    pub kind: String,
    /// `og:title`.
    pub title: String,
    /// `og:description`.
    pub description: Option<String>,
    /// `og:url` (the canonical URL).
    pub url: String,
    /// `og:image`.
    pub image: Option<String>,
}

/// Twitter card values.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TwitterCard {
    /// `twitter:card`.
    pub card: String,
    /// `twitter:title`.
    pub title: String,
    /// `twitter:description`.
    pub description: Option<String>,
    /// `twitter:image` (only the page's own image).
    pub image: Option<String>,
}

/// Search engine verification tokens.
///
/// AI-DLC: unit seo · story US-SEO-site-verification
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Verification {
    /// `google-site-verification`.
    pub google: Option<String>,
    /// `msvalidate.01`.
    pub bing: Option<String>,
}

/// The `seo` variable of the data map.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SeoHead {
    /// `<title>`.
    pub title: String,
    /// Meta description (absent → no tag).
    pub description: Option<String>,
    /// Meta keywords.
    pub keywords: Option<String>,
    /// Meta robots (absent → no tag).
    pub robots: Option<String>,
    /// Canonical URL.
    pub canonical: String,
    /// Open Graph.
    pub og: OpenGraph,
    /// Twitter card.
    pub twitter: TwitterCard,
    /// hreflang alternates, `x-default` last.
    pub alternates: Vec<Alternate>,
    /// Verification tokens.
    pub verification: Verification,
    /// JSON-LD blocks.
    pub jsonld: Vec<Value>,
}

/// The store as the head uses it.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreFacts {
    /// Store id.
    pub id: StoreId,
    /// Name.
    pub name: String,
    /// Home URL.
    pub home_url: String,
    /// Absolute logo URL.
    pub logo: Option<String>,
    /// Absolute share image URL.
    pub og_image: Option<String>,
    /// Default language.
    pub default_language: String,
}

impl Default for StoreFacts {
    fn default() -> Self {
        Self {
            id: StoreId::root(),
            name: String::new(),
            home_url: "/".to_string(),
            logo: None,
            og_image: None,
            default_language: String::new(),
        }
    }
}

/// Everything [`compose`] reads.
///
/// AI-DLC: unit seo · story US-SEO-001
#[derive(Clone, Default)]
pub struct HeadInputs {
    /// The page.
    pub page: SeoPage,
    /// The request.
    pub request: SeoRequest,
    /// Language of the page.
    pub locale: String,
    /// Active languages.
    pub languages: Vec<String>,
    /// URL scheme (language segment, suffix).
    pub scheme: FrontSeoConfig,
    /// The store.
    pub store: StoreFacts,
    /// Settings of the store.
    pub settings: SeoSettings,
    /// Content SEO of the subject.
    pub content: Option<ContentSeo>,
    /// Registries.
    pub registry: SeoRegistry,
    /// Rating of the product, when a resolver answered.
    pub rating: Option<Map<String, Value>>,
}

/// The head of `page` for the current request.
///
/// AI-DLC: unit seo · story US-SEO-001
pub async fn head(prepared: &PreparedPage, page: SeoPage) -> SeoHead {
    let registry = registry().await;
    let settings = settings(&prepared.store).await;
    let locale = prepared.locale.as_str().to_string();
    let content = match &page.subject {
        Some((kind, id)) => content_meta::read(kind, id, &locale).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "content seo unavailable; the page uses its own values");
            None
        }),
        None => None,
    };
    let rating = match (&page.product, settings.on_unless_zero(keys::JSONLD_ENABLED)) {
        (Some((id, _)), true) => product_rating(&registry, id, &prepared.store).await,
        _ => None,
    };
    let profile = &prepared.content.profile;
    let inputs = HeadInputs {
        page,
        request: current_request(),
        locale,
        languages: prepared.common.languages.iter().map(|l| l.code.clone()).collect(),
        scheme: scheme(),
        store: StoreFacts {
            id: prepared.store.clone(),
            name: profile.name.clone(),
            home_url: absolute("/").unwrap_or_else(|| "/".to_string()),
            logo: absolute(&profile.logo),
            og_image: absolute(&profile.og_image),
            default_language: profile.language.clone(),
        },
        settings,
        content,
        registry,
        rating,
    };
    compose(&inputs)
}

/// An absolute URL for a stored path (`/data/x.png` → `https://host/data/x.png`); `None` when blank.
///
/// AI-DLC: unit seo · story US-SEO-001
pub fn absolute(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    if path.starts_with("http://") || path.starts_with("https://") {
        return Some(path.to_string());
    }
    let path = if path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    };
    if laravel::context::Context::current().is_none() {
        return Some(path);
    }
    Some(laravel::url::to(&path))
}

/// First rating a resolver gives; failures are reported and skipped.
async fn product_rating(registry: &SeoRegistry, product_id: &str, store: &StoreId) -> Option<Map<String, Value>> {
    for resolver in registry.rating_resolvers() {
        match resolver.rating(product_id, store).await {
            Ok(Some(rating)) => {
                if let Some(block) = jsonld::rating(rating.value, rating.count, rating.best) {
                    return Some(block);
                }
            }
            Ok(None) => {}
            Err(error) => laravel::report(error),
        }
    }
    None
}

/// The head from its inputs (no I/O).
///
/// AI-DLC: unit seo · story US-SEO-001
pub fn compose(inputs: &HeadInputs) -> SeoHead {
    let page = &inputs.page;
    let content = inputs.content.as_ref();
    let site = inputs.store.name.as_str();
    let query = &inputs.request.query;
    let filter_params = inputs.registry.noindex_params();

    let content_type = page.subject.as_ref().map(|(kind, _)| kind.as_str());
    let page_title = Some(page.title.trim()).filter(|t| !t.is_empty()).unwrap_or(site);
    let title = content.and_then(|c| c.title.clone()).unwrap_or_else(|| {
        let type_template = content_type
            .map(|kind| inputs.settings.title_template(kind))
            .unwrap_or_default();
        apply_template(
            page_title,
            &type_template,
            &inputs.settings.title_template("default"),
            site,
        )
    });
    let description = content
        .and_then(|c| c.description.clone())
        .or_else(|| non_blank(page.description.as_deref()));
    let keywords = non_blank(page.keyword.as_deref());

    let own_image = content
        .and_then(|c| c.og_image.as_deref())
        .and_then(absolute_or_none)
        .or_else(|| page_image(page.image.as_deref()).map(str::to_string));
    let og_image = own_image.clone().or_else(|| inputs.store.og_image.clone());

    let page_url = localized_url_with(&inputs.scheme, &page.url, Some(&inputs.locale), page.suffixed);
    let self_canonical = canonical_url(&page_url, query);
    let own_canonical = (page.canonical.is_none() && is_plain_first_page(query, filter_params))
        .then(|| content.and_then(|c| c.canonical.clone()))
        .flatten();
    let canonical = non_blank(page.canonical.as_deref())
        .or_else(|| own_canonical.clone())
        .unwrap_or_else(|| self_canonical.clone());

    let robots = non_blank(page.robots.as_deref()).or_else(|| {
        let registry_answer =
            registry_directive(Some(page.route), query, inputs.registry.noindex_routes(), filter_params);
        content_directive(content.map(ContentSeo::robots_flags), registry_answer)
    });
    let noindex = robots
        .as_deref()
        .is_some_and(|r| r.to_ascii_lowercase().contains("noindex"));
    let alternates = if noindex || own_canonical.as_ref().is_some_and(|c| *c != self_canonical) {
        Vec::new()
    } else {
        alternates(inputs, page)
    };
    let og_type = non_blank(page.og_type.as_deref())
        .or_else(|| og_type_for(Some(page.route), inputs.registry.og_types()).map(str::to_string))
        .unwrap_or_else(|| DEFAULT_OG_TYPE.to_string());

    SeoHead {
        og: OpenGraph {
            kind: og_type,
            title: title.clone(),
            description: description.clone(),
            url: canonical.clone(),
            image: og_image,
        },
        twitter: TwitterCard {
            card: "summary_large_image".to_string(),
            title: title.clone(),
            description: description.clone(),
            image: own_image,
        },
        verification: Verification {
            google: printable(&inputs.settings.text(keys::VERIFY_GOOGLE)),
            bing: printable(&inputs.settings.text(keys::VERIFY_BING)),
        },
        jsonld: jsonld_blocks(inputs, &canonical),
        title,
        description,
        keywords,
        robots,
        canonical,
        alternates,
    }
}

/// hreflang alternates: every active language plus `x-default` (the store's language), when URLs carry the
/// language, the page exists per language and more than one language is active.
fn alternates(inputs: &HeadInputs, page: &SeoPage) -> Vec<Alternate> {
    if !inputs.scheme.lang_in_url || !page.localized || inputs.languages.len() < 2 {
        return Vec::new();
    }
    let later_page = listing_page(&inputs.request.query)
        .map(|n| format!("?page={n}"))
        .unwrap_or_default();
    let url_in = |lang: &str| {
        format!(
            "{}{later_page}",
            localized_url_with(&inputs.scheme, &page.url, Some(lang), page.suffixed)
        )
    };
    let mut out: Vec<Alternate> = inputs
        .languages
        .iter()
        .map(|lang| Alternate {
            hreflang: lang.clone(),
            href: url_in(lang),
        })
        .collect();
    let default = if inputs.languages.contains(&inputs.store.default_language) {
        inputs.store.default_language.clone()
    } else {
        inputs.languages[0].clone()
    };
    out.push(Alternate {
        hreflang: "x-default".to_string(),
        href: url_in(&default),
    });
    out
}

/// JSON-LD blocks of the page (none when switched off).
fn jsonld_blocks(inputs: &HeadInputs, canonical: &str) -> Vec<Value> {
    if !inputs.settings.on_unless_zero(keys::JSONLD_ENABLED) {
        return Vec::new();
    }
    let registry = &inputs.registry;
    let store = &inputs.store;
    let mut blocks = Vec::new();
    let mut organization = jsonld::organization(&store.name, &store.home_url, store.logo.as_deref());
    let org_context = JsonLdContext {
        store: store.id.clone(),
        product_id: None,
        price: None,
        currency: None,
        url: store.home_url.clone(),
    };
    run_extenders(registry, JsonLdScope::Organization, &org_context, &mut organization);
    blocks.push(Value::Object(organization));
    if let Some((product_id, facts)) = &inputs.page.product {
        let facts = ProductFacts {
            url: canonical.to_string(),
            ..facts.clone()
        };
        let mut product = jsonld::product(&facts, inputs.rating.clone());
        let context = JsonLdContext {
            store: store.id.clone(),
            product_id: Some(product_id.clone()),
            price: Some(facts.price.clone()).filter(|price| !price.is_empty()),
            currency: Some(facts.currency.clone()),
            url: canonical.to_string(),
        };
        run_extenders(registry, JsonLdScope::Product, &context, &mut product);
        if let Some(Value::Object(offer)) = product.get_mut("offers") {
            run_extenders(registry, JsonLdScope::Offer, &context, offer);
        }
        blocks.push(Value::Object(product));
    }
    if let Some(breadcrumb) = jsonld::breadcrumb(&inputs.page.breadcrumbs) {
        blocks.push(Value::Object(breadcrumb));
    }
    blocks.extend(inputs.page.jsonld.iter().cloned().map(Value::Object));
    blocks
}

/// Adds the fields of every extension of `scope`; a failing or panicking extension is reported and skipped.
fn run_extenders(registry: &SeoRegistry, scope: JsonLdScope, context: &JsonLdContext, block: &mut Map<String, Value>) {
    for extender in registry.extenders(scope) {
        match catch_unwind(AssertUnwindSafe(|| extender.fields(context))) {
            Ok(Ok(fields)) => {
                jsonld::extend(block, fields);
            }
            Ok(Err(error)) => laravel::report(error),
            Err(_) => tracing::error!(
                ?scope,
                "a JSON-LD extension panicked; the page renders without its fields"
            ),
        }
    }
}

/// `value` trimmed, unless blank.
fn non_blank(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

/// An already absolute content image (`http(s)://…`) or a stored path made absolute.
fn absolute_or_none(image: &str) -> Option<String> {
    page_image(Some(image)).and_then(absolute)
}

#[cfg(test)]
mod tests;
