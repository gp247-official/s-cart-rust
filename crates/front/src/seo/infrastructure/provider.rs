//! Wiring of the seo Unit into the front provider: the front's own SEO declarations, the lock of the registry, the
//! global storefront middleware and the boot check.
// @aidlc-unit seo
// @aidlc-story US-SEO-content-type-registry
// @aidlc-story US-SEO-robots-meta
// @aidlc-adr ADR-seo-extension-registries
// @aidlc-adr ADR-seo-url-scheme

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::{Container, Registrar};

use gp247_core::admin_shell::application::cache_actions::{CacheAction, cache_action};
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::system_cli::application::health_checks::health_checks;

use super::admin_routes;
use super::checks::SeoAuditCheck;
use super::jobs::audit_every_store;
use super::middleware::storefront_url;
use crate::seo::application::redirects::RedirectDirectory;
use crate::seo::application::registry::{ContentSource, ContentType, SeoExtensions, seo_extensions};
use crate::seo::application::sitemap_pages::PageSitemap;
use crate::seo::application::{not_found_log, sitemap};

/// Why the application refused to start: a crate declared invalid SEO extensions.
#[derive(Debug, thiserror::Error)]
#[error("seo extensions are invalid: {0}")]
pub struct InvalidSeoExtensions(String);

/// Name of the weekly task checking every store's SEO.
pub const AUDIT_TASK: &str = "gp247-seo-weekly-audit";

/// Name of the daily task removing old 404 log rows.
pub const PRUNE_TASK: &str = "gp247-seo-prune-404-log";

/// Addresses of the storefront that are not content pages.
const RESERVED_PATHS: [&str; 4] = ["locale", "sitemap.xml", "sitemap.css", "robots.txt"];

/// Outcome of locking the registry, checked in `boot`.
struct RegistryOutcome(Option<String>);

/// Declares the front's own SEO: CMS pages as a content type, the search page and its keyword as noindex.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub fn config(config: &mut Config) {
    let seo = seo_extensions(config);
    for path in RESERVED_PATHS {
        seo.reserved_path(path);
    }
    seo.content_type(ContentType {
        key: "page".to_string(),
        label: "admin.seo.type_page".to_string(),
        route: Some("front.page.detail"),
        url: Some(Arc::new(|alias: &str| {
            crate::storefront::infrastructure::routes::page_url(alias)
        })),
        source: Some(ContentSource {
            table: "gp247_front_page",
            description_table: Some("gp247_front_page_description"),
            foreign_key: "page_id",
            name_column: "name",
            description_column: Some("description"),
            edit_path: Some("page?edit={id}"),
        }),
    })
    .noindex_route("front.search")
    .noindex_param("keyword")
    .sitemap_source(
        "pages",
        "admin.seo.sitemap_include_pages",
        "seo.sitemap_include_pages",
        Arc::new(PageSitemap),
    );
    health_checks(config).add(Arc::new(SeoAuditCheck));
    cache_action(
        config,
        CacheAction {
            key: "sitemap",
            label: "admin.cache.action_sitemap",
            hint: "admin.cache.action_sitemap_hint",
            order: 20,
            run: || Box::pin(async { sitemap::bump_all().await.map(drop) }),
        },
    );
    if config.section::<CoreConfig>().routes_enabled {
        admin_routes::declare(config);
    }
}

/// Locks the SEO declarations of every crate and appends the storefront middleware.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub fn register(app: &mut Registrar) {
    let declared = app.config().get::<SeoExtensions>().cloned().unwrap_or_default();
    match declared.lock() {
        Ok(registry) => {
            app.instance(registry);
            app.instance(RegistryOutcome(None));
        }
        Err(errors) => {
            app.instance(RegistryOutcome(Some(errors.join("; "))));
        }
    }
    app.singleton(async |_| Ok(RedirectDirectory::default()));
    app.middleware().append(storefront_url);
    let admin_enabled = app.config().section::<CoreConfig>().routes_enabled;
    admin_routes::mount(app, admin_enabled);
    app.schedule()
        .call(|| async {
            if let Err(error) = audit_every_store().await {
                tracing::warn!(%error, "weekly SEO check could not be queued");
            }
        })
        .name(AUDIT_TASK)
        .weekly()
        .on_one_runner();
    app.schedule()
        .call(|| async {
            match not_found_log::prune().await {
                Ok(removed) if removed > 0 => tracing::info!(removed, "old 404 log rows removed"),
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, "404 log pruning failed"),
            }
        })
        .name(PRUNE_TASK)
        .daily()
        .on_one_runner();
}

/// Stops the application when the SEO declarations could not be locked.
///
/// # Errors
///
/// [`InvalidSeoExtensions`] listing every problem.
///
/// AI-DLC: unit seo · story US-SEO-content-type-registry
pub async fn boot(app: &Container) -> laravel::Result<()> {
    match &app.resolve::<RegistryOutcome>().await?.0 {
        Some(message) => Err(InvalidSeoExtensions(message.clone()).into()),
        None => Ok(()),
    }
}
