//! Administrators screen service (US-RBAC-003, S-Cart PHP `UserController`): list, read, create, change and
//! delete administrator accounts with their roles and direct permissions. Passwords follow the administrators'
//! policy; nobody deletes, locks or demotes their own account, or sets their own password or email here; only an
//! administrator changes administrators; the site always keeps an active administrator. Writes run in one
//! transaction, serialised on the `administrator` role, and bump the RBAC version after the commit.
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-RBAC-management-administrator-only
// @aidlc-adr ADR-rbac-permission-route-picker

use laravel::db::{self, col, values};
use laravel::hash::Password;
use laravel::model::{create, update};
use laravel::pagination::Paginator;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::manage::{Actor, active_administrator_ids, all_exist, distinct, invalidate, lock_administrators, ordered};
use super::snapshot::RbacStore;
use crate::admin_shell::application::list_search::keyword_filter;
use crate::admin_shell::domain::admin_account::{is_plausible_email, is_valid_username};
use crate::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use crate::admin_shell::infrastructure::commands::{ADMIN_ID_PREFIX, check_password};
use crate::admin_shell::infrastructure::models::{ACTIVE_STATUS, AdminUser};
use crate::kernel::prefixed_id::UlidIdGenerator;
use crate::rbac::domain::forms::{FormProblem, FormRule, USER_NAME_MAX, review_name};
use crate::rbac::domain::guard::{
    ADMINISTRATOR, AccountChange, GuardError, VIEW_ALL, check_account_change, check_email_change,
    check_password_change, check_privileged_change, sole_role,
};
use crate::rbac::infrastructure::events::{AdminUserCreated, AdminUserDeleted};

/// Table of administrator accounts.
const TABLE: &str = "gp247_admin_user";
/// `status` of a locked account.
const LOCKED_STATUS: i32 = 0;

/// Columns of the list: login name, name and email sort and search.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "username",
        label: "admin.user.username",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "name",
        label: "admin.user.name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "email",
        label: "admin.user.email",
        sortable: true,
        searchable: true,
    },
];

/// What the list allows; accounts are ordered by login name.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "username",
    default_dir: SortDir::Asc,
};

/// An account as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct UserRow {
    /// Account id (`AU…`).
    pub id: String,
    /// Login name.
    pub username: String,
    /// Display name.
    pub name: String,
    /// Email.
    pub email: String,
    /// `1` active, anything else locked.
    pub status: i32,
}

/// An account as the edit panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDetail {
    /// Account id.
    pub id: String,
    /// Login name.
    pub username: String,
    /// Display name.
    pub name: String,
    /// Email.
    pub email: String,
    /// The account may sign in.
    pub active: bool,
    /// Ids of its roles, as text.
    pub role_ids: Vec<String>,
    /// Ids of its direct permissions, as text.
    pub permission_ids: Vec<String>,
}

/// An account as the form submits it.
///
/// AI-DLC: unit rbac · story US-RBAC-003
#[derive(Debug, Clone)]
pub struct UserInput {
    /// Login name (fixed once created; ignored on change).
    pub username: String,
    /// Display name.
    pub name: String,
    /// Email.
    pub email: String,
    /// New password; `None` keeps the current one (required when creating).
    pub password: Option<Password>,
    /// The account may sign in.
    pub active: bool,
    /// Ids of its roles.
    pub role_ids: Vec<i32>,
    /// Ids of its direct permissions.
    pub permission_ids: Vec<i32>,
}

/// Rows matching the keyword.
fn matching(query: &ListQuery) -> db::Builder {
    db::table(TABLE)
        .select(["id", "username", "name", "email", "status"])
        .filter(keyword_filter(&LIST, query))
}

/// A page of accounts.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery) -> laravel::Result<Paginator<UserRow>> {
    ordered(matching(query), query)
        .paginate::<UserRow>(query.per_page)
        .page(query.page)
        .await
}

/// Ids of the accounts in list order.
///
/// # Errors
///
/// Database failures.
pub async fn listed_ids(query: &ListQuery) -> laravel::Result<Vec<String>> {
    ordered(matching(query), query).pluck::<String>("id").await
}

/// Number of matching accounts.
///
/// # Errors
///
/// Database failures.
pub async fn count(query: &ListQuery) -> laravel::Result<u64> {
    matching(query).count().await
}

/// The account `id` with its roles and direct permissions.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str) -> laravel::Result<Option<UserDetail>> {
    let Some(row) = db::table(TABLE)
        .select(["id", "username", "name", "email", "status"])
        .filter(col("id").eq(id))
        .first::<UserRow>()
        .await?
    else {
        return Ok(None);
    };
    let role_ids = db::query!("SELECT role_id::text FROM gp247_admin_role_user WHERE user_id = {id} ORDER BY role_id")
        .select_as::<String>()
        .await?;
    let permission_ids = db::query!(
        "SELECT permission_id::text FROM gp247_admin_user_permission WHERE user_id = {id} ORDER BY permission_id"
    )
    .select_as::<String>()
    .await?;
    Ok(Some(UserDetail {
        active: row.status == ACTIVE_STATUS,
        id: row.id,
        username: row.username,
        name: row.name,
        email: row.email,
        role_ids,
        permission_ids,
    }))
}

/// Fields of an account checked against the rules.
struct Reviewed {
    username: String,
    name: String,
    email: String,
    role_ids: Vec<i32>,
    permission_ids: Vec<i32>,
}

/// Checks the fields, the password (when given or `required`) and that the chosen roles and permissions exist;
/// `except` is the account being changed. Choosing `administrator` or `view.all` keeps only that role and no
/// direct permission ([`sole_role`]).
async fn review(
    input: &UserInput,
    except: Option<&str>,
    required_password: bool,
) -> laravel::Result<Result<Reviewed, Vec<FormProblem>>> {
    let mut problems = Vec::new();
    let username = input.username.trim().to_string();
    if except.is_none() {
        if !is_valid_username(&username) {
            problems.push(FormProblem::new("username", FormRule::BadUsername));
        } else if taken("username", &username, None).await? {
            problems.push(FormProblem::new("username", FormRule::Taken));
        }
    }
    let name = match review_name(&input.name, USER_NAME_MAX) {
        Ok(name) => name,
        Err(FormRule::Empty) => username.clone(),
        Err(rule) => {
            problems.push(FormProblem::new("name", rule));
            String::new()
        }
    };
    let email = input.email.trim().to_string();
    if !is_plausible_email(&email) {
        problems.push(FormProblem::new("email", FormRule::BadEmail));
    } else if taken("email", &email, except).await? {
        problems.push(FormProblem::new("email", FormRule::Taken));
    }
    match &input.password {
        Some(password) => {
            let mut errors = InvalidInput::new();
            check_password(password, &mut errors).await?;
            for (_, messages) in errors.errors() {
                for message in messages {
                    problems.push(FormProblem::new("password", FormRule::Password(message.clone())));
                }
            }
        }
        None if required_password => problems.push(FormProblem::new("password", FormRule::Empty)),
        None => {}
    }
    let role_ids = distinct(&input.role_ids);
    if !all_exist("gp247_admin_role", &role_ids).await? {
        problems.push(FormProblem::new("role_ids", FormRule::Unknown));
    }
    let permission_ids = distinct(&input.permission_ids);
    if !all_exist("gp247_admin_permission", &permission_ids).await? {
        problems.push(FormProblem::new("permission_ids", FormRule::Unknown));
    }
    if !problems.is_empty() {
        return Ok(Err(problems));
    }
    let (role_ids, permission_ids) =
        match sole_role(&role_ids, administrator_role_id().await?, role_id(VIEW_ALL).await?) {
            Some(role) => (vec![role], Vec::new()),
            None => (role_ids, permission_ids),
        };
    Ok(Ok(Reviewed {
        username,
        name,
        email,
        role_ids,
        permission_ids,
    }))
}

/// Whether another account uses `value` in `column` (`username` or `email`), in any letter case.
async fn taken(column: &'static str, value: &str, except: Option<&str>) -> laravel::Result<bool> {
    let except = except.unwrap_or_default();
    let count =
        match column {
            "username" => db::query!(
                "SELECT COUNT(*)::int8 FROM gp247_admin_user WHERE LOWER(username) = LOWER({value}) AND id <> {except}"
            )
            .scalar::<i64>()
            .await?,
            _ => {
                db::query!(
                    "SELECT COUNT(*)::int8 FROM gp247_admin_user WHERE LOWER(email) = LOWER({value}) AND id <> {except}"
                )
                .scalar::<i64>()
                .await?
            }
        };
    Ok(count.unwrap_or_default() > 0)
}

/// Id of the `administrator` role, if seeded.
async fn administrator_role_id() -> laravel::Result<Option<i32>> {
    role_id(ADMINISTRATOR).await
}

/// Id of the role `slug`, if it exists.
async fn role_id(slug: &str) -> laravel::Result<Option<i32>> {
    db::query!("SELECT id FROM gp247_admin_role WHERE slug = {slug}")
        .scalar::<i32>()
        .await
}

/// A guard refusal as a form problem.
fn refused(field: &'static str, error: GuardError) -> Vec<FormProblem> {
    vec![FormProblem::new(field, FormRule::Guard(error))]
}

/// Creates an account with its roles and direct permissions; giving `administrator` needs an administrator.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn create(actor: &Actor, input: &UserInput) -> laravel::Result<Result<String, Vec<FormProblem>>> {
    let account = match review(input, None, true).await? {
        Ok(account) => account,
        Err(problems) => return Ok(Err(problems)),
    };
    let admin_role = administrator_role_id().await?;
    let grants_administrator = admin_role.is_some_and(|role| account.role_ids.contains(&role));
    if let Err(error) = check_privileged_change(actor.administrator, grants_administrator) {
        return Ok(Err(refused("role_ids", error)));
    }
    let Some(password) = input.password.as_ref() else {
        return Ok(Err(vec![FormProblem::new("password", FormRule::Empty)]));
    };
    let id: String = UlidIdGenerator.next(ADMIN_ID_PREFIX)?.into();
    let status = if input.active { ACTIVE_STATUS } else { LOCKED_STATUS };
    let created = db::transaction(async |_| {
        let mut user = create!(AdminUser {
            id: &id,
            username: account.username.as_str(),
            password: password,
            name: account.name.as_str(),
            email: account.email.as_str(),
        })
        .await?;
        if status != ACTIVE_STATUS {
            update!(user { status: status }).await?;
        }
        replace_grants(&id, &account).await?;
        Ok(())
    })
    .await;
    match created {
        Ok(()) => {}
        // WHY: two administrators may create the same login name or email at once; the unique index decides, and
        // checking again names the field that lost.
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(lost_race(input, None, "username").await?)),
        Err(error) => return Err(error),
    }
    invalidate().await?;
    // WHY read now: listeners read the grants in the background, and whoever asks meanwhile gets the ones from before,
    // which do not know the new account.
    laravel::resolve::<RbacStore>().await?.current().await?;
    let event = AdminUserCreated {
        id: id.clone(),
        name: account.name,
        author: actor.id.clone(),
    };
    if let Err(error) = event.dispatch().await {
        tracing::warn!(%error, admin = %id, "a listener of the new account failed; the account stays");
    }
    Ok(Ok(id))
}

/// Changes account `id`: name, email, password (when given), status, roles and direct permissions.
///
/// # Errors
///
/// Outer: `404` for an unknown account; database failures. Inner: refused fields or guards (nothing was written).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn update(actor: &Actor, id: &str, input: &UserInput) -> laravel::Result<Result<(), Vec<FormProblem>>> {
    let Some(current) = find(id).await? else {
        return Err(laravel::abort(404));
    };
    let own = actor.id == current.id;
    if let Err(error) = check_password_change(own, input.password.is_some()) {
        return Ok(Err(refused("password", error)));
    }
    if let Err(error) = check_email_change(own, input.email.trim() != current.email) {
        return Ok(Err(refused("email", error)));
    }
    let account = match review(input, Some(id), false).await? {
        Ok(account) => account,
        Err(problems) => return Ok(Err(problems)),
    };
    let admin_role = administrator_role_id().await?.map(|role| role.to_string());
    let held_before = admin_role.as_ref().is_some_and(|role| current.role_ids.contains(role));
    let held_after = admin_role
        .as_ref()
        .is_some_and(|role| account.role_ids.iter().any(|id| &id.to_string() == role));
    if let Err(error) = check_privileged_change(actor.administrator, held_before || held_after) {
        return Ok(Err(refused("role_ids", error)));
    }
    let saved = db::transaction(async |_| {
        lock_administrators().await?;
        // WHY: the account read before the lock may be stale (another administrator may have changed its roles or
        // status since); the guards decide on what is stored now.
        let Some(current) = find(id).await? else {
            return Err(laravel::abort(404));
        };
        let held_before = admin_role.as_ref().is_some_and(|role| current.role_ids.contains(role));
        if let Err(error) = check_privileged_change(actor.administrator, held_before || held_after) {
            return Ok(Err(refused("role_ids", error)));
        }
        let active_administrators = u64::try_from(active_administrator_ids().await?.len()).unwrap_or(u64::MAX);
        let change = AccountChange {
            own: actor.id == id,
            administrator_before: held_before && current.active,
            administrator_after: held_after && input.active,
            removed: current.active && !input.active,
            active_administrators,
        };
        if let Err(error) = check_account_change(change) {
            let field = if change.removed { "active" } else { "role_ids" };
            return Ok(Err(refused(field, error)));
        }
        let status = if input.active { ACTIVE_STATUS } else { LOCKED_STATUS };
        db::table(TABLE)
            .filter(col("id").eq(id))
            .update(values! {
                name: account.name.as_str(),
                email: account.email.as_str(),
                status: status,
                updated_at: laravel::now(),
            })
            .await?;
        if let Some(password) = input.password.as_ref() {
            let mut user = AdminUser::query()
                .filter(AdminUser::id.eq(id))
                .first()
                .await?
                .ok_or_else(|| laravel::abort(404))?;
            update!(user { password: password }).await?;
        }
        replace_grants(id, &account).await?;
        Ok(Ok(()))
    })
    .await;
    let saved = match saved {
        Ok(saved) => saved,
        Err(error) if db::is_unique_violation(&error) => return Ok(Err(lost_race(input, Some(id), "email").await?)),
        Err(error) => return Err(error),
    };
    if saved.is_ok() {
        invalidate().await?;
    }
    Ok(saved)
}

/// The fields refused after a unique index rejected the write: checked again, or `fallback` when the check now passes.
async fn lost_race(
    input: &UserInput,
    except: Option<&str>,
    fallback: &'static str,
) -> laravel::Result<Vec<FormProblem>> {
    Ok(match review(input, except, false).await? {
        Err(problems) => problems,
        Ok(_) => vec![FormProblem::new(fallback, FormRule::Taken)],
    })
}

/// Replaces the account's roles and direct permissions.
async fn replace_grants(id: &str, account: &Reviewed) -> laravel::Result<()> {
    db::table("gp247_admin_role_user")
        .filter(col("user_id").eq(id))
        .delete()
        .await?;
    for &role_id in &account.role_ids {
        db::query!(
            "INSERT INTO gp247_admin_role_user (role_id, user_id, created_at, updated_at)
             VALUES ({role_id}, {id}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))"
        )
        .update()
        .await?;
    }
    db::table("gp247_admin_user_permission")
        .filter(col("user_id").eq(id))
        .delete()
        .await?;
    for &permission_id in &account.permission_ids {
        db::query!(
            "INSERT INTO gp247_admin_user_permission (user_id, permission_id, created_at, updated_at)
             VALUES ({id}, {permission_id}, CURRENT_TIMESTAMP(0), CURRENT_TIMESTAMP(0))"
        )
        .update()
        .await?;
    }
    Ok(())
}

/// Deletes the accounts `ids` with their grants; refused (nothing deleted) when one is the actor's own, an
/// administrator and the actor is not one, or the deletion would leave no active administrator.
///
/// # Errors
///
/// Outer: database failures. Inner: the guard that refused.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn delete(actor: &Actor, ids: &[String]) -> laravel::Result<Result<u64, GuardError>> {
    let ids = distinct(ids);
    if ids.is_empty() {
        return Ok(Ok(0));
    }
    if ids.contains(&actor.id) {
        return Ok(Err(GuardError::OwnAccount));
    }
    let deleted = db::transaction(async |_| {
        lock_administrators().await?;
        let administrators = active_administrator_ids().await?;
        let any_administrator = administrator_holders(&ids).await?;
        if let Err(error) = check_privileged_change(actor.administrator, any_administrator) {
            return Ok(Err(error));
        }
        let remaining = administrators.iter().filter(|id| !ids.contains(id)).count();
        if !administrators.is_empty() && remaining == 0 {
            return Ok(Err(GuardError::LastAdministrator));
        }
        let names = db::table(TABLE)
            .filter(col("id").is_in(&ids))
            .select(["id", "name"])
            .get::<(String, String)>()
            .await?;
        db::table("gp247_admin_role_user")
            .filter(col("user_id").is_in(&ids))
            .delete()
            .await?;
        db::table("gp247_admin_user_permission")
            .filter(col("user_id").is_in(&ids))
            .delete()
            .await?;
        let count = db::table(TABLE).filter(col("id").is_in(&ids)).delete().await?;
        Ok(Ok((count, names)))
    })
    .await?;
    let (count, names) = match deleted {
        Ok(deleted) => deleted,
        Err(error) => return Ok(Err(error)),
    };
    if count > 0 {
        invalidate().await?;
    }
    for (id, name) in names {
        let event = AdminUserDeleted {
            id,
            name,
            author: actor.id.clone(),
        };
        if let Err(error) = event.dispatch().await {
            tracing::warn!(%error, "a listener of the deleted account failed; the account is gone");
        }
    }
    Ok(Ok(count))
}

/// Whether one of the accounts `ids` holds the `administrator` role (active or locked).
async fn administrator_holders(ids: &[String]) -> laravel::Result<bool> {
    let Some(role) = administrator_role_id().await? else {
        return Ok(false);
    };
    db::table("gp247_admin_role_user")
        .filter(col("role_id").eq(role))
        .filter(col("user_id").is_in(ids))
        .exists()
        .await
}
