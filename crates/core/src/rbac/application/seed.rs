//! Default roles and permissions of a new site (S-Cart PHP `DataDefaultSeeder`) and role assignment. Both only
//! add rows: an existing role, permission or grant is never changed or removed.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-rbac-handler-authorization

use laravel::db;

use crate::rbac::application::manage::invalidate;
use crate::rbac::domain::guard::{ADMINISTRATOR, VIEW_ALL};

/// A role created on a new site.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultRole {
    /// Display name.
    pub name: &'static str,
    /// Stable slug.
    pub slug: &'static str,
    /// Slugs of the permissions the role is created with.
    pub permissions: &'static [&'static str],
}

/// A permission created on a new site.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultPermission {
    /// Display name.
    pub name: &'static str,
    /// Stable slug.
    pub slug: &'static str,
    /// `http_uri` under the admin prefix.
    pub http_uri: String,
}

/// Roles of a new site, as S-Cart PHP seeds them.
pub fn default_roles() -> [DefaultRole; 3] {
    [
        DefaultRole {
            name: "Administrator",
            slug: ADMINISTRATOR,
            permissions: &[],
        },
        DefaultRole {
            name: "Group only View",
            slug: VIEW_ALL,
            permissions: &[],
        },
        DefaultRole {
            name: "Content Manager",
            slug: "manager_content",
            permissions: &["dashboard", "store.full", "file.full", "dashboard.full"],
        },
    ]
}

/// Permissions of a new site for the admin `prefix` (without slashes, `gp247_admin`), as S-Cart PHP seeds them.
pub fn default_permissions(prefix: &str) -> [DefaultPermission; 4] {
    [
        DefaultPermission {
            name: "Dashboard",
            slug: "dashboard",
            http_uri: format!("GET::{prefix}"),
        },
        DefaultPermission {
            name: "Store manager",
            slug: "store.full",
            http_uri: format!("ANY::{prefix}/store_info/*,ANY::{prefix}/store_config/*"),
        },
        DefaultPermission {
            name: "File manager",
            slug: "file.full",
            http_uri: format!("ANY::{prefix}/uploads/*"),
        },
        DefaultPermission {
            name: "Config dashboard",
            slug: "dashboard.full",
            http_uri: format!("ANY::{prefix}/admin_home_layout/*"),
        },
    ]
}

/// Rows the seed added.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RbacSeedReport {
    /// Roles added.
    pub roles: u64,
    /// Permissions added.
    pub permissions: u64,
}

/// Adds the default roles (missing by slug) and permissions (missing by slug or name). A role created now receives its
/// default permissions; a role that already existed keeps exactly the grants it has.
///
/// # Errors
///
/// Database or cache errors.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn seed_rbac(prefix: &str) -> laravel::Result<RbacSeedReport> {
    let mut report = RbacSeedReport::default();
    for permission in default_permissions(prefix) {
        let (name, slug, http_uri) = (permission.name, permission.slug, permission.http_uri);
        report.permissions += db::query!(
            "INSERT INTO gp247_admin_permission (name, slug, http_uri, created_at, updated_at)
             VALUES ({name}, {slug}, {http_uri}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))
             ON CONFLICT DO NOTHING"
        )
        .update()
        .await?;
    }
    for role in default_roles() {
        let (name, slug) = (role.name, role.slug);
        let created = db::query!(
            "INSERT INTO gp247_admin_role (name, slug, created_at, updated_at)
             VALUES ({name}, {slug}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))
             ON CONFLICT DO NOTHING RETURNING id"
        )
        .scalar::<i32>()
        .await?;
        let Some(role_id) = created else { continue };
        report.roles += 1;
        for &permission in role.permissions {
            db::query!(
                "INSERT INTO gp247_admin_role_permission (role_id, permission_id, created_at, updated_at)
                 SELECT {role_id}, id, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0)
                 FROM gp247_admin_permission WHERE slug = {permission}
                 ON CONFLICT DO NOTHING"
            )
            .update()
            .await?;
        }
    }
    if report.roles + report.permissions > 0 {
        invalidate().await?;
    }
    Ok(report)
}

/// Seeds the defaults only on a site that has no role yet, so roles the owner deleted later never come back.
///
/// # Errors
///
/// Database or cache errors.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn seed_rbac_if_new(prefix: &str) -> laravel::Result<Option<RbacSeedReport>> {
    let roles = db::query!("SELECT COUNT(*)::int8 FROM gp247_admin_role")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    if roles > 0 {
        return Ok(None);
    }
    seed_rbac(prefix).await.map(Some)
}

/// Whether a role has the slug `slug`.
///
/// # Errors
///
/// Database errors.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn role_exists(slug: &str) -> laravel::Result<bool> {
    Ok(db::query!("SELECT id FROM gp247_admin_role WHERE slug = {slug}")
        .scalar::<i32>()
        .await?
        .is_some())
}

/// Why a role could not be assigned.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AssignRoleError {
    /// No administrator has this login name.
    #[error("no administrator is named `{0}`")]
    UnknownAdministrator(String),
    /// No role has this slug.
    #[error("no role has the slug `{0}`")]
    UnknownRole(String),
}

/// Gives the administrator `username` the role `slug`, keeping the roles they already hold. Returns whether the
/// role was added (`false` when they already held it).
///
/// # Errors
///
/// [`AssignRoleError`] for an unknown administrator or role (inner); database or cache errors (outer).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn assign_role(username: &str, slug: &str) -> laravel::Result<Result<bool, AssignRoleError>> {
    let Some(user_id) = db::query!("SELECT id FROM gp247_admin_user WHERE LOWER(username) = LOWER({username})")
        .scalar::<String>()
        .await?
    else {
        return Ok(Err(AssignRoleError::UnknownAdministrator(username.to_string())));
    };
    let Some(role_id) = db::query!("SELECT id FROM gp247_admin_role WHERE slug = {slug}")
        .scalar::<i32>()
        .await?
    else {
        return Ok(Err(AssignRoleError::UnknownRole(slug.to_string())));
    };
    let added = db::query!(
        "INSERT INTO gp247_admin_role_user (role_id, user_id, created_at, updated_at)
         VALUES ({role_id}, {user_id}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))
         ON CONFLICT DO NOTHING"
    )
    .update()
    .await?;
    if added > 0 {
        invalidate().await?;
    }
    Ok(Ok(added > 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rbac::domain::http_uri::HttpUri;

    #[test]
    fn default_permissions_follow_the_admin_prefix_and_parse_strictly() {
        for permission in default_permissions("shop_admin") {
            let uri = HttpUri::parse_strict(&permission.http_uri).expect("valid default http_uri");
            assert!(!uri.is_empty());
            assert!(permission.http_uri.contains("shop_admin"));
        }
    }

    #[test]
    fn default_roles_grant_only_default_permissions() {
        let slugs: Vec<&str> = default_permissions("a").iter().map(|p| p.slug).collect();
        let roles = default_roles();
        assert_eq!(roles[0].slug, ADMINISTRATOR);
        assert_eq!(roles[1].slug, VIEW_ALL);
        for role in roles {
            assert!(role.permissions.iter().all(|p| slugs.contains(p)), "{}", role.slug);
        }
    }
}
