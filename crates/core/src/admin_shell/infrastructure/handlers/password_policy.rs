//! Password policy screen: one block per registered audience, six settings each, saved all-or-nothing
//! (US-admin-shell-password-policy-audiences).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-password-policy-audiences
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::password_policy::{policy_for, save};
use crate::admin_shell::application::registry::AdminRegistry;
use crate::admin_shell::application::translator::trans;
use crate::admin_shell::domain::password_policy::{
    HIGHEST_MAX_LENGTH, LOWEST_MIN_LENGTH, PasswordPolicy, PolicyInput, PolicyViolation,
};

/// Settings of one audience as the form posts them; lengths stay text so a typo is reported, not dropped.
#[laravel::input]
#[validate(authenticated)]
pub struct PolicyForm {
    #[serde(default)]
    min: Option<String>,
    #[serde(default)]
    max: Option<String>,
    #[serde(default)]
    letter: bool,
    #[serde(default)]
    mixedcase: bool,
    #[serde(default)]
    number: bool,
    #[serde(default)]
    symbol: bool,
}

/// One audience block of the screen.
#[derive(Debug, Serialize)]
struct AudienceView {
    key: String,
    label: String,
    values: PolicyValues,
}

/// Values of the six fields, named like the form fields and the setting suffixes.
#[derive(Debug, Serialize)]
struct PolicyValues {
    min: u16,
    max: u16,
    letter: bool,
    mixedcase: bool,
    number: bool,
    symbol: bool,
}

impl From<&PasswordPolicy> for PolicyValues {
    /// Field values of a policy.
    fn from(policy: &PasswordPolicy) -> Self {
        Self {
            min: policy.min(),
            max: policy.max(),
            letter: policy.letters(),
            mixedcase: policy.mixed_case(),
            number: policy.numbers(),
            symbol: policy.symbols(),
        }
    }
}

/// The screen, with the policy in force for every registered audience.
///
/// # Errors
///
/// Configuration or registry failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
pub async fn show() -> laravel::Result<Page> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    let mut audiences = Vec::new();
    for audience in registry.password_audiences() {
        let policy = policy_for(&audience.key).await?;
        audiences.push(AudienceView {
            key: audience.key.clone(),
            label: trans(&audience.label, &[]).await?,
            values: PolicyValues::from(&policy),
        });
    }
    Ok(inertia::render(
        "core::security/PasswordPolicy",
        props! {
            "audiences" => audiences,
            "bounds" => props! { "lowest_min" => LOWEST_MIN_LENGTH, "highest_max" => HIGHEST_MAX_LENGTH },
        },
    ))
}

/// Saves the policy of one audience; any out-of-range value refuses the whole save.
///
/// # Errors
///
/// `404` for an unregistered audience; field errors for invalid values; database or cache failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
pub async fn update(Params(audience): Params<String>, Valid(form): Valid<PolicyForm>) -> laravel::Result<Redirect> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    if registry.password_audience(&audience).is_none() {
        return Err(laravel::abort(404));
    }
    let input = PolicyInput {
        min: form.min.unwrap_or_default(),
        max: form.max.unwrap_or_default(),
        letter: form.letter,
        mixed_case: form.mixedcase,
        number: form.number,
        symbol: form.symbol,
    };
    if let Err(violations) = save(&audience, &input).await? {
        return Err(field_errors(&violations).await?.into());
    }
    inertia::flash(STATUS_FLASH, trans("admin.save_success", &[]).await?)?;
    Ok(Redirect::back())
}

/// Translated error of every violation, on its form field.
async fn field_errors(violations: &[PolicyViolation]) -> laravel::Result<InvalidInput> {
    let floor = LOWEST_MIN_LENGTH.to_string();
    let ceiling = HIGHEST_MAX_LENGTH.to_string();
    let mut errors = InvalidInput::new();
    for violation in violations {
        let message = trans(violation.message_key(), &[("floor", &floor), ("ceiling", &ceiling)]).await?;
        errors.add(violation.field.suffix(), message);
    }
    Ok(errors)
}
