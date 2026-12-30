//! HTTP handlers of `plugin-manager` and the pieces they share: the acting administrator, the lifecycle service
//! and the translation of refused packages.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001

pub mod extensions;
pub mod keys;
pub mod online;
pub mod plugin_config;
pub mod services;

use laravel::container::Inject;

use laravel::validation::InvalidInput;

use crate::admin_shell::application::translator::Translator;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::plugin_manager::application::lifecycle::{ExtensionLifecycle, LifecycleError};
use crate::plugin_manager::application::records::Actor;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::rbac::application::manage::Actor as RbacActor;

/// The signed-in `user` as the author of an extension change; administrators only.
///
/// The route rule already keeps others out; this second check holds even if the rule is edited.
///
/// # Errors
///
/// `403` for anyone but an administrator (logged); the grants cannot be read.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub async fn administrator(user: &AdminUser) -> laravel::Result<Actor> {
    let actor = RbacActor::of(user).await?;
    if !actor.administrator {
        tracing::info!(admin = %actor.id, "extension change refused: not an administrator");
        return Err(laravel::abort(403));
    }
    Ok(Actor::admin(actor.id))
}

/// URL of admin path `path` (which may carry a query string).
pub fn admin_url(path: &str) -> String {
    let prefix = normalize_prefix(&laravel::config().section::<CoreConfig>().admin_prefix);
    format!("{prefix}/{path}")
}

/// The lifecycle service.
///
/// # Errors
///
/// The service is not registered.
pub async fn lifecycle() -> laravel::Result<Inject<ExtensionLifecycle>> {
    laravel::resolve::<ExtensionLifecycle>().await
}

/// Text of one refused-package problem: the translated code, then its detail.
pub fn problem_text(problem: &PackageProblem, labels: &Translator) -> String {
    let message = labels.get(&format!("plugin.error.{}", problem.code.as_str()), &[]);
    if problem.code == ProblemCode::LicenseRefused {
        let reason = labels.get(&format!("plugin.license.reason.{}", problem.detail), &[]);
        format!("{message} ({reason})")
    } else if problem.detail.is_empty()
        || matches!(
            problem.code,
            // The detail of these is for the command line.
            ProblemCode::LicenseRequired | ProblemCode::ServiceSecretUnchanged
        )
    {
        message
    } else {
        format!("{message} ({})", problem.detail)
    }
}

/// A lifecycle error as field errors on `field` (refusals), or the failure itself.
///
/// # Errors
///
/// Always: the field errors, or the underlying failure.
pub fn refusal(error: LifecycleError, field: &str, labels: &Translator) -> laravel::Error {
    match error {
        LifecycleError::Refused(problems) => {
            let mut errors = InvalidInput::new();
            for problem in problems.iter().take(20) {
                errors.add(field, problem_text(problem, labels));
            }
            errors.into()
        }
        LifecycleError::Failed(error) => error,
    }
}
