//! One source of password rules per audience (US-admin-shell-password-policy-single-source): the six GLOBAL
//! settings of the Password policy screen, falling back to the audience's registered defaults.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-password-policy-audiences
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

use laravel::db;
use laravel::validation::PasswordRule;

use super::registry::AdminRegistry;
use crate::admin_shell::domain::password_policy::{PasswordPolicy, PolicyField, PolicyInput, PolicyViolation};
use crate::admin_shell::domain::registry::PasswordAudience;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::{DomainError, StoreId};

/// Key of the administrators' audience, registered by the core.
pub const ADMIN_AUDIENCE: &str = "admin";
/// Shortest administrator password on a fresh install (S-Cart PHP `PasswordAudience::ADMIN_MIN`).
pub const ADMIN_DEFAULT_MIN: u16 = 12;
/// Longest administrator password on a fresh install (S-Cart PHP `PasswordAudience::ADMIN_MAX`).
pub const ADMIN_DEFAULT_MAX: u16 = 64;
/// `code` column of the stored rows, as in S-Cart PHP.
const SETTINGS_CODE: &str = "password_policy";
/// `group` column of the stored rows, as in S-Cart PHP.
const SETTINGS_GROUP: &str = "global";

/// The administrators' audience the core registers: 12–64 characters, no character class required.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
pub fn admin_audience() -> PasswordAudience {
    PasswordAudience {
        key: ADMIN_AUDIENCE.to_string(),
        label: "admin.password_policy.audience_admin".to_string(),
        defaults: PasswordPolicy::new(ADMIN_DEFAULT_MIN, ADMIN_DEFAULT_MAX)
            .expect("the administrators' default bounds are within 6..=72"),
        order: 0,
    }
}

/// Registered audience `key`.
///
/// # Errors
///
/// Returns a [`DomainError`] when no crate registered that audience, or the registry cannot be resolved.
pub async fn audience(key: &str) -> laravel::Result<PasswordAudience> {
    let registry = laravel::resolve::<AdminRegistry>().await?;
    registry
        .password_audience(key)
        .cloned()
        .ok_or_else(|| DomainError::invalid("audience", format!("password audience `{key}` is not registered")).into())
}

/// Policy in force for audience `key`: the stored settings, or the audience's defaults for missing or
/// damaged values.
///
/// # Errors
///
/// Returns an error for an unregistered audience or when the configuration cannot be read.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub async fn policy_for(key: &str) -> laravel::Result<PasswordPolicy> {
    let audience = audience(key).await?;
    let repository = laravel::resolve::<CoreConfigRepository>().await?;
    let values = repository.values(&StoreId::global()).await?;
    Ok(PasswordPolicy::from_settings(key, audience.defaults, |setting| {
        values.get(setting).cloned()
    }))
}

/// Validation rule checking a new password against `policy` (lengths in characters, like the framework).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub fn password_rule(policy: &PasswordPolicy) -> PasswordRule {
    let mut rule = PasswordRule::min(usize::from(policy.min())).max(usize::from(policy.max()));
    if policy.letters() {
        rule = rule.letters();
    }
    if policy.mixed_case() {
        rule = rule.mixed_case();
    }
    if policy.numbers() {
        rule = rule.numbers();
    }
    if policy.symbols() {
        rule = rule.symbols();
    }
    rule
}

/// Validation rule of audience `key` in force now.
///
/// # Errors
///
/// As [`policy_for`].
pub async fn password_rule_for(key: &str) -> laravel::Result<PasswordRule> {
    Ok(password_rule(&policy_for(key).await?))
}

/// Stores the owner's input for audience `key`: all six settings in one transaction, or none when any value
/// is out of range; every process sees the new policy on its next configuration check.
///
/// # Errors
///
/// The outer error reports an unregistered audience or a database / cache failure; the inner one the
/// violations to show next to their fields (nothing was written).
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-audiences
pub async fn save(key: &str, input: &PolicyInput) -> laravel::Result<Result<PasswordPolicy, Vec<PolicyViolation>>> {
    audience(key).await?;
    let policy = match PasswordPolicy::validate(input) {
        Ok(policy) => policy,
        Err(violations) => return Ok(Err(violations)),
    };
    let rows: Vec<(PolicyField, (String, String))> =
        PolicyField::ALL.into_iter().zip(policy.to_settings(key)).collect();
    let global = StoreId::global();
    let store_id = global.as_str();
    let now = laravel::now();
    db::transaction(async |tx| {
        for (field, (setting, value)) in &rows {
            let sort = field.sort();
            let detail = field.label_key();
            db::query!(
                tx,
                r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail, created_at, updated_at)
                   VALUES ({SETTINGS_GROUP}, {SETTINGS_CODE}, {setting}, {value}, 0, {store_id}, {sort}, {detail}, {now}, {now})
                   ON CONFLICT (key, store_id) DO UPDATE SET value = EXCLUDED.value, updated_at = EXCLUDED.updated_at"#
            )
            .update()
            .await?;
        }
        Ok(())
    })
    .await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(&global)
        .await?;
    Ok(Ok(policy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administrators_default_to_twelve_to_sixty_four_characters() {
        let audience = admin_audience();
        assert_eq!(audience.key, "admin");
        assert_eq!((audience.defaults.min(), audience.defaults.max()), (12, 64));
        assert!(!audience.defaults.symbols());
    }

    #[test]
    fn the_validation_rule_mirrors_the_policy() {
        let input = PolicyInput {
            min: "8".into(),
            max: "20".into(),
            letter: true,
            mixed_case: true,
            number: true,
            symbol: true,
        };
        let policy = PasswordPolicy::validate(&input).unwrap();
        let expected = PasswordRule::min(8).max(20).letters().mixed_case().numbers().symbols();
        assert_eq!(password_rule(&policy), expected);
        assert_eq!(password_rule(&admin_audience().defaults), PasswordRule::min(12).max(64));
    }
}
