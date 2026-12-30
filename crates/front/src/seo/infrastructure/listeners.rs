//! What SEO does after a content was saved or deleted (ADR-seo-url-lifecycle-events), on the queue so a failure
//! is retried and never breaks the save: the automatic 301 when the alias changed, the IndexNow announcement and
//! the refresh of the store's sitemap.
// @aidlc-unit seo
// @aidlc-story US-SEO-alias-auto-redirect
// @aidlc-story US-SEO-indexnow
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-seo-url-lifecycle-events

use gp247_core::admin_shell::application::store_info::StoreInfoChanged;
use gp247_core::kernel::StoreId;
use laravel::event::{Event, listener};

use super::jobs::SubmitIndexNow;
use crate::seo::application::events::SeoContentChanged;
use crate::seo::application::registry::registry;
use crate::seo::application::{content_meta, indexnow, sitemap, url_lifecycle};
use crate::storefront::application::cms;

/// Follows a content change: redirects, IndexNow, sitemap.
///
/// # Errors
///
/// Database failures (the queue retries).
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
#[listener(queued, name = "front.seo.content_change", tries = 3, backoff = [10.seconds(), 1.minutes()])]
pub async fn follow_content_change(event: Event<SeoContentChanged>) -> laravel::Result<()> {
    let store = StoreId::parse(&event.store)?;
    let Some(kind) = registry().await.content_type(&event.content_type).cloned() else {
        return Ok(());
    };
    let renamed = event
        .old_alias
        .as_deref()
        .filter(|old| !old.is_empty() && *old != event.alias);
    if !event.deleted {
        match (&event.old_alias, renamed) {
            (None, _) => url_lifecycle::content_created(&store, &event.content_type, &event.alias).await?,
            (Some(_), Some(old)) => {
                url_lifecycle::alias_changed(&store, &event.content_type, old, &event.alias).await?;
            }
            _ => {}
        }
    }
    if indexnow::enabled(&store).await {
        let mut urls = Vec::new();
        if let Some(old) = renamed {
            urls.extend(url_lifecycle::absolute_urls(&store, &kind, old).await);
        }
        if event.deleted || (event.active && !is_noindex(&store, &event).await) {
            urls.extend(url_lifecycle::absolute_urls(&store, &kind, &event.alias).await);
        }
        if !urls.is_empty() {
            SubmitIndexNow {
                store: event.store.clone(),
                urls,
            }
            .dispatch()
            .await?;
        }
    }
    sitemap::changed(&store).await;
    Ok(())
}

/// Writes a store's sitemap again when the addresses in it moved: a new domain, or a new default language.
///
/// # Errors
///
/// A malformed store id.
///
/// AI-DLC: unit seo · story US-SEO-004
// WHY not queued: it only moves a version and queues the rebuild, whose failures are its own.
#[listener]
pub async fn follow_store_change(event: Event<StoreInfoChanged>) -> laravel::Result<()> {
    if event
        .fields
        .iter()
        .any(|field| field == "domain" || field == "language")
    {
        sitemap::changed(&StoreId::parse(&event.store)?).await;
    }
    Ok(())
}

/// Whether the content is marked `noindex` (read in the store's language; the flag is the same in every language).
async fn is_noindex(store: &StoreId, event: &SeoContentChanged) -> bool {
    let lang = cms::store_language(store).await.unwrap_or_default();
    content_meta::read(&event.content_type, &event.id, &lang)
        .await
        .ok()
        .flatten()
        .is_some_and(|seo| seo.noindex)
}
