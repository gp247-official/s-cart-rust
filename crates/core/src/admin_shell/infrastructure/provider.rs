//! Wiring of `admin-shell` into the core provider: the core's own slots, the registry lock at start and
//! the admin routes.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-plugin-ui-slots
// @aidlc-adr ADR-admin-shell-ui-slot-registry

use std::sync::Arc;

use laravel::auth::AuthConfig;
use laravel::config::Config;
use laravel::container::{Container, Inject, Registrar};
use laravel::http::middleware::LimitUploads;
use laravel::model;
use laravel::prelude::*;

use super::handlers::notice::NOTICE_PATH;
use super::handlers::store_info;
use super::handlers::system_alerts::SYSTEM_ALERTS_PATH;
use super::models::AdminUser;
use super::notice_listeners;
use super::routes::{ADMIN_PATHS, ADMINISTRATOR_PATHS, ALWAYS_ALLOWED_PATHS, PUBLIC_PATHS};
use crate::admin_shell::application::alert_checks;
use crate::admin_shell::application::cache_actions::{self, CacheActions};
use crate::admin_shell::application::core_config::{HUB_PATH, core_forms, core_tabs, declare_readiness};
use crate::admin_shell::application::disk_space::DiskSpaceCheck;
use crate::admin_shell::application::notice_hub::NoticeHub;
use crate::admin_shell::application::notices::NoticeKinds;
use crate::admin_shell::application::password_policy::admin_audience;
use crate::admin_shell::application::readiness::FormReadiness;
use crate::admin_shell::application::registry::{admin_slots, describe_errors, lock_slots};
use crate::admin_shell::application::store_info_fields::StoreInfoFields;
use crate::admin_shell::domain::media_library::MediaCategory;
use crate::admin_shell::domain::registry::{MenuItem, Widget};
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::admin_shell::domain::server_info::Gp247Package;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::compat_foundation::infrastructure::routes::normalize_prefix;
use crate::system_cli::application::health_checks::health_checks;

/// Why the application refused to start: a crate declared invalid admin slots.
#[derive(Debug, thiserror::Error)]
#[error("admin slots are invalid: {0}")]
pub struct InvalidAdminSlots(String);

/// Why the application refused to start: the admin area would sit at the site root.
#[derive(Debug, thiserror::Error)]
#[error("GP247_ADMIN_PREFIX must not be empty while the core's admin routes are on")]
pub struct EmptyAdminPrefix;

/// Name of the look for new notices.
pub const NOTICE_TICK: &str = "gp247-admin-notices";
/// Largest form of a page that takes no file, in megabytes.
const FORM_MB: usize = 2;

/// Outcome of locking the slots, checked in `boot` (registration cannot fail).
struct SlotLockOutcome(Option<String>);

/// Makes administrators the application's session users and, while the core's routes are on, the core's
/// sign-in, home and reset screens its authentication pages. An application calls it from `with_auth`
/// (one session guard per application); with `GP247_CORE_ROUTES=false` it marks its own pages instead.
///
/// AI-DLC: unit admin-shell · story US-AUI-007
pub fn admin_auth(auth: &mut AuthConfig, config: &Config) {
    auth.session::<model::Users<AdminUser>>();
    if config.section::<CoreConfig>().routes_enabled {
        // WHY: Laravel only discovers `#[auth::page]` handlers of the `app` crate on its own.
        auth.discover(env!("CARGO_CRATE_NAME"));
    }
}

/// Declares the core's admin paths and the administrators' password audience; runs in the core
/// provider's `config` hook, next to the hooks of every other crate.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-plugin-ui-slots
pub fn configure(config: &mut Config) {
    alert_checks::declare(config);
    cache_actions::declare(config);
    declare_readiness(config);
    let routes_enabled = config.section::<CoreConfig>().routes_enabled;
    health_checks(config).add(Arc::new(DiskSpaceCheck));
    let slots = admin_slots(config);
    slots
        .password_audience(admin_audience())
        .package(Gp247Package::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")));
    for category in core_media_categories() {
        slots.media_category(category);
    }
    // WHY: with the core's routes off its screens do not exist, so neither their paths nor their menu entries do.
    if routes_enabled {
        slots.routes(ADMIN_PATHS).public_routes(PUBLIC_PATHS);
        for path in ALWAYS_ALLOWED_PATHS {
            slots.route(RouteRule::new(path).always_allow());
        }
        for path in ADMINISTRATOR_PATHS {
            slots.route(RouteRule::new(path).administrator_only());
        }
        for item in core_menu() {
            slots.menu(item);
        }
        store_info::declare(slots);
        slots
            .header_widget(Widget::new("core.alerts", "core::AlertCount", SYSTEM_ALERTS_PATH).order(-100))
            .header_widget(Widget::new("core.notices", "core::NoticeBell", NOTICE_PATH).order(1000))
            .dashboard_widget(Widget::new("core.alerts", "core::AlertSummary", SYSTEM_ALERTS_PATH).order(-100));
        for tab in core_tabs() {
            slots.config_tab(tab);
        }
        for form in core_forms() {
            slots.config_form(form);
        }
        notice_listeners::declare(config);
    }
}

/// The core's sidebar entries (S-Cart PHP nests the policy under System › Security; two levels here).
fn core_menu() -> [MenuItem; 11] {
    [
        MenuItem::link("dashboard", "admin.dashboard", "")
            .icon("home")
            .order(-100),
        MenuItem::group("system", "admin.menu_titles.ADMIN_SYSTEM")
            .icon("settings")
            .order(900),
        MenuItem::link("system.config", "admin.cfg_title", HUB_PATH)
            .parent("system")
            .icon("sliders")
            .order(10),
        MenuItem::link("system.custom_field", "admin.menu_titles.custom_field", "custom_field")
            .parent("system")
            .icon("list")
            .order(20),
        MenuItem::link("system.media", "admin.file_manager", "uploads")
            .parent("system")
            .icon("image")
            .order(30),
        MenuItem::link(
            "security.password_policy",
            "admin.menu_titles.password_policy",
            "password_policy",
        )
        .parent("system")
        .icon("shield")
        .order(50),
        MenuItem::link(
            "security.system_alerts",
            "admin.menu_titles.system_alerts",
            SYSTEM_ALERTS_PATH,
        )
        .parent("system")
        .icon("shield")
        .order(45),
        MenuItem::link("system.cache", "admin.menu_titles.cache_manager", "cache_config")
            .parent("system")
            .icon("server")
            .order(80),
        MenuItem::link("security.log", "admin.menu_titles.operation_log", "log")
            .parent("system")
            .icon("list")
            .order(52),
        MenuItem::link(
            "security.login_failures",
            "admin.menu_titles.login_failures",
            "login_failures",
        )
        .parent("system")
        .icon("shield")
        .order(54),
        MenuItem::link("system.server_info", "admin.menu_titles.server_info", "server_info")
            .parent("system")
            .icon("server")
            .order(90),
    ]
}

/// Categories of the media library that belong to no single crate (names of S-Cart PHP's file manager).
fn core_media_categories() -> [MediaCategory; 6] {
    [
        MediaCategory::images("content", "admin.media.category.content").order(10),
        MediaCategory::images("logo", "admin.media.category.logo").order(20),
        MediaCategory::images("avatar", "admin.media.category.avatar").order(30),
        MediaCategory::images("language", "admin.media.category.language").order(40),
        MediaCategory::documents("file", "admin.media.category.file").order(200),
        MediaCategory::images("other", "admin.media.category.other").order(210),
    ]
}

/// Locks every crate's slots and registers the locked registry; keeps configuration values out of old input.
pub fn register(app: &mut Registrar) {
    // WHY: configuration forms post their fields under `values`, secrets included; a failed save must never copy
    // a typed secret into the session as old input (the pages keep their own form state).
    app.errors().dont_flash(["values"]);
    super::page_expired::register(app);
    super::log_retention::register(app);
    super::alert_refresh::register(app);
    super::notice_retention::register(app);
    register_notices(app);
    let actions = app.config().get::<CacheActions>().cloned().unwrap_or_default();
    app.instance(actions);
    let readiness = app.config().get::<FormReadiness>().cloned().unwrap_or_default();
    app.instance(readiness);
    app.middleware().append(super::media_headers::media_headers);
    // WHY prepend: it must answer before the form check of the web pages, which reads the form.
    app.middleware().prepend(super::upload_origin::upload_origin);
    // WHY a limit for every form: the framework receives 16 MB of a file on any page, signed in or not, and only the two
    // upload screens take files; they have limits of their own.
    app.middleware().append(LimitUploads::megabytes(FORM_MB));
    app.middleware().append(super::handlers::notice::streams_are_no_pages);
    let store_fields = app.config().get::<StoreInfoFields>().cloned().unwrap_or_default();
    app.instance(store_fields);
    match lock_slots(app.config()) {
        Ok(registry) => {
            app.instance(registry);
            app.instance(SlotLockOutcome(None));
        }
        Err(errors) => {
            let message = describe_errors(&errors);
            tracing::error!(%message, "admin slots are invalid; the application will not start");
            app.instance(SlotLockOutcome(Some(message)));
        }
    }
}

/// The kinds of notices, the open streams, and the look for new rows a web server takes every second while one is open.
fn register_notices(app: &mut Registrar) {
    let kinds = app.config().get::<NoticeKinds>().cloned().unwrap_or_default();
    app.instance(kinds);
    app.instance(NoticeHub::default());
    app.ticks()
        .every(1.seconds(), async |hub: Inject<NoticeHub>| {
            hub.look().await;
        })
        .name(NOTICE_TICK)
        .when(|host| host.is_server());
}

/// Stops the application when the slots could not be locked, so a broken plugin never shows a half-built admin,
/// or when the admin area would share the site root with the storefront.
///
/// # Errors
///
/// [`EmptyAdminPrefix`]; [`InvalidAdminSlots`] listing every problem found.
pub async fn boot(app: &Container) -> laravel::Result<()> {
    let config = laravel::config();
    let core = config.section::<CoreConfig>();
    if core.routes_enabled && normalize_prefix(&core.admin_prefix).is_empty() {
        return Err(EmptyAdminPrefix.into());
    }
    let outcome = app.resolve::<SlotLockOutcome>().await?;
    match &outcome.0 {
        Some(message) => Err(InvalidAdminSlots(message.clone()).into()),
        None => Ok(()),
    }
}
