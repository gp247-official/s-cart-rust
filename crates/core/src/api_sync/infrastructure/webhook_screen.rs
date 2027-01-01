//! The webhooks of the API screen. Administrators only: a webhook sends what happens in the shop to an address outside.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-webhook-register

use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::admin_shell::application::translator::trans;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::api_sync::application::delivery::send_due;
use crate::api_sync::application::events::known_types;
use crate::api_sync::application::webhooks::{self, WebhookInput, WebhookView, checked_address, leads_outside};

/// Flash key of a signing key just made.
pub const NEW_SECRET_FLASH: &str = "webhook_secret";

/// The webhooks as the screen shows them.
#[derive(Debug, Serialize)]
pub struct WebhooksView {
    items: Vec<WebhookView>,
    /// Kinds of events to choose from.
    types: Vec<&'static str>,
}

impl WebhooksView {
    /// Reads them.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn read() -> laravel::Result<Self> {
        Ok(Self {
            items: webhooks::list().await?,
            types: known_types().iter().map(|kind| kind.name).collect(),
        })
    }
}

/// A webhook to create or change.
#[laravel::input]
#[validate(authenticated)]
pub struct WebhookForm {
    #[validate(required, max_length(500))]
    url: String,
    #[serde(default)]
    event_types: Vec<String>,
    #[serde(default)]
    active: bool,
}

/// Checks the form.
async fn checked(form: WebhookForm) -> laravel::Result<WebhookInput> {
    let mut errors = InvalidInput::new();
    let url = match checked_address(&form.url) {
        Ok(url) if leads_outside(&url).await => Some(url),
        _ => {
            errors.add("url", trans("admin.api_webhook.url_refused", &[]).await?);
            None
        }
    };
    let known = known_types();
    let mut event_types = form.event_types;
    event_types.sort();
    event_types.dedup();
    if event_types.is_empty() || event_types.iter().any(|name| known.get(name).is_none()) {
        errors.add(
            "event_types",
            trans("admin.api_webhook.event_types_required", &[]).await?,
        );
    }
    match url {
        Some(url) if errors.is_empty() => Ok(WebhookInput {
            url: url.into(),
            event_types,
            active: form.active,
        }),
        _ => Err(errors.into()),
    }
}

/// Says that it is saved, and goes back.
async fn saved() -> laravel::Result<Redirect> {
    inertia::flash(STATUS_FLASH, trans("admin.setting_saved", &[]).await?)?;
    Ok(Redirect::back())
}

/// Creates a webhook and shows its signing key once.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn store(Valid(form): Valid<WebhookForm>) -> laravel::Result<Redirect> {
    let input = checked(form).await?;
    let secret = webhooks::create(&input).await?;
    inertia::flash(NEW_SECRET_FLASH, secret)?;
    saved().await
}

/// Changes a webhook; one turned on again gets what it is still owed.
///
/// # Errors
///
/// Field errors, `404`; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn update(Params(id): Params<i64>, Valid(form): Valid<WebhookForm>) -> laravel::Result<Redirect> {
    let input = checked(form).await?;
    laravel::abort_unless(webhooks::update(id, &input).await?, 404)?;
    if input.active
        && let Err(error) = send_due().await
    {
        laravel::report(error.context("what a webhook is owed waits for the next run"));
    }
    saved().await
}

/// Gives a webhook another signing key and shows it once.
///
/// # Errors
///
/// `404`; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn renew(Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let Some(secret) = webhooks::renew_secret(id).await? else {
        laravel::abort!(404)
    };
    inertia::flash(NEW_SECRET_FLASH, secret)?;
    saved().await
}

/// Removes a webhook with what it is still owed.
///
/// # Errors
///
/// `404`; database failures.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-register
pub async fn destroy(Params(id): Params<i64>) -> laravel::Result<Redirect> {
    laravel::abort_unless(webhooks::remove(id).await?, 404)?;
    saved().await
}
