//! Every role, permission and grant of the site, held in memory per process and reloaded when the `rbac`
//! version moves (ADR-rbac-effective-permission-cache).
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-effective-permission-cache
// @aidlc-adr ADR-compat-foundation-versioned-runtime-cache

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::db;

use crate::compat_foundation::application::cache_version::{CacheStoreVersion, VersionedMemo, now_millis, unavailable};
use crate::kernel::DomainError;
use crate::rbac::domain::decision::Subject;
use crate::rbac::domain::guard::{ADMINISTRATOR, VIEW_ALL};
use crate::rbac::domain::http_uri::HttpUri;

/// Cache group whose version moves on every RBAC write.
pub const RBAC_GROUP: &str = "rbac";

/// Raw rows of the five RBAC tables.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RbacRows {
    /// `gp247_admin_role`: id, slug.
    pub roles: Vec<(i32, String)>,
    /// `gp247_admin_permission`: id, http_uri.
    pub permissions: Vec<(i32, Option<String>)>,
    /// `gp247_admin_role_permission`: role id, permission id.
    pub role_permissions: Vec<(i32, i32)>,
    /// `gp247_admin_role_user`: role id, administrator id.
    pub role_users: Vec<(i32, String)>,
    /// `gp247_admin_user_permission`: permission id, administrator id.
    pub user_permissions: Vec<(i32, String)>,
}

/// Grants of the whole site, ready to answer "what may this administrator do" without a query.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
#[derive(Debug, Clone, Default)]
pub struct RbacSnapshot {
    role_slugs: HashMap<i32, String>,
    permissions: HashMap<i32, HttpUri>,
    role_permissions: HashMap<i32, Vec<i32>>,
    user_roles: HashMap<String, Vec<i32>>,
    user_permissions: HashMap<String, Vec<i32>>,
}

impl RbacSnapshot {
    /// Assembles the snapshot; a malformed `http_uri` entry grants nothing and is logged, never failing the load.
    pub fn from_rows(rows: RbacRows) -> Self {
        let mut permissions = HashMap::new();
        for (id, raw) in rows.permissions {
            let (uri, skipped) = HttpUri::parse_lenient(raw.as_deref().unwrap_or_default());
            if skipped > 0 {
                tracing::warn!(
                    permission = id,
                    skipped,
                    "permission http_uri has malformed entries; they grant nothing"
                );
            }
            permissions.insert(id, uri);
        }
        let mut role_permissions: HashMap<i32, Vec<i32>> = HashMap::new();
        for (role, permission) in rows.role_permissions {
            role_permissions.entry(role).or_default().push(permission);
        }
        let mut user_roles: HashMap<String, Vec<i32>> = HashMap::new();
        for (role, user) in rows.role_users {
            user_roles.entry(user).or_default().push(role);
        }
        let mut user_permissions: HashMap<String, Vec<i32>> = HashMap::new();
        for (permission, user) in rows.user_permissions {
            user_permissions.entry(user).or_default().push(permission);
        }
        Self {
            role_slugs: rows.roles.into_iter().collect(),
            permissions,
            role_permissions,
            user_roles,
            user_permissions,
        }
    }

    /// Slugs of the roles `user_id` holds.
    pub fn role_slugs_of(&self, user_id: &str) -> Vec<&str> {
        self.user_roles
            .get(user_id)
            .into_iter()
            .flatten()
            .filter_map(|role| self.role_slugs.get(role).map(String::as_str))
            .collect()
    }

    /// The subject of `user_id`: special roles and effective permissions (roles' plus direct grants).
    pub fn subject_of(&self, user_id: &str, active: bool) -> Subject {
        let slugs = self.role_slugs_of(user_id);
        let mut ids: HashSet<i32> = self
            .user_permissions
            .get(user_id)
            .into_iter()
            .flatten()
            .copied()
            .collect();
        for role in self.user_roles.get(user_id).into_iter().flatten() {
            ids.extend(self.role_permissions.get(role).into_iter().flatten().copied());
        }
        let mut ids: Vec<i32> = ids.into_iter().collect();
        ids.sort_unstable();
        Subject {
            active,
            administrator: slugs.contains(&ADMINISTRATOR),
            view_all: slugs.contains(&VIEW_ALL),
            permissions: ids.iter().filter_map(|id| self.permissions.get(id).cloned()).collect(),
        }
    }
}

/// Longest a process serves grants without reading them again, even when the shared version never moved (a
/// failed version bump, a cache that is not shared between processes).
const MAX_SNAPSHOT_AGE_MS: u64 = 60_000;

/// Process-wide RBAC snapshot, registered as a singleton by the core provider.
///
/// AI-DLC: unit rbac · story US-rbac-handler-authorization
pub struct RbacStore {
    memo: VersionedMemo<Arc<RbacSnapshot>>,
    /// When the memo was last forgotten, in milliseconds since the epoch.
    renewed_at: AtomicU64,
}

impl RbacStore {
    /// Builds the store; `interval_ms` bounds how long another process serves grants changed elsewhere.
    pub fn new(interval_ms: u64) -> Self {
        Self {
            memo: VersionedMemo::new(interval_ms),
            renewed_at: AtomicU64::new(0),
        }
    }

    /// The current snapshot. When the shared version cannot be read or the reload fails, the grants are read
    /// straight from the database instead of serving an old snapshot (a revoked grant must not linger).
    ///
    /// # Errors
    ///
    /// The database cannot be read either; the caller refuses the request.
    pub async fn current(&self) -> Result<Arc<RbacSnapshot>, DomainError> {
        let now = now_millis();
        if is_older_than(self.renewed_at.load(Ordering::Relaxed), now, MAX_SNAPSHOT_AGE_MS) {
            self.renewed_at.store(now, Ordering::Relaxed);
            self.memo.reset();
        }
        match self.memo.get_strict(RBAC_GROUP, load_snapshot).await {
            Ok(snapshot) => Ok(snapshot),
            Err(error) => {
                tracing::warn!(%error, "RBAC cache unavailable; reading grants from the database");
                load_snapshot().await
            }
        }
    }

    /// Tells every process that grants changed; call after the write committed.
    ///
    /// # Errors
    ///
    /// The version store cannot be written.
    pub async fn invalidate(&self) -> Result<(), DomainError> {
        // WHY: this process must see its own write even when the shared version cannot be moved.
        self.memo.expire();
        CacheStoreVersion.bump(RBAC_GROUP).await?;
        Ok(())
    }
}

/// Whether a moment `since` (ms) lies more than `max_age` ms before `now`.
const fn is_older_than(since: u64, now: u64, max_age: u64) -> bool {
    now.saturating_sub(since) > max_age
}

/// Reads the five RBAC tables.
async fn load_snapshot() -> Result<Arc<RbacSnapshot>, DomainError> {
    let fail = |error: laravel::Error| unavailable("RBAC tables", &error);
    let rows = RbacRows {
        roles: db::table("gp247_admin_role")
            .select(["id", "slug"])
            .get::<(i32, String)>()
            .await
            .map_err(fail)?,
        permissions: db::table("gp247_admin_permission")
            .select(["id", "http_uri"])
            .get::<(i32, Option<String>)>()
            .await
            .map_err(fail)?,
        role_permissions: db::table("gp247_admin_role_permission")
            .select(["role_id", "permission_id"])
            .get::<(i32, i32)>()
            .await
            .map_err(fail)?,
        role_users: db::table("gp247_admin_role_user")
            .select(["role_id", "user_id"])
            .get::<(i32, String)>()
            .await
            .map_err(fail)?,
        user_permissions: db::table("gp247_admin_user_permission")
            .select(["permission_id", "user_id"])
            .get::<(i32, String)>()
            .await
            .map_err(fail)?,
    };
    Ok(Arc::new(RbacSnapshot::from_rows(rows)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rbac::domain::http_uri::AccessMethod;

    fn rows() -> RbacRows {
        RbacRows {
            roles: vec![(1, ADMINISTRATOR.into()), (2, VIEW_ALL.into()), (3, "editor".into())],
            permissions: vec![
                (10, Some("GET::gp247_admin".into())),
                (11, Some("ANY::gp247_admin/config/*,junk".into())),
                (12, None),
            ],
            role_permissions: vec![(3, 10), (3, 12)],
            role_users: vec![(1, "AU-ROOT".into()), (3, "AU-ED".into()), (2, "AU-VIEW".into())],
            user_permissions: vec![(11, "AU-ED".into()), (10, "AU-DIRECT".into())],
        }
    }

    #[test]
    fn a_subject_holds_its_roles_permissions_and_direct_grants() {
        let snapshot = RbacSnapshot::from_rows(rows());
        let editor = snapshot.subject_of("AU-ED", true);
        assert!(editor.active && !editor.administrator && !editor.view_all);
        assert!(editor.granted(AccessMethod::Read, "gp247_admin", None));
        assert!(editor.granted(AccessMethod::Write, "gp247_admin/config/x", None));
        assert!(!editor.granted(AccessMethod::Read, "gp247_admin/server_info", None));
        assert_eq!(snapshot.role_slugs_of("AU-ED"), ["editor"]);
    }

    #[test]
    fn special_roles_and_direct_only_grants_are_recognized() {
        let snapshot = RbacSnapshot::from_rows(rows());
        assert!(snapshot.subject_of("AU-ROOT", true).administrator);
        assert!(snapshot.subject_of("AU-VIEW", true).view_all);
        let direct = snapshot.subject_of("AU-DIRECT", false);
        assert!(!direct.active);
        assert!(direct.granted(AccessMethod::Read, "gp247_admin", None));
    }

    #[test]
    fn grants_are_read_again_once_the_snapshot_is_older_than_its_maximum_age() {
        assert!(!is_older_than(1_000, 61_000, MAX_SNAPSHOT_AGE_MS));
        assert!(is_older_than(1_000, 61_001, MAX_SNAPSHOT_AGE_MS));
        assert!(
            !is_older_than(5_000, 1_000, MAX_SNAPSHOT_AGE_MS),
            "a clock going back never forces a reload"
        );
    }

    #[test]
    fn an_unknown_administrator_holds_nothing() {
        let nobody = RbacSnapshot::from_rows(rows()).subject_of("AU-NONE", true);
        assert!(nobody.permissions.is_empty() && !nobody.administrator && !nobody.view_all);
        assert!(RbacSnapshot::default().role_slugs_of("AU-NONE").is_empty());
    }
}
