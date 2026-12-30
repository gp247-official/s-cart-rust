//! Keeps old addresses alive when a content moves (PHP `SeoUrlLifecycle`): the automatic 301 on an alias change,
//! and the redirects packages and plugins ask for — from another platform's old address, or under a plugin's own
//! source — with the reasons they are refused. An existing redirect is never overwritten.
// @aidlc-unit seo
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-legacy-path-redirect
// @aidlc-story US-SEO-plugin-redirect-source
// @aidlc-adr ADR-seo-url-lifecycle-events

use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

use super::config::{FrontSeoConfig, keys, scheme, settings};
use super::redirects::{release_path, write_redirect};
use super::registry::{BUILT_IN_REDIRECT_SOURCES, ContentType, registry};
use super::urls::{localized_url_with, rebase, store_base_url};
use crate::frontend_template_dev::application::render::ThemeEngine;
use crate::frontend_template_dev::application::routes::RouteArgs;
use crate::seo::domain::indexnow::key_of_file;
use crate::seo::domain::legacy_path::{Owner, Reason, inspect};
use crate::seo::domain::path::normalize_path;
use crate::seo::domain::sitemap_plan::is_sitemap_child;
use crate::seo::domain::url_scheme::{is_storefront_path, split_origin, strip};
use crate::storefront::application::cms;

/// Source of redirects written for an alias change.
pub const SOURCE_AUTO: &str = "auto";
/// Source of redirects written for an import.
pub const SOURCE_IMPORT: &str = "import";
/// Alias used to learn the shape of a content type's address.
const PROBE_ALIAS: &str = "gp247-seo-probe-alias";

/// Path part of `url` (no origin, no query).
fn path_of(url: &str) -> String {
    let (_, rest) = split_origin(url);
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty() {
        "/".to_string()
    } else {
        path.to_string()
    }
}

/// Languages addresses exist in: every active language when it is part of URLs, else one unnamed language.
async fn url_languages(scheme: &FrontSeoConfig) -> Vec<Option<String>> {
    if !scheme.lang_in_url {
        return vec![None];
    }
    match cms::languages().await {
        Ok(languages) if !languages.is_empty() => languages.into_iter().map(|language| Some(language.code)).collect(),
        _ => vec![None],
    }
}

/// Public paths of the content `alias` of `content_type`, one per URL language (`None`: the language is not in
/// the URL); empty when the type has no public address.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn paths_for(content_type: &ContentType, alias: &str) -> Vec<(Option<String>, String)> {
    let Some(url) = content_type.url.as_ref().and_then(|build| build(alias)) else {
        return Vec::new();
    };
    if alias.is_empty() {
        return Vec::new();
    }
    let scheme = scheme();
    url_languages(&scheme)
        .await
        .into_iter()
        .map(|lang| {
            let path = path_of(&localized_url_with(&scheme, &url, lang.as_deref(), true));
            (lang, path)
        })
        .collect()
}

/// Absolute URLs of the content on the store's own domain, with the language each one carries (`None`: the same
/// address for every language).
///
/// AI-DLC: unit seo · story US-SEO-content-meta
pub async fn urls_by_language(
    store: &StoreId,
    content_type: &ContentType,
    alias: &str,
) -> Vec<(Option<String>, String)> {
    let Ok(base) = store_base_url(store).await else {
        return Vec::new();
    };
    paths_for(content_type, alias)
        .await
        .into_iter()
        .map(|(lang, path)| (lang, rebase(&path, &base)))
        .collect()
}

/// Absolute URLs of the content on the store's own domain (every URL language), for IndexNow.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn absolute_urls(store: &StoreId, content_type: &ContentType, alias: &str) -> Vec<String> {
    urls_by_language(store, content_type, alias)
        .await
        .into_iter()
        .map(|(_, url)| url)
        .collect()
}

/// Whether the store writes a 301 by itself when an alias changes (on unless switched off).
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn auto_redirect_enabled(store: &StoreId) -> bool {
    settings(store).await.on_unless_zero(keys::AUTO_REDIRECT)
}

/// Redirects every old address of a content to its new one after its alias changed from `old_alias` to
/// `new_alias`; returns how many redirects were written.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn alias_changed(
    store: &StoreId,
    content_type: &str,
    old_alias: &str,
    new_alias: &str,
) -> laravel::Result<usize> {
    if old_alias.is_empty() || old_alias == new_alias || !auto_redirect_enabled(store).await {
        return Ok(0);
    }
    let Some(kind) = registry().await.content_type(content_type).cloned() else {
        return Ok(0);
    };
    let old_paths = paths_for(&kind, old_alias).await;
    let new_paths = paths_for(&kind, new_alias).await;
    let mut written = 0;
    for (lang, old_path) in &old_paths {
        let Some((_, new_path)) = new_paths.iter().find(|(other, _)| other == lang) else {
            continue;
        };
        if write_redirect(store, old_path, new_path, SOURCE_AUTO).await?.is_some() {
            written += 1;
        }
    }
    Ok(written)
}

/// A new content took `alias`: redirects starting at its addresses are switched off (the content wins).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn content_created(store: &StoreId, content_type: &str, alias: &str) -> laravel::Result<()> {
    if !auto_redirect_enabled(store).await {
        return Ok(());
    }
    let Some(kind) = registry().await.content_type(content_type).cloned() else {
        return Ok(());
    };
    for (_, path) in paths_for(&kind, alias).await {
        release_path(store, &path).await?;
    }
    Ok(())
}

/// The content's address in the store's language (or the first URL language): the target of plugin redirects.
async fn target_path(store: &StoreId, content_type: &str, alias: &str) -> Option<String> {
    let kind = registry().await.content_type(content_type).cloned()?;
    let paths = paths_for(&kind, alias).await;
    let store_language = cms::store_language(store).await.unwrap_or_default();
    paths
        .iter()
        .find(|(lang, _)| lang.as_deref() == Some(store_language.as_str()))
        .or_else(|| paths.first())
        .map(|(_, path)| path.clone())
}

/// Who answers at `path` in `store` today: a content of a declared type, a fixed page of the site, or nobody.
async fn owner_of(store: &StoreId, path: &str) -> laravel::Result<Owner> {
    let scheme = scheme();
    let languages: Vec<String> = cms::languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    let route_path = strip(path, scheme.lang_in_url, &languages, &scheme.suffix).path;
    let admin = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let seo = registry().await;
    if route_path == "/"
        || !is_storefront_path(&route_path, &admin)
        || seo.is_reserved_path(&route_path)
        || is_root_file(route_path.trim_start_matches('/'))
    {
        return Ok(Owner::Reserved);
    }
    for kind in seo.content_types() {
        let (Some(build), Some(source)) = (&kind.url, &kind.source) else {
            continue;
        };
        let Some(template) = build(PROBE_ALIAS).map(|url| path_of(&url)) else {
            continue;
        };
        let Some((prefix, suffix)) = template.split_once(PROBE_ALIAS) else {
            continue;
        };
        let Some(alias) = route_path
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
        else {
            continue;
        };
        if alias.is_empty() || alias.contains('/') {
            continue;
        }
        let found = db::table(source.table)
            .filter(col("store_id").eq(store.as_str().to_string()) & col("alias").eq(alias.to_string()))
            .pluck::<String>("alias")
            .await?;
        if !found.is_empty() {
            return Ok(Owner::Content);
        }
    }
    if is_fixed_page(&route_path).await {
        return Ok(Owner::Reserved);
    }
    Ok(Owner::Free)
}

/// Whether `name` is a file the site answers at its root: a part of the sitemap or an IndexNow key.
fn is_root_file(name: &str) -> bool {
    is_sitemap_child(name) || key_of_file(name).is_some()
}

/// Whether `route_path` is the address of a page published to templates without arguments (cart, search, lists).
async fn is_fixed_page(route_path: &str) -> bool {
    let Ok(engine) = laravel::resolve::<ThemeEngine>().await else {
        return false;
    };
    let scheme = scheme();
    let languages: Vec<String> = cms::languages()
        .await
        .map(|languages| languages.into_iter().map(|language| language.code).collect())
        .unwrap_or_default();
    let wanted = normalize_path(route_path);
    let routes = &engine.extensions().routes;
    // WHY: routes that need an argument (a product's alias) answer with an empty one here; only argument-free pages
    // give a real address, and those are the fixed pages.
    routes
        .names()
        .filter_map(|name| routes.url(name, &RouteArgs::default()).ok())
        .any(|url| {
            let path = strip(&path_of(&url), scheme.lang_in_url, &languages, &scheme.suffix).path;
            wanted != "/" && normalize_path(&path) == wanted
        })
}

/// The redirect of `store` starting exactly at `from`: `(id, active, code, to)`.
async fn existing_row(store: &StoreId, from: &str) -> laravel::Result<Option<(i64, bool, u16, String)>> {
    #[derive(db::FromRow)]
    struct Row {
        id: i64,
        status: i32,
        code: i32,
        to: String,
    }
    let store = store.as_str();
    let rows = db::query!(
        "SELECT id::int8 AS id, status::int4 AS status, code::int4 AS code, \"to\"
         FROM gp247_front_redirects WHERE store_id = {store} AND \"from\" = {from} LIMIT 1"
    )
    .select_as::<Row>()
    .await?;
    Ok(rows.into_iter().next().map(|row| {
        let code = u16::try_from(row.code).unwrap_or(0);
        (row.id, row.status == 1, code, row.to)
    }))
}

/// The outcome of a check: the reason, the normalised source, the target and the row already there.
struct Inspection {
    reason: Reason,
    from: String,
    to: Option<String>,
    existing: Option<i64>,
}

/// Runs the legacy-path rules for `legacy → content`.
async fn inspection(store: &StoreId, legacy: &str, content_type: &str, alias: &str) -> laravel::Result<Inspection> {
    let to = target_path(store, content_type, alias).await;
    let (first_pass, from) = inspect(legacy, to.as_deref(), Owner::Free, None);
    if first_pass != Reason::Ok {
        return Ok(Inspection {
            reason: first_pass,
            from,
            to,
            existing: None,
        });
    }
    let owner = owner_of(store, &from).await?;
    let row = existing_row(store, &from).await?;
    let existing = row.as_ref().map(|(id, _, _, _)| *id);
    let (reason, from) = inspect(
        legacy,
        to.as_deref(),
        owner,
        row.as_ref().map(|(_, active, code, to)| (*active, *code, to.as_str())),
    );
    Ok(Inspection {
        reason,
        from,
        to,
        existing,
    })
}

/// Whether a redirect from `legacy` (an address of another platform) to the content may be written; writes nothing.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
pub async fn check_legacy_path(
    store: &StoreId,
    legacy: &str,
    content_type: &str,
    alias: &str,
) -> laravel::Result<Reason> {
    Ok(inspection(store, legacy, content_type, alias).await?.reason)
}

/// Writes the redirect `legacy → content` with source `import` (independent of the automatic-redirect switch);
/// the id of the redirect, or `None` when the rules refuse it. Writing twice is harmless.
///
/// # Errors
///
/// Database failures (given to the caller, as an import must know).
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
pub async fn redirect_legacy_path(
    store: &StoreId,
    legacy: &str,
    content_type: &str,
    alias: &str,
) -> laravel::Result<Option<i64>> {
    let found = inspection(store, legacy, content_type, alias).await?;
    match (found.reason, found.to) {
        (Reason::Ok | Reason::AlreadyRedirected, Some(to)) => {
            write_redirect(store, &found.from, &to, SOURCE_IMPORT).await
        }
        _ => Ok(None),
    }
}

/// Removes an imported redirect when it is still the one the import wrote: source `import`, target unchanged,
/// created at or after `created_since` (`YYYY-MM-DD HH:MM:SS`).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-legacy-path-redirect
pub async fn remove_imported_redirect(
    store: &StoreId,
    id: i64,
    expected_to: &str,
    created_since: &str,
) -> laravel::Result<bool> {
    let store_id = store.as_str();
    let removed = db::query!(
        "DELETE FROM gp247_front_redirects
         WHERE id = {id} AND store_id = {store_id} AND source = 'import' AND \"to\" = {expected_to}
           AND created_at >= {created_since}::timestamp"
    )
    .delete()
    .await?;
    if removed > 0
        && let Ok(directory) = laravel::resolve::<super::redirects::RedirectDirectory>().await
    {
        directory.changed(store).await;
    }
    Ok(removed > 0)
}

/// Whether `source` is a plugin redirect source somebody registered.
async fn is_registered_source(source: &str) -> bool {
    !BUILT_IN_REDIRECT_SOURCES.contains(&source)
        && registry()
            .await
            .redirect_sources()
            .iter()
            .any(|(code, _)| code == source)
}

/// Whether a redirect `from → content` may be written under plugin source `source`; writes nothing.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-plugin-redirect-source
pub async fn check_content_redirect(
    store: &StoreId,
    from: &str,
    content_type: &str,
    alias: &str,
    source: &str,
) -> laravel::Result<Reason> {
    if !is_registered_source(source).await {
        return Ok(Reason::UnknownSource);
    }
    check_legacy_path(store, from, content_type, alias).await
}

/// Writes the redirect `from → content` under plugin source `source`; an identical redirect already there is
/// returned untouched; `None` when the rules refuse it or the source is not registered.
///
/// # Errors
///
/// Database failures (given to the caller).
///
/// AI-DLC: unit seo · story US-SEO-plugin-redirect-source
pub async fn redirect_to_content(
    store: &StoreId,
    from: &str,
    content_type: &str,
    alias: &str,
    source: &str,
) -> laravel::Result<Option<i64>> {
    if !is_registered_source(source).await {
        tracing::warn!(source, "redirect refused: the source is not registered");
        return Ok(None);
    }
    let found = inspection(store, from, content_type, alias).await?;
    match (found.reason, found.to) {
        (Reason::AlreadyRedirected, _) => Ok(found.existing),
        (Reason::Ok, Some(to)) => write_redirect(store, &found.from, &to, source).await,
        _ => Ok(None),
    }
}
