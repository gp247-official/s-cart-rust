//! Active redirects of a store, kept in process memory per redirect version so a request is matched without a
//! query (ADR-seo-redirect-and-not-found): as received, then normalised, then normalised with a trailing `/`;
//! a row matched through a variant whose target is the requested path itself is skipped (no loop).
// @aidlc-unit seo
// @aidlc-story US-SEO-006
// @aidlc-adr ADR-seo-redirect-and-not-found

use crate::seo::domain::glob::like_contains;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use gp247_core::compat_foundation::application::cache_version::{CacheStoreVersion, VersionedMemo};
use gp247_core::kernel::{DomainError, StoreId};
use laravel::db;

use crate::seo::domain::alias_change::{ExistingRedirect, RedirectPlan, plan, released_by};
use crate::seo::domain::path::{is_acceptable_target, is_safe_local_path, lookup_candidates, normalize_path};

/// Milliseconds between checks of the shared redirect version.
const CHECK_INTERVAL_MS: u64 = 2_000;

/// Where a request is sent.
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectTarget {
    /// Target path or absolute URL.
    pub to: String,
    /// `301` or `302`.
    pub code: u16,
}

/// Active redirects of one store: `from` → target.
pub type RedirectMap = Arc<HashMap<String, RedirectTarget>>;

/// Row as selected.
#[derive(Debug, db::FromRow)]
struct RedirectRow {
    from: String,
    to: String,
    code: i32,
}

/// Cache version group of a store's redirects; moved after every committed redirect write.
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn group(store: &StoreId) -> String {
    format!("front.redirects.{}", store.as_str())
}

/// Per-store memos of active redirects, shared by every request of the process.
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Default)]
pub struct RedirectDirectory {
    memos: Mutex<HashMap<StoreId, Arc<VersionedMemo<RedirectMap>>>>,
}

impl RedirectDirectory {
    /// Memo of `store`, created on first use.
    fn memo(&self, store: &StoreId) -> Arc<VersionedMemo<RedirectMap>> {
        let mut memos = self.memos.lock().unwrap_or_else(PoisonError::into_inner);
        memos
            .entry(store.clone())
            .or_insert_with(|| Arc::new(VersionedMemo::new(CHECK_INTERVAL_MS)))
            .clone()
    }

    /// Active redirects of `store`.
    ///
    /// # Errors
    ///
    /// When nothing was loaded yet and the version store or the database cannot be read.
    pub async fn active(&self, store: &StoreId) -> Result<RedirectMap, DomainError> {
        self.memo(store).get(&group(store), || load(store)).await
    }

    /// The redirect of `path` in `store`, when one is active.
    ///
    /// # Errors
    ///
    /// As [`Self::active`].
    ///
    /// AI-DLC: unit seo · story US-SEO-006
    pub async fn find(&self, store: &StoreId, path: &str) -> Result<Option<RedirectTarget>, DomainError> {
        Ok(match_path(&*self.active(store).await?, path))
    }

    /// Tells every process that `store`'s redirects changed; call after the write committed.
    ///
    /// AI-DLC: unit seo · story US-SEO-006
    pub async fn changed(&self, store: &StoreId) {
        if let Err(error) = CacheStoreVersion.bump(&group(store)).await {
            tracing::warn!(%error, "redirect version could not be moved; other processes keep the old redirects");
        }
        self.memo(store).expire();
    }
}

/// The redirect `map` holds for `path`, by preference: as received, normalised, normalised with a trailing `/`.
///
/// AI-DLC: unit seo · story US-SEO-006
pub fn match_path(map: &HashMap<String, RedirectTarget>, path: &str) -> Option<RedirectTarget> {
    let normal = normalize_path(path);
    lookup_candidates(path).into_iter().find_map(|candidate| {
        let target = map.get(&candidate)?;
        // WHY: `/p.html/ → /p.html` must not answer a request for `/p.html` itself.
        let loops = candidate != path && normalize_path(&target.to) == normal;
        (!loops).then(|| target.clone())
    })
}

/// Reads the active redirects of `store`.
async fn load(store: &StoreId) -> Result<RedirectMap, DomainError> {
    let id = store.as_str();
    let rows = db::query!(
        "SELECT \"from\", \"to\", code::int4 AS code FROM gp247_front_redirects
         WHERE store_id = {id} AND status = 1"
    )
    .select_as::<RedirectRow>()
    .await
    .map_err(|error| {
        tracing::error!(%error, "redirects unavailable");
        DomainError::Conflict("redirects unavailable".to_string())
    })?;
    Ok(Arc::new(
        rows.into_iter()
            .map(|row| {
                let code = if row.code == 302 { 302 } else { 301 };
                (row.from, RedirectTarget { to: row.to, code })
            })
            .collect(),
    ))
}

/// A redirect row as the admin screen lists it.
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct RedirectRecord {
    /// Row id.
    pub id: i64,
    /// Source path.
    pub from: String,
    /// Target.
    pub to: String,
    /// `301` or `302`.
    pub code: i32,
    /// `1` when active.
    pub status: i32,
    /// Who wrote it (`manual`, `auto`, `import`, a plugin's source).
    pub source: String,
}

/// What an administrator types for a redirect.
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManualRedirect {
    /// Source path.
    pub from: String,
    /// Target path or `http(s)` URL.
    pub to: String,
    /// `301` or `302`.
    pub code: i32,
    /// Switched on.
    pub active: bool,
}

/// Why a redirect field was refused.
///
/// AI-DLC: unit seo · story US-SEO-006
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedirectRule {
    /// Empty.
    Required,
    /// Not a safe path of this site.
    NotLocalPath,
    /// Neither a local path nor an `http(s)` URL.
    NotATarget,
    /// The source already has a redirect in this store.
    Taken,
    /// Source and target are the same address.
    SameAsSource,
    /// Not 301 or 302.
    NotACode,
}

/// The store's redirects whose source or target contains `search`, newest first, one page of `per_page`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn list(
    store: &StoreId,
    search: &str,
    page: u64,
    per_page: u64,
) -> laravel::Result<(Vec<RedirectRecord>, u64)> {
    let id = store.as_str();
    let pattern = like_contains(search);
    let limit = i64::try_from(per_page.clamp(1, 100)).unwrap_or(20);
    let offset = i64::try_from(page.saturating_sub(1)).unwrap_or(0).saturating_mul(limit);
    let rows = db::query!(
        "SELECT id::int8 AS id, \"from\", \"to\", code::int4 AS code, status::int4 AS status, source
         FROM gp247_front_redirects
         WHERE store_id = {id} AND (\"from\" ILIKE {pattern}::text OR \"to\" ILIKE {pattern}::text)
         ORDER BY id DESC LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<RedirectRecord>()
    .await?;
    let total = db::query!(
        "SELECT COUNT(*) FROM gp247_front_redirects
         WHERE store_id = {id} AND (\"from\" ILIKE {pattern}::text OR \"to\" ILIKE {pattern}::text)"
    )
    .select_as::<i64>()
    .await?;
    Ok((rows, u64::try_from(total.first().copied().unwrap_or(0)).unwrap_or(0)))
}

/// Redirect `id` of `store`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn find(store: &StoreId, id: i64) -> laravel::Result<Option<RedirectRecord>> {
    let store = store.as_str();
    Ok(db::query!(
        "SELECT id::int8 AS id, \"from\", \"to\", code::int4 AS code, status::int4 AS status, source
         FROM gp247_front_redirects WHERE store_id = {store} AND id = {id}"
    )
    .select_as::<RedirectRecord>()
    .await?
    .into_iter()
    .next())
}

/// Every redirect row of `store` touching `paths` as source or target, for planning a change.
async fn rows_touching(store: &str, paths: &[String]) -> laravel::Result<Vec<ExistingRedirect>> {
    #[derive(db::FromRow)]
    struct Row {
        id: i64,
        from: String,
        to: String,
        status: i32,
    }
    let rows = db::query!(
        "SELECT id::int8 AS id, \"from\", \"to\", status::int4 AS status FROM gp247_front_redirects
         WHERE store_id = {store} AND (\"from\" IN ({...paths}) OR \"to\" IN ({...paths}))"
    )
    .select_as::<Row>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExistingRedirect {
            id: row.id,
            from: row.from,
            to: row.to,
            active: row.status == 1,
        })
        .collect())
}

/// Checks and saves a redirect typed by an administrator (`id` to change an existing one); the source is stored
/// normalised and is unique per store.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn save_manual(
    store: &StoreId,
    id: Option<i64>,
    input: &ManualRedirect,
) -> laravel::Result<Result<i64, Vec<(&'static str, RedirectRule)>>> {
    let mut problems = Vec::new();
    let from = input.from.trim();
    let to = input.to.trim();
    if from.is_empty() {
        problems.push(("from", RedirectRule::Required));
    } else if !is_safe_local_path(from) {
        problems.push(("from", RedirectRule::NotLocalPath));
    }
    if to.is_empty() {
        problems.push(("to", RedirectRule::Required));
    } else if !is_acceptable_target(to) {
        problems.push(("to", RedirectRule::NotATarget));
    }
    if !matches!(input.code, 301 | 302) {
        problems.push(("code", RedirectRule::NotACode));
    }
    let from = normalize_path(from);
    if problems.is_empty() && from == normalize_path(to) {
        problems.push(("to", RedirectRule::SameAsSource));
    }
    let store_id = store.as_str();
    if problems.is_empty() {
        let other = id.unwrap_or(-1);
        let taken = db::query!(
            "SELECT COUNT(*) FROM gp247_front_redirects WHERE store_id = {store_id} AND \"from\" = {from} AND id <> {other}"
        )
        .select_as::<i64>()
        .await?;
        if taken.first().copied().unwrap_or(0) > 0 {
            problems.push(("from", RedirectRule::Taken));
        }
    }
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let (code, status) = (input.code, i32::from(input.active));
    let saved = match id {
        Some(id) => {
            db::query!(
                "UPDATE gp247_front_redirects
                 SET \"from\" = {from}, \"to\" = {to}, code = {code}, status = {status}, source = 'manual',
                     updated_at = CURRENT_TIMESTAMP
                 WHERE store_id = {store_id} AND id = {id}"
            )
            .update()
            .await?;
            id
        }
        // WHY a transaction: on its own, the insert is sent again when the connection is lost, and a second row would make
        // the address read as taken at every later change.
        None => db::transaction(async |_| {
            db::query!(
                "INSERT INTO gp247_front_redirects (\"from\", \"to\", code, store_id, status, source, created_at, updated_at)
                 VALUES ({from}, {to}, {code}, {store_id}, {status}, 'manual', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
                 RETURNING id::int8"
            )
            .select_as::<i64>()
            .await
        })
        .await?
        .first()
        .copied()
        .unwrap_or_default(),
    };
    announce(store).await;
    Ok(Ok(saved))
}

/// Deletes redirect `id` of `store`; returns whether a row was removed.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-006
pub async fn delete(store: &StoreId, id: i64) -> laravel::Result<bool> {
    let store_id = store.as_str();
    let removed = db::query!("DELETE FROM gp247_front_redirects WHERE store_id = {store_id} AND id = {id}")
        .delete()
        .await?;
    announce(store).await;
    Ok(removed > 0)
}

/// Writes the redirect `old_path → new_path` of `source` for `store` in one transaction: redirects starting at the
/// new address are switched off, redirects pointing at the old one go straight to the new one, the old address
/// gets a 301 (ADR-seo-url-lifecycle-events). Returns the redirect's id, `None` when nothing had to be written.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn write_redirect(
    store: &StoreId,
    old_path: &str,
    new_path: &str,
    source: &str,
) -> laravel::Result<Option<i64>> {
    let store_id = store.as_str().to_string();
    let mut touched = lookup_candidates(new_path);
    touched.extend(lookup_candidates(old_path));
    let source = source.to_string();
    let (old_path, new_path) = (old_path.to_string(), new_path.to_string());
    let written = db::transaction(async |_| {
        let rows = rows_touching(&store_id, &touched).await?;
        let Some(plan) = plan(&old_path, &new_path, &rows) else {
            return Ok(None);
        };
        apply(&store_id, &plan, &source).await.map(Some)
    })
    .await?;
    if written.is_some() {
        announce(store).await;
    }
    Ok(written)
}

/// Switches off the redirects starting at `path`: a content now lives there. Returns how many.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-alias-auto-redirect
pub async fn release_path(store: &StoreId, path: &str) -> laravel::Result<usize> {
    let store_id = store.as_str();
    let candidates = lookup_candidates(path);
    let rows = rows_touching(store_id, &candidates).await?;
    let ids = released_by(path, &rows);
    if ids.is_empty() {
        return Ok(0);
    }
    db::query!(
        "UPDATE gp247_front_redirects SET status = 0, updated_at = CURRENT_TIMESTAMP
         WHERE store_id = {store_id} AND id IN ({...ids})"
    )
    .update()
    .await?;
    tracing::info!(
        store = store_id,
        path,
        count = ids.len(),
        "redirects switched off: a content now uses the address"
    );
    announce(store).await;
    Ok(ids.len())
}

/// Applies `plan` and returns the id of the written redirect.
async fn apply(store: &str, plan: &RedirectPlan, source: &str) -> laravel::Result<i64> {
    let (from, to) = (plan.from.as_str(), plan.to.as_str());
    if !plan.release.is_empty() {
        let ids = &plan.release;
        db::query!(
            "UPDATE gp247_front_redirects SET status = 0, updated_at = CURRENT_TIMESTAMP
             WHERE store_id = {store} AND id IN ({...ids})"
        )
        .update()
        .await?;
        tracing::info!(
            store,
            to,
            count = ids.len(),
            "redirects switched off: a content now uses the address"
        );
    }
    if !plan.repoint.is_empty() {
        let ids = &plan.repoint;
        db::query!(
            "UPDATE gp247_front_redirects SET \"to\" = {to}, updated_at = CURRENT_TIMESTAMP
             WHERE store_id = {store} AND id IN ({...ids})"
        )
        .update()
        .await?;
    }
    match plan.existing {
        Some(id) => {
            db::query!(
                "UPDATE gp247_front_redirects
                 SET \"to\" = {to}, code = 301, status = 1, source = {source}, updated_at = CURRENT_TIMESTAMP
                 WHERE store_id = {store} AND id = {id}"
            )
            .update()
            .await?;
            Ok(id)
        }
        None => Ok(db::query!(
            "INSERT INTO gp247_front_redirects (\"from\", \"to\", code, store_id, status, source, created_at, updated_at)
             VALUES ({from}, {to}, 301, {store}, 1, {source}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
             RETURNING id::int8"
        )
        .select_as::<i64>()
        .await?
        .first()
        .copied()
        .unwrap_or_default()),
    }
}

/// Moves the redirect version of `store` through the shared directory.
async fn announce(store: &StoreId) {
    match laravel::resolve::<RedirectDirectory>().await {
        Ok(directory) => directory.changed(store).await,
        Err(error) => {
            tracing::warn!(%error, "redirect directory unavailable; redirects are read again after the interval")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(rows: &[(&str, &str)]) -> HashMap<String, RedirectTarget> {
        rows.iter()
            .map(|(from, to)| {
                (
                    (*from).to_string(),
                    RedirectTarget {
                        to: (*to).to_string(),
                        code: 301,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn requests_match_as_received_then_normalised() {
        let rows = map(&[("/product/%E3%81%82-T", "/new")]);
        assert_eq!(
            match_path(&rows, "/product/%E3%81%82-T").map(|t| t.to),
            Some("/new".into())
        );
        assert_eq!(
            match_path(&rows, "/product/%e3%81%82-T/").map(|t| t.to),
            Some("/new".into())
        );
        assert_eq!(match_path(&rows, "/other"), None);
    }

    #[test]
    fn a_variant_pointing_at_the_requested_path_is_not_followed() {
        let rows = map(&[("/p.html/", "/p.html")]);
        assert_eq!(match_path(&rows, "/p.html"), None);
        assert_eq!(match_path(&rows, "/p.html/").map(|t| t.to), Some("/p.html".into()));
    }
}
