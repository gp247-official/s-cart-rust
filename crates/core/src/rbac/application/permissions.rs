//! Permissions screen service (US-RBAC-003, S-Cart PHP `PermissionController`): list, read, create, change and
//! delete permissions. `http_uri` is checked entry by entry and stored normalised (`GET::a,ANY::b/*`); writes run
//! in one transaction and bump the RBAC version after the commit (ADR-rbac-effective-permission-cache).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-adr ADR-rbac-permission-route-picker

use laravel::db::{self, col, values};
use laravel::pagination::Paginator;
use serde::Serialize;

use super::manage::{distinct, invalidate, ordered};
use crate::admin_shell::application::list_search::keyword_filter;
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use crate::kernel::DomainError;
use crate::rbac::domain::forms::{
    FormProblem, FormRule, PERMISSION_NAME_MAX, review_http_uri, review_name, review_slug,
};

/// Table of permissions.
const TABLE: &str = "gp247_admin_permission";

/// Columns of the list: name and slug sort, all three search.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "name",
        label: "admin.permission.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "slug",
        label: "admin.permission.slug",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "http_uri",
        label: "admin.permission.http_uri",
        sortable: false,
        searchable: true,
    },
];

/// What the list allows; permissions are ordered by name.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "name",
    default_dir: SortDir::Asc,
};

/// A permission as the list and the edit panel show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct PermissionRow {
    /// Permission id.
    pub id: i32,
    /// Display name.
    pub name: String,
    /// Slug.
    pub slug: String,
    /// Stored `http_uri` (comma separated entries).
    pub http_uri: Option<String>,
}

/// A permission as the form submits it.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionInput {
    /// Display name.
    pub name: String,
    /// Slug.
    pub slug: String,
    /// Entries picked or typed (`GET::gp247_admin/role`).
    pub http_uri: Vec<String>,
}

/// A permission checked against the field rules.
struct Reviewed {
    name: String,
    slug: String,
    http_uri: String,
}

/// Rows matching the keyword.
fn matching(query: &ListQuery) -> db::Builder {
    db::table(TABLE)
        .select(["id", "name", "slug", "http_uri"])
        .filter(keyword_filter(&LIST, query))
}

/// A page of permissions.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<PermissionRow>> {
    ordered(matching(query), query)
        .paginate::<PermissionRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the permissions in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery) -> laravel::Result<Vec<i32>> {
    ordered(matching(query), query).pluck::<i32>("id").await
}

/// Number of matching permissions.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery) -> laravel::Result<u64> {
    matching(query).count().await
}

/// The permission `id`.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: i32) -> laravel::Result<Option<PermissionRow>> {
    db::table(TABLE)
        .select(["id", "name", "slug", "http_uri"])
        .filter(col("id").eq(id))
        .first::<PermissionRow>()
        .await
}

/// Checks the fields of a submitted permission.
fn review(input: &PermissionInput) -> Result<Reviewed, Vec<FormProblem>> {
    let mut problems = Vec::new();
    let name =
        review_name(&input.name, PERMISSION_NAME_MAX).map_err(|rule| problems.push(FormProblem::new("name", rule)));
    let slug = review_slug(&input.slug).map_err(|rule| problems.push(FormProblem::new("slug", rule)));
    let http_uri = review_http_uri(&input.http_uri).map_err(|rule| problems.push(FormProblem::new("http_uri", rule)));
    match (name, slug, http_uri) {
        (Ok(name), Ok(slug), Ok(http_uri)) => Ok(Reviewed { name, slug, http_uri }),
        _ => Err(problems),
    }
}

/// Problems for a name or slug another permission already uses.
async fn taken(permission: &Reviewed, except: Option<i32>) -> laravel::Result<Vec<FormProblem>> {
    let mut problems = Vec::new();
    for (field, value) in [("name", &permission.name), ("slug", &permission.slug)] {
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

/// Creates a permission.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn create(input: &PermissionInput) -> laravel::Result<Result<i32, Vec<FormProblem>>> {
    let permission = match review(input) {
        Ok(permission) => permission,
        Err(problems) => return Ok(Err(problems)),
    };
    let problems = taken(&permission, None).await?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let now = laravel::now();
    let inserted = db::table(TABLE)
        .insert_get_id(
            values! {
                name: permission.name.as_str(),
                slug: permission.slug.as_str(),
                http_uri: permission.http_uri.as_str(),
                created_at: now.clone(),
                updated_at: now,
            },
            "id",
        )
        .await;
    let id = match inserted {
        Ok(id) => id,
        // WHY: two administrators may create the same name or slug at once; the unique index decides.
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(taken(&permission, None).await?)),
        Err(error) => return Err(error),
    };
    let id = i32::try_from(id).map_err(|_| DomainError::Conflict("permission id out of range".into()))?;
    invalidate().await?;
    Ok(Ok(id))
}

/// Changes permission `id`.
///
/// # Errors
///
/// Outer: `404` for an unknown permission; database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(id: i32, input: &PermissionInput) -> laravel::Result<Result<(), Vec<FormProblem>>> {
    if find(id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    let permission = match review(input) {
        Ok(permission) => permission,
        Err(problems) => return Ok(Err(problems)),
    };
    let problems = taken(&permission, Some(id)).await?;
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let saved = db::table(TABLE)
        .filter(col("id").eq(id))
        .update(values! {
            name: permission.name.as_str(),
            slug: permission.slug.as_str(),
            http_uri: permission.http_uri.as_str(),
            updated_at: laravel::now(),
        })
        .await;
    match saved {
        Ok(_) => {}
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(taken(&permission, Some(id)).await?)),
        Err(error) => return Err(error),
    }
    invalidate().await?;
    Ok(Ok(()))
}

/// Deletes the permissions `ids` and every grant of them to roles and administrators.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn delete(ids: &[i32]) -> laravel::Result<u64> {
    let ids = distinct(ids);
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = db::transaction(async |_| {
        db::table("gp247_admin_role_permission")
            .filter(col("permission_id").is_in(&ids))
            .delete()
            .await?;
        db::table("gp247_admin_user_permission")
            .filter(col("permission_id").is_in(&ids))
            .delete()
            .await?;
        db::table(TABLE).filter(col("id").is_in(&ids)).delete().await
    })
    .await?;
    if deleted > 0 {
        invalidate().await?;
    }
    Ok(deleted)
}
