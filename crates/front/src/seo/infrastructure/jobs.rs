//! Background work of the seo Unit: rebuilding a store's sitemap after a change (debounced per store, so a burst of
//! edits rebuilds once — ADR-seo-sitemap-build).
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-indexnow
// @aidlc-story US-SEO-audit
// @aidlc-adr ADR-seo-sitemap-build

use gp247_core::kernel::StoreId;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};

use crate::seo::application::sitemap::build_all;
use crate::seo::domain::audit::AuditRun;

/// Writes every sitemap file of a store for its current version.
///
/// AI-DLC: unit seo · story US-SEO-004
#[derive(Debug, Clone, Queueable)]
pub struct BuildSitemap {
    /// Store id.
    pub store: String,
}

impl BuildSitemap {
    /// The job for `store`.
    pub fn for_store(store: &StoreId) -> Self {
        Self {
            store: store.as_str().to_string(),
        }
    }
}

#[job(name = "front.seo.sitemap", debounce_for = 30.seconds(), max_wait = 5.minutes(), tries = 3, backoff = [30.seconds()])]
impl BuildSitemap {
    fn debounce_id(&self) -> String {
        self.store.clone()
    }

    async fn handle(self) -> laravel::Result<()> {
        let store = StoreId::parse(&self.store)?;
        build_all(&store).await
    }
}

/// Tells IndexNow which addresses of a store changed.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
#[derive(Debug, Clone, Queueable)]
pub struct SubmitIndexNow {
    /// Store id.
    pub store: String,
    /// Absolute URLs on the store's domain.
    pub urls: Vec<String>,
}

#[job(name = "front.seo.indexnow", tries = 2, backoff = [30.seconds()])]
impl SubmitIndexNow {
    async fn handle(self) -> laravel::Result<()> {
        let store = StoreId::parse(&self.store)?;
        crate::seo::application::indexnow::submit(&store, &self.urls).await;
        Ok(())
    }
}

/// Cache flag of a check of `store` that a worker is running.
fn running_key(store: &StoreId) -> String {
    format!("gp247:seo:audit:running:{}", store.as_str())
}

/// Runs the SEO check of a store and keeps its result (ADR-seo-audit-and-health).
///
/// AI-DLC: unit seo · story US-SEO-audit
#[derive(Debug, Clone, Queueable)]
pub struct RunSeoAudit {
    /// Store id.
    pub store: String,
}

impl RunSeoAudit {
    /// The job for `store`.
    pub fn for_store(store: &StoreId) -> Self {
        Self {
            store: store.as_str().to_string(),
        }
    }
}

#[job(name = "front.seo.audit", tries = 1, timeout = 2.minutes())]
impl RunSeoAudit {
    async fn handle(self) -> laravel::Result<()> {
        let store = StoreId::parse(&self.store)?;
        laravel::cache::forget(&queued_key(&store)).await?;
        // A second dispatch while one runs is dropped: the result is the same.
        audit_alone(&store).await.map(|_| ())
    }
}

/// Runs the check of `store` unless one is running already, whoever asked for it; `None` then. A check reads every content of the store,
/// so there is never more than one at a time.
///
/// # Errors
///
/// Cache or database failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn audit_alone(store: &StoreId) -> laravel::Result<Option<AuditRun>> {
    let key = running_key(store);
    if !laravel::cache::add(&key, true, 2.minutes()).await? {
        return Ok(None);
    }
    let outcome = crate::seo::application::audit::run(store).await;
    laravel::cache::forget(&key).await?;
    outcome.map(Some)
}

/// Cache flag of a check an administrator asked for that no worker took yet.
fn queued_key(store: &StoreId) -> String {
    format!("gp247:seo:audit:queued:{}", store.as_str())
}

/// Whether a check of `store` is waiting for a worker or running.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn audit_pending(store: &StoreId) -> bool {
    for key in [queued_key(store), running_key(store)] {
        if matches!(laravel::cache::get::<bool>(&key).await, Ok(Some(true))) {
            return true;
        }
    }
    false
}

/// Queues a check of `store`, unless one is already waiting (asking twice gives the same result once).
///
/// # Errors
///
/// Cache or queue failures.
///
/// AI-DLC: unit seo · story US-SEO-audit
pub async fn request_audit(store: &StoreId) -> laravel::Result<()> {
    if laravel::cache::add(&queued_key(store), true, 2.minutes()).await? {
        RunSeoAudit::for_store(store).dispatch().await?;
    }
    Ok(())
}

/// Queues the SEO check of every store (the weekly task), so the admin alert and the doctor have a recent result.
///
/// # Errors
///
/// Database or queue failures.
///
/// AI-DLC: unit seo · story US-SEO-health-alert
pub async fn audit_every_store() -> laravel::Result<usize> {
    let stores = laravel::db::query!("SELECT id FROM gp247_admin_store WHERE id <> '0'")
        .select_as::<String>()
        .await?;
    for store in &stores {
        RunSeoAudit { store: store.clone() }.dispatch().await?;
    }
    Ok(stores.len())
}
