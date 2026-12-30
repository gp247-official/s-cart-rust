//! Trusted keys screen: the publisher keys packages must be signed with, added or revoked by administrators.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::{administrator, lifecycle, refusal};
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::plugin_manager::application::trusted_keys::load_trusted_keys;

/// A key to trust.
#[laravel::input]
#[validate(authenticated)]
pub struct KeyForm {
    #[validate(required, max_length(200))]
    public_key: String,
    #[validate(required, max_length(100))]
    label: String,
    // WHY asked again: whoever holds a trusted key can bring in extensions that run in the shop, so an open session alone must
    // not be enough. The route limits the guesses.
    #[validate(required, current_password)]
    current_password: Password,
}

/// A key to revoke.
#[laravel::input]
#[validate(authenticated)]
pub struct RevokeForm {
    #[validate(required, max_length(32))]
    id: String,
}

/// Every trusted key, revoked ones included.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn index() -> laravel::Result<Page> {
    let keys = load_trusted_keys().await?;
    Ok(inertia::render(
        "core::extension/Keys",
        props! { "keys" => keys.keys().to_vec() },
    ))
}

/// Trusts a new publisher key, once the administrator typed their own password again.
///
/// # Errors
///
/// A wrong password on `current_password`; refusals on `public_key` (malformed or known key) or `label`; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<KeyForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    lifecycle()
        .await?
        .add_key(form.public_key.trim(), form.label.trim(), &actor)
        .await
        .map_err(|error| refusal(error, "public_key", &labels))?;
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.done", &[]))?;
    Ok(Redirect::back())
}

/// Revokes a key: packages it signed can no longer be installed.
///
/// # Errors
///
/// Refusal on `id` for an unknown or already revoked key; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn revoke(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<RevokeForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    lifecycle()
        .await?
        .revoke_key(&form.id, &actor)
        .await
        .map_err(|error| refusal(error, "id", &labels))?;
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.done", &[]))?;
    Ok(Redirect::back())
}
