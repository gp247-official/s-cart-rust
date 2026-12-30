//! Resetting an administrator's password from the command line (the owner is locked out of the admin).
// @aidlc-unit system-cli
// @aidlc-story US-CLI-admin-password-reset
// @aidlc-adr ADR-system-cli-password-input

use laravel::auth::RememberToken;
use laravel::db;
use laravel::hash::Password;
use laravel::model::update;

use crate::admin_shell::application::password_policy::{ADMIN_AUDIENCE, policy_for};
use crate::admin_shell::infrastructure::commands::password_problems;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::system_cli::domain::generated_password::generate;

/// Length of the new remember token (as the framework's own tokens).
const REMEMBER_TOKEN_LENGTH: usize = 60;

/// Result of looking an administrator up by login name.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub enum Lookup {
    /// The exact name, or the only name equal to it in another letter case.
    Found(Box<AdminUser>),
    /// No administrator has that name in any letter case.
    Missing,
    /// No exact match, and several names differ from it only in letter case (created outside the admin
    /// screens); the owner must type one exactly.
    Ambiguous(Vec<String>),
}

/// The administrator whose login name is `username`: the exact name first, then the only name equal to it
/// in another letter case.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn find_administrator(username: &str) -> laravel::Result<Lookup> {
    let username = username.trim();
    let rows: Vec<(String, String)> = db::query!(
        "SELECT id, username FROM gp247_admin_user WHERE LOWER(username) = LOWER({username}) ORDER BY username"
    )
    .select_as()
    .await?;
    let exact = rows.iter().find(|(_, name)| name == username);
    let id = match (exact, rows.as_slice()) {
        (Some((id, _)), _) | (None, [(id, _)]) => id.clone(),
        (None, []) => return Ok(Lookup::Missing),
        (None, _) => return Ok(Lookup::Ambiguous(rows.into_iter().map(|(_, name)| name).collect())),
    };
    Ok(Lookup::Found(Box::new(AdminUser::find_or_fail(id).await?)))
}

/// Messages of the administrators' policy in force that `password` breaks (empty when it complies).
///
/// # Errors
///
/// Configuration or database failures.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn policy_problems(password: &str) -> laravel::Result<Vec<String>> {
    password_problems(&Password::from(password.to_string())).await
}

/// A password satisfying the administrators' policy in force, drawn from the framework's CSPRNG.
///
/// # Errors
///
/// Configuration failures; an internal error when no candidate satisfied the policy.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn generate_password() -> laravel::Result<String> {
    let policy = policy_for(ADMIN_AUDIENCE).await?;
    let unusable = || {
        laravel::Error::from(crate::kernel::DomainError::invalid(
            "password",
            "could not generate a password satisfying the policy",
        ))
    };
    let password = generate(&policy, laravel::str::password).ok_or_else(unusable)?;
    // WHY: the admin-shell policy check stays the single source; the generator's own rule only picks candidates.
    if policy_problems(&password).await?.is_empty() {
        Ok(password)
    } else {
        Err(unusable())
    }
}

/// Stores `password` and a new remember token, and withdraws any e-mailed reset link: every session and
/// remembered device of the account is signed out (the framework checks a fingerprint of the password hash),
/// and a link sent before the reset cannot set another password. Status, roles and the "must change
/// password" flag are left as they are.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit system-cli · story US-CLI-admin-password-reset
pub async fn reset_password(mut user: AdminUser, password: &str) -> laravel::Result<AdminUser> {
    let password = Password::from(password.to_string());
    let token = RememberToken::from(laravel::str::random(REMEMBER_TOKEN_LENGTH));
    update!(user {
        password: &password,
        remember_token: Some(token),
    })
    .await?;
    // WHY: the framework keeps the e-mailed reset token in the default cache store under this key
    // (`Passwords::key`, laravel-rust 0.2.0) and has no public call to withdraw it outside a request.
    laravel::cache::forget(&format!("password_reset:web:{}", user.id)).await?;
    tracing::info!(username = %user.username, channel = "command line", "administrator password reset");
    Ok(user)
}
