//! Wiring of the REST API into the core provider.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-adr ADR-compat-foundation-api-route-seam

use std::sync::Arc;

use laravel::config::Config;
use laravel::container::Registrar;
use laravel::routing::Router;

use super::errors;
use super::gates::ApiRequests;
use super::handlers::{account, screen};
use super::mount::{ApiRouter, mount_api};
use crate::CoreConfig;
use crate::admin_shell::admin_slots;
use crate::admin_shell::domain::registry::MenuItem;
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::admin_shell::infrastructure::routes::mount_admin;
use crate::compat_foundation::application::api::sessions;
use crate::compat_foundation::application::api::switches::{api_switches, insert_missing};
use crate::installer_deploy::application::steps::{InstallContext, InstallStep, StepFuture, StepKind};
use crate::installer_deploy::install_steps;

/// Admin path of the screen, relative to the admin prefix.
pub const SCREEN_PATH: &str = "api_connection";
/// Name of the scheduled removal of ended sessions.
pub const PRUNE_TASK: &str = "gp247-api-session-retention";

/// Declares the switches, the install step and the screen; runs in the core provider's `config` hook.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub fn configure(config: &mut Config) {
    api_switches(config);
    install_steps(config).add(Arc::new(ApiSettings));
    if !config.section::<CoreConfig>().routes_enabled {
        return;
    }
    admin_slots(config)
        .route(RouteRule::new(SCREEN_PATH))
        .route(RouteRule::new(format!("{SCREEN_PATH}/*")))
        .menu(
            MenuItem::link("system.api", "admin.menu_titles.api_manager", SCREEN_PATH)
                .parent("system")
                .icon("link")
                .order(60),
        );
}

/// Mounts the administrators' account routes, shapes the errors and schedules the removal of ended sessions.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub fn register(app: &mut Registrar) {
    errors::register(app);
    app.instance(ApiRequests::default());
    // WHY: a refused form comes back with what was typed, kept in the session; a key must not be.
    app.errors().dont_flash(["apikey"]);
    // WHY with the screens: an application that turned the core's admin area off has no screen to shut this door on.
    if app.config().section::<CoreConfig>().routes_enabled {
        mount_admin(app, true, |_| {}, screen_routes);
        mount_api(app, account_routes);
    }
    app.schedule()
        .call(remove_ended_sessions)
        .name(PRUNE_TASK)
        .daily()
        .on_one_runner()
        .without_overlapping();
}

/// The screen of the owner.
fn screen_routes(route: &mut Router) {
    route.get("/api_connection", screen::show);
    route.post("/api_connection", screen::store);
    route.post("/api_connection/switch", screen::turn);
    route.post("/api_connection/{id}", screen::update);
    route.post("/api_connection/{id}/delete", screen::destroy);
}

/// The administrators' own account.
fn account_routes(api: &mut ApiRouter<'_>) {
    api.admin_sign_in(|route| {
        route.post("/login", account::login);
        route.post("/refresh", account::refresh);
    });
    api.admin_account(|route| {
        route.post("/logout", account::logout);
        route.get("/info", account::info);
        route.get("/sessions", account::list_sessions);
        route.delete("/sessions/{id}", account::revoke_session);
    });
}

/// Removes the sessions that ended long enough ago.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-token-lifetime
pub async fn remove_ended_sessions() {
    match sessions::prune().await {
        Ok(0) => {}
        Ok(removed) => tracing::info!(removed, "ended API sessions removed"),
        Err(error) => tracing::warn!(%error, "ended API sessions not removed"),
    }
}

/// The switches as rows, so the owner sees what is in force. Never changes one already there.
struct ApiSettings;

impl InstallStep for ApiSettings {
    fn name(&self) -> &'static str {
        "core.api_settings"
    }

    fn kind(&self) -> StepKind {
        StepKind::Converge
    }

    fn run<'a>(&'a self, _context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(insert_missing())
    }
}
