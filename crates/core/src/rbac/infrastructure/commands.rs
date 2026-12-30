//! Console commands of `rbac`: seeding the default roles and permissions, and giving an administrator a role.
//! Neither changes nor removes existing rows (rule data-safety D2: no production block needed). Both speak the
//! shared output contract (`--json`, stable error codes).
// @aidlc-unit rbac
// @aidlc-story US-RBAC-003
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-system-cli-command-output-envelope

use laravel::console::{Console, command};
use laravel::db;
use serde_json::json;

use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::rbac::application::seed::{AssignRoleError, assign_role, role_exists, seed_rbac, seed_rbac_if_new};
use crate::rbac::domain::guard::ADMINISTRATOR;
use crate::system_cli::infrastructure::commands::USER_NOT_FOUND;
use crate::system_cli::{CommandReport, ErrorCode, OutputFormat, Precondition, run_reported};

/// The admin prefix without slashes, as permissions store it.
fn permission_prefix() -> String {
    let config = laravel::config();
    normalize_prefix(&config.section::<CoreConfig>().admin_prefix)
        .trim_matches('/')
        .to_string()
}

/// Add the default roles and permissions that are missing; existing ones are never changed.
#[command("gp247:seed-rbac")]
pub async fn seed_rbac_command(#[command(flatten)] format: OutputFormat, console: &mut Console) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:seed-rbac", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        let seeded = seed_rbac(&permission_prefix()).await?;
        let data = json!({ "roles": seeded.roles, "permissions": seeded.permissions });
        Ok(report.success(console, data, |console| {
            console.info(format!(
                "Added {} role(s) and {} permission(s).",
                seeded.roles, seeded.permissions
            ));
        }))
    })
    .await
}

/// Give an administrator a role; the roles they already hold are kept.
#[command("gp247:admin-role")]
pub async fn admin_role_command(
    /// Login name of the administrator.
    username: String,
    /// Slug of the role (for example `administrator`, `view.all`).
    role: String,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new("gp247:admin-role", format);
    run_reported(console, &mut report, async |console, report| {
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        Ok(match assign_role(&username, &role).await? {
            Ok(added) => report.success(
                console,
                json!({ "username": username, "role": role, "added": added }),
                |console| {
                    if added {
                        console.success(format!("`{username}` now holds the role `{role}`."));
                    } else {
                        console.info(format!("`{username}` already holds the role `{role}`."));
                    }
                },
            ),
            Err(error @ AssignRoleError::UnknownAdministrator(_)) => {
                report.failure(console, USER_NOT_FOUND, &error.to_string(), json!(null))
            }
            Err(error @ AssignRoleError::UnknownRole(_)) => {
                let message = error.to_string();
                let data = json!({ "errors": { "role": [message] } });
                report.failure(console, ErrorCode::INVALID_INPUT, &message, data)
            }
        })
    })
    .await
}

/// The role a new account gets without `--role`: `administrator` while no administrator holds it, so the first
/// account of a site can manage it; none afterwards, so later accounts start without rights.
///
/// # Errors
///
/// Database errors.
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn default_role_of_new_account() -> laravel::Result<Option<String>> {
    let holders = db::query!(
        "SELECT COUNT(*)::int8 FROM gp247_admin_role_user ru
         JOIN gp247_admin_role r ON r.id = ru.role_id WHERE r.slug = {ADMINISTRATOR}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    Ok((holders == 0).then(|| ADMINISTRATOR.to_string()))
}

/// The role a new account will get: `requested` when such a role exists, else the default of
/// [`default_role_of_new_account`]. A site without any role is seeded first, so `administrator` exists.
///
/// # Errors
///
/// [`AssignRoleError::UnknownRole`] for a requested role that does not exist (inner); database or cache
/// errors (outer).
///
/// AI-DLC: unit rbac · story US-RBAC-003
pub async fn role_for_new_account(
    requested: Option<String>,
) -> laravel::Result<Result<Option<String>, AssignRoleError>> {
    seed_rbac_if_new(&permission_prefix()).await?;
    match requested {
        Some(role) if role_exists(&role).await? => Ok(Ok(Some(role))),
        Some(role) => Ok(Err(AssignRoleError::UnknownRole(role))),
        None => default_role_of_new_account().await.map(Ok),
    }
}
