//! Wiring of the event log and of webhooks into the core provider.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-event-retention
// @aidlc-story US-api-sync-webhook-delivery

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::{events, webhook_screen};
use crate::CoreConfig;
use crate::admin_shell::admin_slots;
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::admin_shell::infrastructure::routes::mount_admin;
use crate::api_sync::application::delivery::{WebhookQueueCheck, WebhookSender, send_due};
use crate::api_sync::application::events::{EVENT_LOG, event_types};
use crate::api_sync::application::idempotency::sweep;
use crate::api_sync::application::retention::{EventLogCheck, prune};
use crate::compat_foundation::application::api::switches::api_switches;
use crate::compat_foundation::infrastructure::api::mount::mount_api;
use crate::system_cli::application::health_checks::health_checks;

/// Admin path of the webhooks, relative to the admin prefix; they are shown on the API screen.
const WEBHOOK_PATH: &str = "api_webhook";
/// Name of the scheduled cleaning of the log.
pub const PRUNE_TASK: &str = "gp247-api-event-retention";
/// Name of the scheduled cleaning of the answers kept for writes sent again.
pub const ANSWERS_TASK: &str = "gp247-api-answers-sweep";
/// Name of the scheduled sending of what is due.
pub const SEND_TASK: &str = "gp247-api-webhook-due";

/// Declares the switch of the log, its check and the webhook routes; runs in the core provider's `config` hook, after the API's.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-record
pub fn configure(config: &mut Config) {
    event_types(config);
    api_switches(config).add(EVENT_LOG);
    health_checks(config)
        .add(Arc::new(EventLogCheck))
        .add(Arc::new(WebhookQueueCheck));
    if config.section::<CoreConfig>().routes_enabled {
        admin_slots(config)
            .route(RouteRule::new(WEBHOOK_PATH).administrator_only())
            .route(RouteRule::new(format!("{WEBHOOK_PATH}/*")).administrator_only());
    }
}

/// Mounts the log and the webhook forms, and schedules the cleaning and the sending.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-read
pub fn register(app: &mut Registrar) {
    app.instance(WebhookSender::default());
    if app.config().section::<CoreConfig>().routes_enabled {
        mount_admin(app, true, |_| {}, webhook_routes);
        mount_api(app, |api| {
            api.admin_events(|route| {
                route.get("/events", events::index);
            });
        });
    }
    app.schedule()
        .call(clean)
        .name(PRUNE_TASK)
        .daily()
        .on_one_runner()
        .without_overlapping();
    app.schedule()
        .call(forget_answers)
        .name(ANSWERS_TASK)
        .hourly()
        .on_one_runner()
        .without_overlapping();
    app.schedule()
        .call(send)
        .name(SEND_TASK)
        .every_minute()
        .on_one_runner()
        .without_overlapping();
}

/// The forms of the webhooks.
fn webhook_routes(route: &mut Router) {
    route.post("/api_webhook", webhook_screen::store);
    route.post("/api_webhook/{id}", webhook_screen::update);
    route.post("/api_webhook/{id}/secret", webhook_screen::renew);
    route.post("/api_webhook/{id}/delete", webhook_screen::destroy);
}

/// Removes the answers of writes nobody can send again any more.
async fn forget_answers() {
    if let Err(error) = sweep().await {
        laravel::report(error);
    }
}

/// Removes what is older than the server keeps.
///
/// AI-DLC: unit api-sync · story US-api-sync-event-retention
pub async fn clean() {
    match prune().await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "old sync events removed"),
        Err(error) => tracing::warn!(%error, "old sync events not removed"),
    }
}

/// Sends what webhooks are owed and is due.
///
/// AI-DLC: unit api-sync · story US-api-sync-webhook-delivery
pub async fn send() {
    if let Err(error) = send_due().await {
        tracing::warn!(%error, "due webhook deliveries not sent");
    }
}
