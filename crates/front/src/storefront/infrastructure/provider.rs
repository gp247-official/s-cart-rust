//! Wiring of the storefront's shared part into the front provider: route names for templates, the lock of the
//! context contributors at registration and the check at boot.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-screen-context-contributors

use laravel::config::Config;
use laravel::container::{Container, Registrar};

use super::routes;
use crate::storefront::application::contributors::ContextContributors;
use crate::storefront::application::visitor::DeclaredVisitorLayer;

/// Why the application refused to start: a crate registered two storefront context contributors.
#[derive(Debug, thiserror::Error)]
#[error("storefront context contributors are invalid: {0}")]
pub struct InvalidContributors(String);

/// Outcome of locking the contributors, checked in `boot`.
struct ContributorsOutcome(Option<String>);

/// Declares the storefront route names; runs in the front provider's `config` hook.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn config(config: &mut Config) {
    routes::declare(config);
}

/// Locks the contributors every crate declared in its `config` hook.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn register(app: &mut Registrar) {
    let layer = app.config().get::<DeclaredVisitorLayer>().cloned().unwrap_or_default();
    app.instance(layer);
    app.views().namespace("front", laravel::embed!("resources/views"));
    let declared = app.config().get::<ContextContributors>().cloned().unwrap_or_default();
    match declared.lock() {
        Ok(locked) => {
            app.instance(locked);
            app.instance(ContributorsOutcome(None));
        }
        Err(errors) => {
            app.instance(ContributorsOutcome(Some(errors.join("; "))));
        }
    }
}

/// Stops the application when the contributors could not be locked.
///
/// # Errors
///
/// [`InvalidContributors`] listing every problem.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn boot(app: &Container) -> laravel::Result<()> {
    match &app.resolve::<ContributorsOutcome>().await?.0 {
        Some(message) => Err(InvalidContributors(message.clone()).into()),
        None => Ok(()),
    }
}
