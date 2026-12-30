//! Admin sign-in screens: login with a throttle shared with the admin API, logout, forgot / reset password
//! and the forced password change (US-AUI-007, US-AUI-admin-login-throttle).
// @aidlc-unit admin-shell
// @aidlc-story US-AUI-007
// @aidlc-story US-AUI-admin-login-throttle
// @aidlc-story US-admin-shell-password-as-typed
// @aidlc-story US-admin-shell-login-failure-log
// @aidlc-story US-admin-shell-password-policy-single-source
// @aidlc-adr ADR-admin-shell-admin-authentication

use laravel::auth::{Auth, Authenticated, Passwords, ResetPasswordEmail};
use laravel::db;
use laravel::hash::{self, MAX_PASSWORD_BYTES, Password, PasswordHash};
use laravel::inertia::{self, Inertia, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::{Rule, Rules, ValidRequest, ValidatesRequest, invalid};

use super::dashboard;
use crate::admin_shell::application::authentication::{LoginThrottle, password_matches, wait_seconds};
use crate::admin_shell::application::login_failures;
use crate::admin_shell::application::password_policy::{ADMIN_AUDIENCE, password_rule_for};
use crate::admin_shell::application::translator::trans;
use crate::admin_shell::domain::login_failure::Attempt;
use crate::admin_shell::domain::login_throttle;
use crate::admin_shell::infrastructure::models::{ACTIVE_STATUS, AdminUser};
use crate::compat_foundation::application::outbound;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::kernel::StoreId;

/// Flash key of one-line notices shown above the auth forms.
pub const STATUS_FLASH: &str = "status";

/// Login form; the password is kept exactly as typed (never trimmed or HTML-encoded).
#[laravel::input]
#[validate(anyone)]
pub struct AdminLogin {
    #[validate(required, max_length(100))]
    username: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
}

/// Forgot-password form.
#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[validate(required, email, max_length(150))]
    email: String,
}

/// Reset form posted from the link in the reset email; the new password follows the administrators' policy.
#[laravel::input]
pub struct ResetPassword {
    #[validate(required)]
    token: String,
    #[validate(required, max_length(100))]
    username: String,
    #[validate(required, confirmed)]
    password: Password,
}

impl ValidatesRequest for ResetPassword {
    /// Anyone holding a reset link may submit it; the token is checked by the handler.
    async fn authorize(_request: &Request) -> laravel::Result<bool> {
        Ok(true)
    }

    /// Adds the administrators' password policy in force now.
    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("password", [Rule::from(password_rule_for(ADMIN_AUDIENCE).await?)]))
    }
}

/// Forced password change after sign-in (`password_change_required`).
#[laravel::input]
pub struct ChangePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, confirmed)]
    password: Password,
}

impl ValidatesRequest for ChangePassword {
    /// Only a signed-in administrator may change their password.
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    /// Adds the administrators' password policy in force now.
    async fn rules(&self, _request: &Request, rules: Rules) -> laravel::Result<Rules> {
        Ok(rules.field("password", [Rule::from(password_rule_for(ADMIN_AUDIENCE).await?)]))
    }
}

/// Query string of a reset link.
#[laravel::query]
pub struct ResetLink {
    #[default]
    username: String,
}

/// Login screen.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("core::auth/Login", props! {})
}

/// The administrator called `username`, whatever its case.
async fn account_named(username: &str) -> laravel::Result<Option<AdminUser>> {
    let id = db::query!("SELECT id FROM gp247_admin_user WHERE lower(username) = lower({username}::text) LIMIT 1")
        .scalar::<String>()
        .await?;
    match id {
        Some(id) => AdminUser::first_where(AdminUser::id.eq(&id)).await,
        None => Ok(None),
    }
}

/// Signs an administrator in.
///
/// Every attempt counts before the password is checked (per account + client, per client and per account,
/// counters shared with the admin API); a wrong password, an unknown name and a locked account all get the
/// same message. A refused attempt is recorded, never with the password.
///
/// # Errors
///
/// A validation error on `username` for a refused attempt; cache or database failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-admin-login-throttle
pub async fn login(auth: Auth<AdminUser>, input: ValidRequest<AdminLogin>) -> laravel::Result<Redirect> {
    let ip = input.request().ip().to_string();
    let throttle = LoginThrottle::from_config(laravel::config().section::<CoreConfig>());
    // WHY without regard to case: the attempts are counted that way, so a name that only exists in another case would answer
    // differently from one that does not exist, and tell which names are real. Two accounts never differ by case alone.
    let account = account_named(&input.username).await?;
    let subject = login_throttle::subject(account.as_ref().map(|account| account.id.as_str()), &input.username);
    let tried = Attempt {
        audience: ADMIN_AUDIENCE,
        identity: &input.username,
        account_id: account.as_ref().map(|account| account.id.as_str()),
        ip: &ip,
        user_agent: input.request().header("user-agent").unwrap_or_default(),
    };
    if let Err(refused) = throttle.attempt(ADMIN_AUDIENCE, &subject, &ip).await? {
        tracing::warn!(%ip, "admin login refused: too many attempts");
        login_failures::record_throttled(&tried, &refused).await;
        let seconds = wait_seconds(refused.wait).to_string();
        invalid!(username => trans("admin.login_too_many_attempts", &[("seconds", &seconds)]).await?);
    }
    let matches = password_matches(&input.password, account.as_ref().map(|account| &account.password)).await;
    // WHY the lock last: answering a locked account before its password was checked would tell which accounts exist.
    let Some(mut user) = account.clone().filter(|account| matches && account.is_active()) else {
        tracing::info!(%ip, known_account = account.is_some(), "admin login failed");
        login_failures::record_failed(&tried).await;
        invalid!(username => trans("admin.failed", &[]).await?);
    };
    // WHY: clear the counters first, so a cache failure leaves the administrator signed out, not half in.
    throttle.succeeded(ADMIN_AUDIENCE, &subject, &ip).await?;
    if hash::needs_rehash(&user.password) && input.password.as_str().len() <= MAX_PASSWORD_BYTES {
        // WHY before the session opens: it belongs to the hash stored now.
        user.password = hash_again(&user, &input.password).await?;
    }
    auth.login(&user).remember(input.remember).await?;
    if user.must_change_password() {
        return Ok(redirect!(show_change_password));
    }
    Ok(Redirect::intended(dashboard::show, ()))
}

/// Stores the password `user` just typed under a hash of the kind the site makes now, and returns it.
///
/// WHY only over the hash that was checked: the password may have been changed since, and the old one must not come back.
/// The session then belongs to a hash that is no longer stored, so it signs nobody in.
async fn hash_again(user: &AdminUser, password: &Password) -> laravel::Result<PasswordHash> {
    let hash = hash::make(password).await?;
    let (id, checked, new) = (&user.id, user.password.as_str(), hash.as_str());
    db::query!(
        "UPDATE gp247_admin_user SET password = {new}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {id} AND password = {checked}"
    )
    .update()
    .await?;
    Ok(hash)
}

/// Signs the administrator out on this device and clears the browser history of admin pages.
///
/// # Errors
///
/// Session failures.
pub async fn logout(auth: Auth<AdminUser>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();
    Ok(redirect!(show_login))
}

/// Forgot-password screen.
pub async fn show_forgot_password() -> Page {
    inertia::render("core::auth/ForgotPassword", props! {})
}

/// Sends a reset link to the active administrator owning `email`; the answer is the same whether or not
/// such an account exists.
///
/// # Errors
///
/// Database, cache or mail queue failures.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
pub async fn send_reset_link(
    passwords: Passwords<AdminUser>,
    Valid(form): Valid<ForgotPassword>,
) -> laravel::Result<Redirect> {
    let typed = form.email;
    // WHY: the address is compared case-insensitively, as on MySQL in S-Cart PHP, while the framework finds the
    // account by the exact stored email (`find_by_email`, Laravel for Rust 0.4); the link names the username,
    // which the reset form posts back.
    let account = db::query!(
        "SELECT username, email FROM gp247_admin_user
         WHERE LOWER(email) = LOWER({typed}) AND status = {ACTIVE_STATUS} LIMIT 1"
    )
    .select_one_as::<(String, String)>()
    .await?;
    if let Some((username, email)) = account {
        passwords
            .send_reset_link_with(&email, async |user, token| {
                let url = on_site_address(&route!(show_reset_password, token = &token, username = &username)?);
                outbound::to(&StoreId::root(), &user)
                    .await?
                    .queue(ResetPasswordEmail { url, token })
                    .await
            })
            .await?;
    }
    inertia::flash(STATUS_FLASH, trans("admin.password_reset_link_sent", &[]).await?)?;
    Ok(Redirect::back())
}

/// The link `url` on the site's own address (`APP_URL`) instead of the host the request arrived on.
///
/// WHY: a reset link carries a token; built from the request host, whoever controls any store domain could
/// ask for the root administrator's link through that domain and receive the token when it is clicked.
fn on_site_address(url: &str) -> String {
    let base = laravel::config().section::<laravel::config::app::App>().url.clone();
    rebase_url(url, &base)
}

/// `url` with its scheme and host replaced by `base` (path, query and fragment kept).
fn rebase_url(url: &str, base: &str) -> String {
    let after_scheme = url.find("://").map_or(0, |at| at + 3);
    let path = url[after_scheme..].find('/').map_or("", |at| &url[after_scheme + at..]);
    format!("{}{path}", base.trim_end_matches('/'))
}

/// Reset screen opened from the link in the reset email.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
#[laravel::auth::page(reset_password)]
pub async fn show_reset_password(
    Params(token): Params<String>,
    Query(ResetLink { username }): Query<ResetLink>,
) -> Page {
    inertia::render(
        "core::auth/ResetPassword",
        props! { "token" => token, "username" => username },
    )
}

/// Sets the new password when the link is still valid; every session of the account is signed out.
///
/// # Errors
///
/// A validation error on `password` for an invalid or expired link (the token stays usable when only the
/// new password was refused); cache or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub async fn reset_password(
    passwords: Passwords<AdminUser>,
    Valid(form): Valid<ResetPassword>,
) -> laravel::Result<Redirect> {
    // WHY: the reset form names the account by username, but the framework finds it by email (Laravel for
    // Rust 0.4); an unknown username is the same invalid link as a wrong token.
    let username = &form.username;
    let email = db::query!("SELECT email FROM gp247_admin_user WHERE username = {username} LIMIT 1")
        .scalar::<String>()
        .await?;
    let valid = match &email {
        Some(email) => passwords
            .validate(email, &form.token)
            .await?
            .filter(AdminUser::is_active),
        None => None,
    };
    let (Some(email), Some(_)) = (email, valid) else {
        invalid!(password => trans("admin.password_reset_invalid", &[]).await?);
    };
    let mut user = passwords.reset(&email, &form.token, &form.password).await?;
    update!(user {
        password_change_required: 0_i16
    })
    .await?;
    inertia::flash(STATUS_FLASH, trans("admin.password_reset_done", &[]).await?)?;
    Ok(redirect!(show_login))
}

/// Screen asking a signed-in administrator to choose a new password.
pub async fn show_change_password(Authenticated(user): Authenticated<AdminUser>) -> Page {
    inertia::render(
        "core::auth/ChangePassword",
        props! { "required" => user.must_change_password() },
    )
}

/// Stores the administrator's new password, keeps this device signed in and signs out every other one.
///
/// # Errors
///
/// Validation errors (wrong current password, policy); session or database failures.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-password-policy-single-source
pub async fn change_password(
    auth: Auth<AdminUser>,
    Authenticated(mut user): Authenticated<AdminUser>,
    Valid(form): Valid<ChangePassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;
    update!(user {
        password_change_required: 0_i16
    })
    .await?;
    inertia::flash(STATUS_FLASH, trans("admin.password_changed", &[]).await?)?;
    Ok(redirect!(dashboard::show))
}

#[cfg(test)]
mod tests {
    use super::rebase_url;

    #[test]
    fn a_link_is_moved_onto_the_site_address_keeping_its_path_and_query() {
        assert_eq!(
            rebase_url(
                "http://vendor.example.com/gp247_admin/auth/reset/t0k?username=owner",
                "https://shop.example/"
            ),
            "https://shop.example/gp247_admin/auth/reset/t0k?username=owner"
        );
        assert_eq!(
            rebase_url("http://vendor.example.com", "https://shop.example"),
            "https://shop.example"
        );
    }
}
