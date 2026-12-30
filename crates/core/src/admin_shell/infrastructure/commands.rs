//! `gp247:admin-create`: the first administrator of a new site (minimal form; US-CLI-003 extends it).
//!
//! The password is asked for with a hidden prompt or read from stdin (`--password-stdin`), never taken as an
//! argument, so it does not end up in the shell history or the process list.
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-story US-CLI-005
// @aidlc-adr ADR-admin-shell-admin-authentication
// @aidlc-adr ADR-system-cli-command-output-envelope
// @aidlc-adr ADR-system-cli-password-input

use laravel::console::{Console, PromptError, command};
use laravel::db;
use laravel::hash::Password;
use laravel::model::create;
use laravel::validation::{InvalidInput, Rule, Rules, ValidationError};
use serde_json::json;

use super::models::AdminUser;
use crate::admin_shell::application::password_policy::{ADMIN_AUDIENCE, password_rule_for};
use crate::admin_shell::domain::admin_account::{is_plausible_email, is_valid_username};
use crate::kernel::prefixed_id::UlidIdGenerator;
use crate::rbac::application::seed::assign_role;
use crate::rbac::infrastructure::commands::role_for_new_account;
use crate::system_cli::{
    CommandReport, ErrorCode, OutputFormat, PasswordInput, Precondition, read_password, run_reported,
};

/// Prefix of administrator ids (S-Cart PHP `gp247_generate_id('AU')`).
pub const ADMIN_ID_PREFIX: &str = "AU";

/// Account to create.
#[derive(Debug)]
pub struct NewAdministrator {
    /// Login name.
    pub username: String,
    /// Address of reset links.
    pub email: String,
    /// Display name; the login name when empty.
    pub name: Option<String>,
    /// Password exactly as typed.
    pub password: Password,
}

/// Creates an active administrator after checking the login name, the email, that neither is taken, and the
/// password against the administrators' policy; never changes an existing account.
///
/// # Errors
///
/// The outer error reports database or configuration failures; the inner one every field problem found
/// (nothing was written).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub async fn create_administrator(account: &NewAdministrator) -> laravel::Result<Result<AdminUser, InvalidInput>> {
    let username = account.username.trim();
    let email = account.email.trim();
    let mut errors = InvalidInput::new();
    if !is_valid_username(username) {
        errors.add(
            "username",
            "The username must be 3 to 100 characters: letters, digits, @, . or _.",
        );
    } else if username_taken(username).await? {
        errors.add("username", "This username is already taken.");
    }
    if !is_plausible_email(email) {
        errors.add("email", "The email must be a valid address of at most 150 characters.");
    } else if email_taken(email).await? {
        errors.add("email", "This email is already used by another administrator.");
    }
    check_password(&account.password, &mut errors).await?;
    if !errors.is_empty() {
        return Ok(Err(errors));
    }
    let id: String = UlidIdGenerator.next(ADMIN_ID_PREFIX)?.into();
    let name = account
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(username);
    let user = create!(AdminUser {
        id: &id,
        username: username,
        password: &account.password,
        name: name,
        email: email,
    })
    .await?;
    Ok(Ok(user))
}

/// Whether another administrator already uses `username`, in any letter case.
async fn username_taken(username: &str) -> laravel::Result<bool> {
    // WHY: `Owner` and `owner` would look like one account in the admin lists; refuse such near-duplicates.
    let count = db::query!("SELECT COUNT(*) FROM gp247_admin_user WHERE LOWER(username) = LOWER({username})")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(count > 0)
}

/// Whether another administrator already uses `email` (compared case-insensitively).
async fn email_taken(email: &str) -> laravel::Result<bool> {
    let count = db::query!("SELECT COUNT(*) FROM gp247_admin_user WHERE LOWER(email) = LOWER({email})")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(count > 0)
}

/// Adds the policy's messages for `password` to `errors`.
pub(crate) async fn check_password(password: &Password, errors: &mut InvalidInput) -> laravel::Result<()> {
    for message in password_problems(password).await? {
        errors.add("password", message);
    }
    Ok(())
}

/// Messages of the administrators' policy in force that `password` breaks; empty when it complies.
///
/// # Errors
///
/// Configuration or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub async fn password_problems(password: &Password) -> laravel::Result<Vec<String>> {
    let rules = Rules::new().field(
        "password",
        [Rule::required(), Rule::from(password_rule_for(ADMIN_AUDIENCE).await?)],
    );
    let mut input = serde_json::Map::new();
    input.insert("password".into(), password.as_str().into());
    match rules.validate(&input).await {
        Ok(()) => Ok(Vec::new()),
        Err(ValidationError::Invalid(found)) => Ok(found
            .errors()
            .iter()
            .flat_map(|(_, messages)| messages.iter().cloned())
            .collect()),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

/// Prompt of the password (and of its first entry with `--password-stdin` on a terminal).
pub const PASSWORD_PROMPT: &str = "Password of the new administrator";
/// Confirmation prompt with `--password-stdin` on a terminal.
pub const PASSWORD_AGAIN_PROMPT: &str = "Type the password again";
/// Command name.
const ADMIN_CREATE: &str = "gp247:admin-create";

/// Create an administrator account; the password is asked for (or read from stdin), never an argument.
#[command("gp247:admin-create")]
pub async fn admin_create(
    /// Login name (3-100 characters: letters, digits, @, . or _).
    #[arg(long)]
    username: String,
    /// Email that receives password reset links.
    #[arg(long)]
    email: String,
    /// Display name (defaults to the login name).
    #[arg(long)]
    name: Option<String>,
    /// Role slug to give the account (defaults to `administrator` while no administrator holds it yet).
    #[arg(long)]
    role: Option<String>,
    /// Read the password from stdin (one line); on a terminal, ask for it twice without echo.
    #[arg(long)]
    password_stdin: bool,
    #[command(flatten)] format: OutputFormat,
    console: &mut Console,
) -> laravel::Result<u8> {
    let mut report = CommandReport::new(ADMIN_CREATE, format);
    run_reported(console, &mut report, async |console, report| {
        // WHY: no production block (rule data-safety D2) — it only inserts a new account and refuses existing
        // names and emails, and a fresh production install needs it.
        if let Some(code) = report.require(console, Precondition::Installed).await {
            return Ok(code);
        }
        // WHY: an unknown role is refused before the account exists, so a typo never leaves an account without rights.
        let role = match role_for_new_account(role).await? {
            Ok(role) => role,
            Err(error) => {
                let message = error.to_string();
                let data = json!({ "errors": { "role": [message] } });
                return Ok(report.failure(console, ErrorCode::INVALID_INPUT, &message, data));
            }
        };
        let password = match new_password(console, password_stdin).await? {
            PasswordInput::Given(password) => password,
            PasswordInput::Missing => {
                return Ok(report.failure(
                    console,
                    ErrorCode::PASSWORD_REQUIRED,
                    "Type the password at the prompt, or pipe it with --password-stdin.",
                    json!(null),
                ));
            }
            PasswordInput::Mismatch => {
                let message = "The two passwords differ.";
                let data = json!({ "errors": { "password": [message] } });
                return Ok(report.failure(console, ErrorCode::INVALID_INPUT, message, data));
            }
        };
        let account = NewAdministrator {
            username,
            email,
            name,
            password: Password::from(password),
        };
        let user = match create_administrator(&account).await? {
            Ok(user) => user,
            Err(errors) => return Ok(report.invalid_input(console, &errors)),
        };
        match &role {
            Some(slug) => {
                if let Err(error) = assign_role(&user.username, slug).await? {
                    let message = error.to_string();
                    return Ok(report.failure(console, ErrorCode::INVALID_INPUT, &message, json!(null)));
                }
            }
            // WHY: without a role the account can open nothing until one is given, so say how.
            None => report.warn(
                console,
                format!(
                    "`{0}` holds no role yet; give one with `gp247:admin-role {0} <slug>`.",
                    user.username
                ),
            ),
        }
        Ok(report.success(
            console,
            json!({ "id": user.id, "username": user.username, "email": user.email, "role": role }),
            |console| {
                console.success(format!("Administrator `{}` created.", user.username));
                if let Some(slug) = &role {
                    console.success(format!("`{}` now holds the role `{slug}`.", user.username));
                }
            },
        ))
    })
    .await
}

/// The new password: one hidden prompt by default (asked again while empty), or `--password-stdin`;
/// `Missing` when there was no terminal to ask on and nothing on stdin.
async fn new_password(console: &mut Console, from_stdin: bool) -> laravel::Result<PasswordInput> {
    if from_stdin {
        return read_password(console, PASSWORD_PROMPT, PASSWORD_AGAIN_PROMPT).await;
    }
    match console.password(PASSWORD_PROMPT).required(true).await {
        Ok(password) if !password.is_empty() => Ok(PasswordInput::Given(password)),
        Ok(_) | Err(PromptError::NonInteractive(_)) => Ok(PasswordInput::Missing),
        Err(error) => Err(error.into()),
    }
}
