//! Shared pieces of the role, permission and administrator services (US-RBAC-003): who is acting, the lists of
//! choices the forms offer, the page of a record in a list, the lock that serialises changes to administrators,
//! and the version bump that makes every process reload the grants.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker
// @aidlc-adr ADR-rbac-effective-permission-cache

use laravel::db::{self, col};
use serde::Serialize;

use super::access::AdminAccess;
use super::snapshot::RbacStore;
use crate::admin_shell::domain::list_query::{ListQuery, SortDir, record_page};
use crate::admin_shell::infrastructure::models::{ACTIVE_STATUS, AdminUser};
use crate::rbac::domain::guard::ADMINISTRATOR;

/// The administrator making a change.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// Account id.
    pub id: String,
    /// Holds the `administrator` role.
    pub administrator: bool,
}

impl Actor {
    /// The signed-in administrator `user`, with their roles from the RBAC snapshot.
    ///
    /// # Errors
    ///
    /// The grants cannot be read.
    pub async fn of(user: &AdminUser) -> laravel::Result<Self> {
        let access = AdminAccess::for_user(Some(user)).await?;
        Ok(Self {
            id: user.id.clone(),
            administrator: access.subject().is_some_and(|subject| subject.administrator),
        })
    }
}

/// A choice of a multi-select (a role, permission or administrator).
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Choice {
    /// Record id, as text (role and permission ids are numbers, administrator ids `AU…`).
    pub id: String,
    /// What the screen shows.
    pub label: String,
}

/// Every role, by name.
///
/// # Errors
///
/// Database failures.
pub async fn role_choices() -> laravel::Result<Vec<Choice>> {
    db::query!("SELECT id::text AS id, name || ' (' || slug || ')' AS label FROM gp247_admin_role ORDER BY name, id")
        .select_as::<Choice>()
        .await
}

/// Every permission, by name.
///
/// # Errors
///
/// Database failures.
pub async fn permission_choices() -> laravel::Result<Vec<Choice>> {
    db::query!(
        "SELECT id::text AS id, name || ' (' || slug || ')' AS label FROM gp247_admin_permission ORDER BY name, id"
    )
    .select_as::<Choice>()
    .await
}

/// Every administrator account, by login name.
///
/// # Errors
///
/// Database failures.
pub async fn user_choices() -> laravel::Result<Vec<Choice>> {
    db::query!("SELECT id, username || ' — ' || name AS label FROM gp247_admin_user ORDER BY username, id")
        .select_as::<Choice>()
        .await
}

/// Whether every id of `ids` names a role (`gp247_admin_role`) or permission (`gp247_admin_permission`).
///
/// # Errors
///
/// Database failures.
pub async fn all_exist(table: &'static str, ids: &[i32]) -> laravel::Result<bool> {
    if ids.is_empty() {
        return Ok(true);
    }
    let found: u64 = db::table(table).filter(col("id").is_in(ids)).count().await?;
    Ok(usize::try_from(found).is_ok_and(|found| found == ids.len()))
}

/// Whether every id of `ids` names an administrator account.
///
/// # Errors
///
/// Database failures.
pub async fn users_exist(ids: &[String]) -> laravel::Result<bool> {
    if ids.is_empty() {
        return Ok(true);
    }
    let found: u64 = db::table("gp247_admin_user")
        .filter(col("id").is_in(ids))
        .count()
        .await?;
    Ok(usize::try_from(found).is_ok_and(|found| found == ids.len()))
}

/// The ids without repeats, in first-seen order.
pub fn distinct<T: PartialEq + Clone>(ids: &[T]) -> Vec<T> {
    let mut seen = Vec::with_capacity(ids.len());
    for id in ids {
        if !seen.contains(id) {
            seen.push(id.clone());
        }
    }
    seen
}

/// Locks the `administrator` role row until the transaction ends, so two changes to administrators (demote,
/// lock, delete) cannot both see "another administrator remains" and leave the site without one.
///
/// # Errors
///
/// Database failures.
pub async fn lock_administrators() -> laravel::Result<()> {
    db::query!("SELECT id FROM gp247_admin_role WHERE slug = {ADMINISTRATOR} FOR UPDATE")
        .scalar::<i32>()
        .await?;
    Ok(())
}

/// Ids of the active accounts holding the `administrator` role.
///
/// # Errors
///
/// Database failures.
pub async fn active_administrator_ids() -> laravel::Result<Vec<String>> {
    db::query!(
        "SELECT u.id FROM gp247_admin_user u
         JOIN gp247_admin_role_user ru ON ru.user_id = u.id
         JOIN gp247_admin_role r ON r.id = ru.role_id
         WHERE r.slug = {ADMINISTRATOR} AND u.status = {ACTIVE_STATUS}
         ORDER BY u.id"
    )
    .select_as::<String>()
    .await
}

/// Orders `rows` as the list query asks, then by id.
pub fn ordered(rows: db::Builder, query: &ListQuery) -> db::Builder {
    let order = match query.dir {
        SortDir::Asc => col(query.sort).asc(),
        SortDir::Desc => col(query.sort).desc(),
    };
    rows.order_by(order).order_by(col("id").asc())
}

/// The list page holding `id` among the listed `ids`, or `None` when the list does not show it.
pub fn page_of<T: PartialEq>(ids: &[T], query: &ListQuery, id: &T) -> Option<u64> {
    ids.iter()
        .position(|candidate| candidate == id)
        .and_then(|position| u64::try_from(position).ok())
        .map(|position| record_page(position, query.per_page))
}

/// The last page of a list of `rows` rows (at least 1).
pub fn last_page(rows: u64, query: &ListQuery) -> u64 {
    rows.div_ceil(query.per_page.max(1)).max(1)
}

/// Moves the RBAC version so every process reloads the grants on its next request.
///
/// # Errors
///
/// The version cannot be bumped (logged); the change is saved but other processes may keep the old grants until
/// their snapshot expires.
pub async fn invalidate() -> laravel::Result<()> {
    laravel::resolve::<RbacStore>()
        .await?
        .invalidate()
        .await
        .map_err(|error| {
            tracing::error!(%error, "RBAC version could not be bumped; other processes keep their grants until it moves");
            laravel::abort(500)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_ids_are_kept_once_in_order() {
        assert_eq!(distinct(&[3, 1, 3, 2, 1]), vec![3, 1, 2]);
        assert!(distinct::<i32>(&[]).is_empty());
    }

    #[test]
    fn a_record_is_found_on_its_page() {
        let query = ListQuery {
            keyword: None,
            sort: "name",
            dir: SortDir::Asc,
            page: 1,
            per_page: 2,
        };
        let ids = [10, 11, 12, 13, 14];
        assert_eq!(page_of(&ids, &query, &10), Some(1));
        assert_eq!(page_of(&ids, &query, &12), Some(2));
        assert_eq!(page_of(&ids, &query, &99), None);
        assert_eq!(last_page(5, &query), 3);
        assert_eq!(last_page(0, &query), 1);
    }
}
