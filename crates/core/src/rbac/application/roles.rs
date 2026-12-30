//! Roles screen service (US-RBAC-003, S-Cart PHP `RoleController`): list, read, create, change and delete roles
//! with their permissions and administrators. Built-in roles keep their slug and are never deleted; only an
//! administrator changes the `administrator` role, and the site always keeps an active administrator. Writes run
//! in one transaction and bump the RBAC version after the commit (ADR-rbac-effective-permission-cache).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::manage::{
    Actor, active_administrator_ids, all_exist, distinct, invalidate, lock_administrators, ordered, users_exist,
};
use crate::admin_shell::application::list_search::keyword_filter;
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use crate::kernel::DomainError;
use crate::rbac::domain::forms::{FormProblem, FormRule, ROLE_NAME_MAX, review_name, review_slug};
use crate::rbac::domain::guard::{
    ADMINISTRATOR, GuardError, check_privileged_change, check_role_change, is_built_in_role,
};

/// Table of roles.
const TABLE: &str = "gp247_admin_role";

/// Columns of the list: name and slug sort and search.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.role.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "slug",
        label: "admin.role.slug",
        sortable: true,
        searchable: true,
    },
];

/// What the list allows; roles are ordered by name.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "name",
    default_dir: SortDir::Asc,
};

/// A role as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct RoleRow {
    /// Role id.
    pub id: i32,
    /// Display name.
    pub name: String,
    /// Slug.
    pub slug: String,
}

/// A role as the edit panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleDetail {
    /// Role id.
    pub id: i32,
    /// Display name.
    pub name: String,
    /// Slug.
    pub slug: String,
    /// `administrator` or `view.all`: the slug is fixed and the role cannot be deleted.
    pub built_in: bool,
    /// Ids of its permissions, as text.
    pub permission_ids: Vec<String>,
    /// Ids of its administrators.
    pub user_ids: Vec<String>,
}

/// A role as the form submits it.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleInput {
    /// Display name.
    pub name: String,
    /// Slug.
    pub slug: String,
    /// Ids of the permissions to grant.
    pub permission_ids: Vec<i32>,
    /// Ids of the administrators holding the role.
    pub user_ids: Vec<String>,
}

/// A role checked against the field rules.
struct Reviewed {
    name: String,
    slug: String,
    permission_ids: Vec<i32>,
    user_ids: Vec<String>,
}

/// Rows matching the keyword.
fn matching(query: &ListQuery) -> db::Builder {
    db::table(TABLE)
        .select(["id", "name", "slug"])
        .filter(keyword_filter(&LIST, query))
}

/// A page of roles.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<RoleRow>> {
    ordered(matching(query), query)
        .paginate::<RoleRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the roles in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery) -> laravel::Result<Vec<i32>> {
    ordered(matching(query), query).pluck::<i32>("id").await
}

/// Number of matching roles.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery) -> laravel::Result<u64> {
    matching(query).count().await
}

/// The role `id` with its permissions and administrators.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: i32) -> laravel::Result<Option<RoleDetail>> {
    let Some(row) = db::table(TABLE)
        .select(["id", "name", "slug"])
        .filter(col("id").eq(id))
        .first::<RoleRow>()
        .await?
    else {
        return Ok(None);
    };
    let permission_ids = db::query!(
        "SELECT permission_id::text FROM gp247_admin_role_permission WHERE role_id = {id} ORDER BY permission_id"
    )
    .select_as::<String>()
    .await?;
    let user_ids = db::query!("SELECT user_id FROM gp247_admin_role_user WHERE role_id = {id} ORDER BY user_id")
        .select_as::<String>()
        .await?;
    Ok(Some(RoleDetail {
        built_in: is_built_in_role(&row.slug),
        id: row.id,
        name: row.name,
        slug: row.slug,
        permission_ids,
        user_ids,
    }))
}

/// Checks the fields and that the chosen permissions and administrators exist.
async fn review(input: &RoleInput) -> laravel::Result<Result<Reviewed, Vec<FormProblem>>> {
    let mut problems = Vec::new();
    let name = review_name(&input.name, ROLE_NAME_MAX).map_err(|rule| problems.push(FormProblem::new("name", rule)));
    let slug = review_slug(&input.slug).map_err(|rule| problems.push(FormProblem::new("slug", rule)));
    let permission_ids = distinct(&input.permission_ids);
    if !all_exist("gp247_admin_permission", &permission_ids).await? {
        problems.push(FormProblem::new("permission_ids", FormRule::Unknown));
    }
    let user_ids = distinct(&input.user_ids);
    if !users_exist(&user_ids).await? {
        problems.push(FormProblem::new("user_ids", FormRule::Unknown));
    }
    match (name, slug) {
        (Ok(name), Ok(slug)) if problems.is_empty() => Ok(Ok(Reviewed {
            name,
            slug,
            permission_ids,
            user_ids,
        })),
        _ => Ok(Err(problems)),
    }
}

/// Problems for a name or slug another role already uses.
async fn taken(role: &Reviewed, except: Option<i32>) -> laravel::Result<Vec<FormProblem>> {
    let mut problems = Vec::new();
    for (field, value) in [("name", &role.name), ("slug", &role.slug)] {
        let used = db::table(TABLE)
            .filter(col(field).eq(value.as_str()))
            .when_some(except, |rows, id| rows.filter(col("id").ne(id)))
            .exists()
            .await?;
        if used {
            problems.push(FormProblem::new(field, FormRule::Taken));
        }
    }
    Ok(problems)
}

/// A guard refusal as a form problem.
fn refused(error: GuardError) -> Vec<FormProblem> {
    vec![FormProblem::new("user_ids", FormRule::Guard(error))]
}

/// Creates a role; an `administrator` grant needs an administrator.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn create(actor: &Actor, input: &RoleInput) -> laravel::Result<Result<i32, Vec<FormProblem>>> {
    let role = match review(input).await? {
        Ok(role) => role,
        Err(problems) => return Ok(Err(problems)),
    };
    let problems = taken(&role, None).await?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    if let Err(error) = check_privileged_change(actor.administrator, role.slug == ADMINISTRATOR) {
        return Ok(Err(refused(error)));
    }
    let id = db::transaction(async |_| {
        let now = laravel::now();
        let id = db::table(TABLE)
            .insert_get_id(
                values! { name: role.name.as_str(), slug: role.slug.as_str(), created_at: now.clone(), updated_at: now },
                "id",
            )
            .await?;
        let id = i32::try_from(id).map_err(|_| DomainError::Conflict("role id out of range".into()))?;
        replace_grants(id, &role).await?;
        Ok(id)
    })
    .await;
    let id = match id {
        Ok(id) => id,
        // WHY: two administrators may create the same name or slug at once; the unique index decides.
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(taken(&role, None).await?)),
        Err(error) => return Err(error),
    };
    invalidate().await?;
    Ok(Ok(id))
}

/// Changes role `id`: name, slug (fixed for built-in roles), permissions and administrators.
///
/// # Errors
///
/// Outer: `404` for an unknown role; database failures. Inner: refused fields or guards (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(actor: &Actor, id: i32, input: &RoleInput) -> laravel::Result<Result<(), Vec<FormProblem>>> {
    let Some(current) = find(id).await? else {
        return Err(laravel::abort(404));
    };
    let role = match review(input).await? {
        Ok(role) => role,
        Err(problems) => return Ok(Err(problems)),
    };
    if let Err(error) = check_role_change(&current.slug, Some(&role.slug)) {
        return Ok(Err(vec![FormProblem::new("slug", FormRule::Guard(error))]));
    }
    let problems = taken(&role, Some(id)).await?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let administrator_role = current.slug == ADMINISTRATOR;
    if let Err(error) = check_privileged_change(actor.administrator, administrator_role) {
        return Ok(Err(refused(error)));
    }
    let saved = db::transaction(async |_| {
        if administrator_role {
            lock_administrators().await?;
            // WHY: members read before the lock may be stale; another administrator may have changed them since.
            let before = find(id).await?.map(|fresh| fresh.user_ids).unwrap_or_default();
            if let Err(error) = check_administrators_kept(actor, &before, &role.user_ids).await? {
                return Ok(Err(refused(error)));
            }
        }
        db::table(TABLE)
            .filter(col("id").eq(id))
            .update(values! { name: role.name.as_str(), slug: role.slug.as_str(), updated_at: laravel::now() })
            .await?;
        replace_grants(id, &role).await?;
        Ok(Ok(()))
    })
    .await;
    let saved = match saved {
        Ok(saved) => saved,
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(taken(&role, Some(id)).await?)),
        Err(error) => return Err(error),
    };
    if saved.is_ok() {
        invalidate().await?;
    }
    Ok(saved)
}

/// Refuses a new member list of the `administrator` role that drops the actor or every active administrator.
async fn check_administrators_kept(
    actor: &Actor,
    before: &[String],
    after: &[String],
) -> laravel::Result<Result<(), GuardError>> {
    if before.contains(&actor.id) && !after.contains(&actor.id) {
        return Ok(Err(GuardError::OwnAccount));
    }
    let active = active_administrator_ids().await?;
    let remaining = active.iter().filter(|id| after.contains(id)).count();
    if !active.is_empty() && remaining == 0 {
        return Ok(Err(GuardError::LastAdministrator));
    }
    Ok(Ok(()))
}

/// Replaces the role's permissions and administrators.
async fn replace_grants(id: i32, role: &Reviewed) -> laravel::Result<()> {
    db::table("gp247_admin_role_permission")
        .filter(col("role_id").eq(id))
        .delete()
        .await?;
    for &permission_id in &role.permission_ids {
        db::query!(
            "INSERT INTO gp247_admin_role_permission (role_id, permission_id, created_at, updated_at)
             VALUES ({id}, {permission_id}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))"
        )
        .update()
        .await?;
    }
    db::table("gp247_admin_role_user")
        .filter(col("role_id").eq(id))
        .delete()
        .await?;
    for user_id in &role.user_ids {
        db::query!(
            "INSERT INTO gp247_admin_role_user (role_id, user_id, created_at, updated_at)
             VALUES ({id}, {user_id}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))"
        )
        .update()
        .await?;
    }
    Ok(())
}

/// Deletes the roles `ids` with their grants; refused (nothing deleted) when one of them is built in.
///
/// # Errors
///
/// Outer: database failures. Inner: [`GuardError::BuiltInRole`].
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn delete(ids: &[i32]) -> laravel::Result<Result<u64, GuardError>> {
    let ids = distinct(ids);
    if ids.is_empty() {
        return Ok(Ok(0));
    }
    let slugs: Vec<String> = db::table(TABLE)
        .filter(col("id").is_in(&ids))
        .pluck::<String>("slug")
        .await?;
    if let Some(error) = slugs.iter().find_map(|slug| check_role_change(slug, None).err()) {
        return Ok(Err(error));
    }
    let deleted = db::transaction(async |_| {
        db::table("gp247_admin_role_permission")
            .filter(col("role_id").is_in(&ids))
            .delete()
            .await?;
        db::table("gp247_admin_role_user")
            .filter(col("role_id").is_in(&ids))
            .delete()
            .await?;
        db::table(TABLE).filter(col("id").is_in(&ids)).delete().await
    })
    .await?;
    if deleted > 0 {
        invalidate().await?;
    }
    Ok(Ok(deleted))
}
