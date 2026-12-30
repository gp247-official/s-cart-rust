//! Installs a site: migrations, then all its data and the first administrator in one transaction. Only adds; a site
//! that is already installed is never touched.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-fresh-install-upgrade-baseline
// @aidlc-adr ADR-installer-deploy-install-state-and-idempotency

use laravel::db;
use laravel::hash::Password;
use laravel::validation::{InvalidInput, Rule, Rules, ValidationError};

use super::migrator::{InstallationLock, MigrationFailed, run_pending_migrations};
use super::refresh::refresh_shared_caches;
use super::steps::{InstallContext, InstallSteps, StepFailed, StepReport};
use super::update::UpdatePlan;
use crate::admin_shell::application::password_policy::{ADMIN_AUDIENCE, admin_audience, password_rule, policy_for};
use crate::admin_shell::domain::admin_account::{is_plausible_email, is_valid_username};
use crate::admin_shell::domain::password_policy::PasswordPolicy;
use crate::admin_shell::infrastructure::commands::{NewAdministrator, create_administrator};
use crate::kernel::DomainError;
use crate::rbac::application::manage::active_administrator_ids;
use crate::rbac::application::seed::assign_role;
use crate::rbac::domain::guard::ADMINISTRATOR;
use crate::system_cli::domain::generated_password::generate;
use crate::system_cli::{InstallProbe, InstallState};

/// The first administrator, checked by [`FirstAdministrator::new`].
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub struct FirstAdministrator {
    username: String,
    email: String,
    password: String,
    generated: bool,
}

impl FirstAdministrator {
    /// Checks the account against the administrators' policy in force; without `password` one is generated.
    ///
    /// # Errors
    ///
    /// The outer error reports database failures; the inner one every field problem found.
    pub async fn new(
        username: &str,
        email: &str,
        password: Option<String>,
        state: InstallState,
    ) -> laravel::Result<Result<Self, InvalidInput>> {
        let (username, email) = (username.trim(), email.trim());
        let mut errors = InvalidInput::new();
        if !is_valid_username(username) {
            errors.add(
                "admin-username",
                "The username must be 3 to 100 characters: letters, digits, @, . or _.",
            );
        }
        if email.is_empty() {
            errors.add(
                "admin-email",
                "Give the administrator's email with --admin-email; password reset links go there.",
            );
        } else if !is_plausible_email(email) {
            errors.add(
                "admin-email",
                "The email must be a valid address of at most 150 characters.",
            );
        }
        let policy = policy(state).await?;
        let generated = password.is_none();
        let password = match password {
            Some(password) => {
                for problem in problems(&policy, &password).await? {
                    errors.add("password", problem);
                }
                password
            }
            None => generate(&policy, laravel::str::password).ok_or_else(|| {
                DomainError::invalid("password", "could not generate a password satisfying the policy")
            })?,
        };
        Ok(if errors.is_empty() {
            Ok(Self {
                username: username.to_string(),
                email: email.to_string(),
                password,
                generated,
            })
        } else {
            Err(errors)
        })
    }
}

/// The administrators' policy: the saved one when the tables exist, else the default of a new site.
async fn policy(state: InstallState) -> laravel::Result<PasswordPolicy> {
    if state == InstallState::Empty {
        Ok(admin_audience().defaults)
    } else {
        policy_for(ADMIN_AUDIENCE).await
    }
}

/// Messages of `policy` that `password` breaks.
async fn problems(policy: &PasswordPolicy, password: &str) -> laravel::Result<Vec<String>> {
    let rules = Rules::new().field("password", [Rule::required(), Rule::from(password_rule(policy))]);
    let mut input = serde_json::Map::new();
    input.insert("password".into(), password.into());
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

/// The account an install created.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub struct CreatedAdministrator {
    /// Login name.
    pub username: String,
    /// Email.
    pub email: String,
    /// The generated password, to show once; `None` when the owner chose it.
    pub password: Option<String>,
}

/// What an install did.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub struct InstallOutcome {
    /// Migrations that ran.
    pub migrations: Vec<String>,
    /// Rows each step added.
    pub steps: Vec<StepReport>,
    /// The first administrator; `None` when the database already had one.
    pub administrator: Option<CreatedAdministrator>,
    /// Whether an active account has the administrator role; without one nobody can manage the site.
    pub manageable: bool,
}

/// Why an install or update did not finish.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub enum Refused {
    /// Install: the site exists already. Nothing changed.
    AlreadyInstalled,
    /// Update: there is no site yet. Nothing changed.
    NotInstalled,
    /// Another install or update runs on this database. Nothing changed.
    Busy,
    /// Update: pending migrations lose data and nobody said that a backup exists. Nothing changed.
    BackupRequired(UpdatePlan),
    /// A listener of the change refused it (a backup that failed). Nothing changed.
    BeforeChange(laravel::Error),
    /// A migration failed; the ones before it stay applied and the next run continues.
    Migration(MigrationFailed),
    /// A step failed. Installing: no data was saved.
    Step(StepFailed),
    /// The first administrator is missing or was refused. No data was saved.
    Administrator(InvalidInput),
}

/// Whether the database has an administrator already.
///
/// # Errors
///
/// Database failures.
pub async fn has_administrator() -> laravel::Result<bool> {
    Ok(db::query!("SELECT COUNT(*)::int8 FROM gp247_admin_user")
        .scalar::<i64>()
        .await?
        .unwrap_or_default()
        > 0)
}

/// Installs the site on a database that has none.
///
/// Parameters: `steps` — data steps of every crate; `context` — what they need to know; `administrator` — the first
/// account, ignored when the database already has one.
///
/// # Errors
///
/// The outer error reports database failures; the inner one why nothing (or only migrations) was done.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub async fn install(
    steps: &InstallSteps,
    context: &InstallContext,
    administrator: Option<FirstAdministrator>,
) -> laravel::Result<Result<InstallOutcome, Refused>> {
    let Some(lock) = InstallationLock::acquire().await? else {
        return Ok(Err(Refused::Busy));
    };
    let outcome = install_locked(steps, context, administrator).await;
    lock.release().await;
    outcome
}

/// [`install`] while the lock is held.
async fn install_locked(
    steps: &InstallSteps,
    context: &InstallContext,
    administrator: Option<FirstAdministrator>,
) -> laravel::Result<Result<InstallOutcome, Refused>> {
    // WHY again: another install may have finished between the command's first look and the lock.
    if InstallProbe::state().await? == InstallState::Installed {
        return Ok(Err(Refused::AlreadyInstalled));
    }
    let migrations = match run_pending_migrations().await {
        Ok(migrations) => migrations,
        Err(failed) => return Ok(Err(Refused::Migration(failed))),
    };
    let mut refused = None;
    let saved = db::transaction(async |_tx| {
        let reports = match steps.run(context, false).await {
            Ok(reports) => reports,
            Err(failed) => return Err(stop(&mut refused, Refused::Step(failed))),
        };
        let created = match first_administrator(administrator).await? {
            Ok(created) => created,
            Err(errors) => return Err(stop(&mut refused, Refused::Administrator(errors))),
        };
        let manageable = !active_administrator_ids().await?.is_empty();
        Ok((reports, created, manageable))
    })
    .await;
    match (saved, refused) {
        (Ok((reports, administrator, manageable)), _) => {
            refresh_shared_caches().await;
            steps.refresh(false).await;
            tracing::info!(migrations = migrations.len(), "site installed");
            Ok(Ok(InstallOutcome {
                migrations,
                steps: reports,
                administrator,
                manageable,
            }))
        }
        (Err(_), Some(refused)) => Ok(Err(refused)),
        (Err(error), None) => Err(error),
    }
}

/// Keeps `reason` for the caller and gives the error that rolls the transaction back.
fn stop(refused: &mut Option<Refused>, reason: Refused) -> laravel::Error {
    *refused = Some(reason);
    laravel::Error::from(DomainError::Conflict("the installation was stopped".into()))
}

/// Creates the first administrator with the administrator role, unless the database already has an account.
async fn first_administrator(
    account: Option<FirstAdministrator>,
) -> laravel::Result<Result<Option<CreatedAdministrator>, InvalidInput>> {
    if has_administrator().await? {
        return Ok(Ok(None));
    }
    let Some(account) = account else {
        let mut errors = InvalidInput::new();
        errors.add("admin-email", "The site has no administrator yet; give --admin-email.");
        return Ok(Err(errors));
    };
    let created = create_administrator(&NewAdministrator {
        username: account.username.clone(),
        email: account.email.clone(),
        name: None,
        password: Password::from(account.password.clone()),
    })
    .await?;
    if let Err(errors) = created {
        return Ok(Err(errors));
    }
    assign_role(&account.username, ADMINISTRATOR)
        .await?
        .map_err(|error| DomainError::Conflict(error.to_string()))?;
    Ok(Ok(Some(CreatedAdministrator {
        username: account.username,
        email: account.email,
        password: account.generated.then_some(account.password),
    })))
}
