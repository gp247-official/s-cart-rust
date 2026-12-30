//! Handlers of the B5b parts of the extension screen: registering an external service (P2), refreshing its
//! manifest, checking its health, changing its key or address, saving a per-plugin license and asking the
//! marketplace for updates. Approve / reject / enable / disable / remove go through the common action route.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-story US-PLG-005
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-adr ADR-plugin-manager-marketplace-license-and-updates

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::{admin_url, administrator, lifecycle, refusal};
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::plugin_manager::application::lifecycle::LifecycleError;
use crate::plugin_manager::application::lifecycle_services::ServiceRegistration;
use crate::plugin_manager::application::marketplace::{local_items, save_license, update_check};
use crate::plugin_manager::application::service_health::{HealthOutcome, check_service};
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// Registration form of a service.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[laravel::input]
#[validate(authenticated)]
pub struct ServiceForm {
    /// Base URL.
    #[validate(required, max_length(255))]
    base_url: String,
    /// Shared key issued by the service (never sent back to the browser).
    #[validate(required, min_length(32), max_length(255))]
    secret: String,
    /// The service lives on a private network.
    #[serde(default)]
    allow_private_network: Option<bool>,
    // WHY asked again, here and in the two forms below: a service receives orders and takes payments, so an open session
    // alone must not be enough to send them somewhere else. The routes limit the guesses.
    #[validate(required, current_password)]
    current_password: Password,
}

/// Form of a new shared key.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[laravel::input]
#[validate(authenticated)]
pub struct ServiceSecretForm {
    /// New shared key.
    #[serde(default)]
    #[validate(max_length(255))]
    secret: Option<String>,
    #[validate(required, current_password)]
    current_password: Password,
}

/// Form of a new address.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
#[laravel::input]
#[validate(authenticated)]
pub struct ServiceEndpointForm {
    /// New base URL.
    #[serde(default)]
    #[validate(max_length(255))]
    base_url: Option<String>,
    /// The service lives on a private network.
    #[serde(default)]
    allow_private_network: Option<bool>,
    #[validate(required, current_password)]
    current_password: Password,
}

/// Form of a license.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
#[laravel::input]
#[validate(authenticated)]
pub struct LicenseForm {
    /// License key; empty clears it.
    #[serde(default)]
    #[validate(max_length(128))]
    license: Option<String>,
}

/// Back to the plugin list.
fn plugin_list() -> Redirect {
    Redirect::to(admin_url("extension?type=plugin"))
}

/// Registers a service, once the administrator typed their own password again; it then waits for approval on the plugin
/// list.
///
/// # Errors
///
/// A wrong password on `current_password`; refusals on `base_url`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn register(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<ServiceForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let input = ServiceRegistration {
        base_url: form.base_url.trim().to_string(),
        secret: form.secret,
        allow_private_network: form.allow_private_network.unwrap_or(false),
    };
    let staged = lifecycle()
        .await?
        .register_service(&input, &actor)
        .await
        .map_err(|error| refusal(error, "base_url", &labels))?;
    let params = [("key", staged.key.as_str()), ("version", staged.version.as_str())];
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.uploaded_pending", &params))?;
    Ok(plugin_list())
}

/// Replaces the shared key of service `key`, once the administrator typed their own password again.
///
/// # Errors
///
/// A wrong password on `current_password`; refusals on `secret`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn change_secret(
    Authenticated(user): Authenticated<AdminUser>,
    Params(key): Params<String>,
    Valid(form): Valid<ServiceSecretForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let changed = lifecycle()
        .await?
        .set_service_secret(&key, form.secret.as_deref().unwrap_or_default(), &actor)
        .await;
    finished(changed, "secret").await
}

/// Moves service `key` to another address, once the administrator typed their own password again.
///
/// # Errors
///
/// A wrong password on `current_password`; refusals on `base_url`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn change_endpoint(
    Authenticated(user): Authenticated<AdminUser>,
    Params(key): Params<String>,
    Valid(form): Valid<ServiceEndpointForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let url = form.base_url.as_deref().unwrap_or_default().trim().to_string();
    let private = form.allow_private_network.unwrap_or(false);
    let changed = lifecycle()
        .await?
        .set_service_endpoint(&key, &url, private, &actor)
        .await;
    finished(changed, "base_url").await
}

/// Back to the plugin list with the outcome of a change to a service; a refusal shows on `field`.
async fn finished(result: Result<(), LifecycleError>, field: &str) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    result.map_err(|error| refusal(error, field, &labels))?;
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.done", &[]))?;
    Ok(plugin_list())
}

/// Runs `action` on service `key`: `refresh` or `check`. Changing its key or address has routes of its own.
///
/// # Errors
///
/// `404` for an unknown action; refusals on `action`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-external-service-registration
pub async fn act(
    Authenticated(user): Authenticated<AdminUser>,
    Params((key, action)): Params<(String, String)>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    match action.as_str() {
        "refresh" => {
            let refreshed = lifecycle().await?.refresh_service(&key, &actor).await;
            finished(refreshed.map(|_| ()), "action").await
        }
        "check" => {
            let message = match check_service(&key).await {
                HealthOutcome::Healthy { .. } => "plugin.service.healthy",
                HealthOutcome::Failing { .. } => "plugin.service.failing",
                HealthOutcome::Unknown => return Err(laravel::abort(404)),
            };
            let labels = translator().await?;
            inertia::flash(STATUS_FLASH, labels.get(message, &[("key", key.as_str())]))?;
            Ok(plugin_list())
        }
        _ => Err(laravel::abort(404)),
    }
}

/// Saves (or clears) the license of `(type, key)` and checks it with the marketplace; a refused license only
/// warns.
///
/// # Errors
///
/// `404` for an unknown type; `license` field error for a malformed key; database failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn license(
    Authenticated(user): Authenticated<AdminUser>,
    Params((kind, key)): Params<(String, String)>,
    Valid(form): Valid<LicenseForm>,
) -> laravel::Result<Redirect> {
    let group = ExtensionGroup::from_slug(&kind).ok_or_else(|| laravel::abort(404))?;
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let snapshot = lifecycle().await?.active().current().await;
    if snapshot.get(group, &key).is_none() {
        return Err(laravel::abort(404));
    }
    let license = form.license.as_deref();
    if license
        .is_some_and(|l| !l.trim().is_empty() && !crate::plugin_manager::domain::license::valid_license_key(l.trim()))
    {
        let mut errors = InvalidInput::new();
        errors.add("license", labels.get("plugin.license.invalid", &[]));
        return Err(errors.into());
    }
    let status = save_license(group, &key, license, &actor).await?;
    if status.as_ref().is_some_and(|s| s.checked && !s.valid) {
        let mut errors = InvalidInput::new();
        errors.add("license", labels.get("plugin.license.refused", &[]));
        return Err(errors.into());
    }
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.done", &[]))?;
    Ok(Redirect::to(admin_url(&format!("extension?type={}", group.slug()))))
}

/// Asks the marketplace for updates now.
///
/// # Errors
///
/// Container failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-005
pub async fn check_updates(Authenticated(user): Authenticated<AdminUser>) -> laravel::Result<Redirect> {
    administrator(&user).await?;
    let labels = translator().await?;
    let snapshot = lifecycle().await?.active().current().await;
    let result = update_check(local_items(&snapshot), true).await;
    let message = match result.error.as_deref() {
        Some("marketplace_not_connected") => "plugin.error.marketplace_not_connected",
        Some("marketplace_off") => "plugin.error.marketplace_off",
        Some("marketplace_refused") => "plugin.error.marketplace_refused",
        Some(_) => "plugin.update.check_failed",
        None => "plugin.manager.done",
    };
    inertia::flash(STATUS_FLASH, labels.get(message, &[]))?;
    Ok(Redirect::to(admin_url("extension")))
}
