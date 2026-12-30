//! Wiring of `plugin-manager` into the core provider: the declarative kind, the admin paths and menu, the health
//! checks, then the locked kinds and bundled plugins, the running extensions, the lifecycle service, the
//! capability registries, the external-service client, the scheduled health checks and the routes.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-extension-tier-model
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events
// @aidlc-adr ADR-plugin-manager-capability-registry
// @aidlc-adr ADR-plugin-manager-bundled-plugin-toggle
// @aidlc-adr ADR-plugin-manager-service-registration-and-health
// @aidlc-story US-plugin-manager-bundled-plugin-toggle
// @aidlc-story US-plugin-manager-external-service-registration
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::path::{Path, PathBuf};
use std::sync::Arc;

use laravel::config::Config;
use laravel::container::{Container, Registrar};

use super::checks::{
    IntegrityCheck, LicenseCheck, OrphanCheck, ServiceHealthCheck, StagingLeftoverCheck, StorageWritableCheck,
    TemplateSandboxCheck,
};
use super::routes;
use super::sandbox::child::Launch;
use crate::admin_shell::application::registry::admin_slots;
use crate::admin_shell::domain::registry::MenuItem;
use crate::admin_shell::domain::route_rule::RouteRule;
use crate::compat_foundation::infrastructure::provider::CoreConfig;
use crate::plugin_manager::application::active::{ActiveExtensions, PLUGIN_PATH_PREFIX};
use crate::plugin_manager::application::bundled::{lock_bundled, shipped_templates};
use crate::plugin_manager::application::capabilities::{CaptchaCapability, ServiceCapabilities, declared_providers};
use crate::plugin_manager::application::config::PluginManagerConfig;
use crate::plugin_manager::application::declarative::DeclarativeKind;
use crate::plugin_manager::application::kinds::{declare_kind, lock_kinds};
use crate::plugin_manager::application::lifecycle::ExtensionLifecycle;
use crate::plugin_manager::application::marketplace::{MarketplaceClient, local_items, update_check};
use crate::plugin_manager::application::sandbox::SandboxConfig;
use crate::plugin_manager::application::sandbox::pool::SandboxPool;
#[cfg(feature = "testing")]
use crate::plugin_manager::application::sandbox::{SandboxTasks, SandboxTestConfig};
use crate::plugin_manager::application::service_client::ExternalServiceClient;
use crate::plugin_manager::application::service_health::check_all_services;
#[cfg(not(feature = "testing"))]
use crate::plugin_manager::domain::sandbox::{MAX_MEMORY_MB, MIN_MEMORY_MB};
use crate::plugin_manager::domain::version::running_core;
use crate::system_cli::health_checks;

/// Admin path of the extension screens (administrators only).
pub const MANAGER_PATH: &str = "extension";

/// Why the application refused to start: two kinds claim the same tier, or a kind is not installable.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
#[derive(Debug, thiserror::Error)]
#[error("extension kinds are invalid: {0}")]
pub struct InvalidExtensionKinds(String);

/// Outcome of locking the kinds, checked in `boot` (registration cannot fail).
struct KindLockOutcome(Option<String>);

/// `path` resolved against the application's base path when relative.
fn resolve(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// The settings with both directories made absolute.
fn resolved_config(config: &Config) -> PluginManagerConfig {
    let base = config.app.base_path.clone();
    let mut settings = config.section::<PluginManagerConfig>().clone();
    settings.plugin_storage = resolve(&base, &settings.plugin_dir()).to_string_lossy().into_owned();
    settings.staging = resolve(&base, &settings.staging_dir()).to_string_lossy().into_owned();
    settings
}

/// Declares the declarative kind, the admin paths, the menu and the health checks; runs in the core provider's
/// `config` hook.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn configure(config: &mut Config) {
    let settings = resolved_config(config);
    declare_kind(config, Arc::new(DeclarativeKind::new(settings.plugin_dir())));
    health_checks(config)
        .add(Arc::new(StorageWritableCheck))
        .add(Arc::new(IntegrityCheck))
        .add(Arc::new(OrphanCheck))
        .add(Arc::new(StagingLeftoverCheck))
        .add(Arc::new(ServiceHealthCheck))
        .add(Arc::new(LicenseCheck))
        .add(Arc::new(TemplateSandboxCheck));
    if !config.section::<CoreConfig>().routes_enabled {
        return;
    }
    let slots = admin_slots(config);
    // WHY administrators only: installing code-free extensions still changes what every store serves.
    slots
        .route(RouteRule::new(MANAGER_PATH).administrator_only())
        .route(RouteRule::new(format!("{MANAGER_PATH}/*")).administrator_only())
        .route(RouteRule::new(format!("{PLUGIN_PATH_PREFIX}/*")))
        // WHY: the extension screens read `plugin.manager.*`, `plugin.service.*`, … (S-Cart PHP keys).
        .translation_prefix("plugin.");
    for item in menu() {
        slots.menu(item);
    }
}

/// Menu entries of the extension screens.
fn menu() -> [MenuItem; 4] {
    [
        MenuItem::group("extension", "plugin.manager.title")
            .icon("puzzle")
            .order(700),
        MenuItem::link("extension.list", "plugin.manager.title", MANAGER_PATH)
            .parent("extension")
            .icon("package")
            .order(10),
        MenuItem::link(
            "extension.online",
            "admin.extension.online",
            format!("{MANAGER_PATH}/online"),
        )
        .parent("extension")
        .icon("store")
        .order(15),
        MenuItem::link("extension.keys", "plugin.manager.keys", format!("{MANAGER_PATH}/keys"))
            .parent("extension")
            .icon("key")
            .order(20),
    ]
}

/// Locks the kinds every crate declared and registers the running extensions, the lifecycle service and the
/// capability registries, then the routes.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub fn register(app: &mut Registrar) {
    // WHY: a refused service registration or license must never copy the typed key into the session as old
    // input.
    app.errors().dont_flash(["secret", "license"]);
    let settings = resolved_config(app.config());
    let core = app.config().section::<CoreConfig>().clone();
    app.instance(declared_providers::<CaptchaCapability>(app.config()));
    app.instance(ExternalServiceClient::new());
    app.instance(MarketplaceClient::new());
    app.instance(sandbox_pool(app.config()));
    let services = ServiceCapabilities::declared(app.config());
    match lock_kinds(app.config()).and_then(|kinds| lock_bundled(app.config()).map(|bundled| (kinds, bundled))) {
        Ok((kinds, bundled)) => {
            let active = Arc::new(
                ActiveExtensions::new(kinds, core.config_check_interval_ms)
                    .with_bundled(bundled)
                    .with_shipped_templates(shipped_templates(app.config())),
            );
            let lifecycle = ExtensionLifecycle::new(active.clone(), settings.clone(), running_core())
                .with_service_capabilities(services);
            app.instance(lifecycle);
            app.instance_as(active);
            app.instance(KindLockOutcome(None));
        }
        Err(problems) => {
            let message = problems.join("; ");
            tracing::error!(%message, "extension kinds are invalid; the application will not start");
            app.instance(KindLockOutcome(Some(message)));
        }
    }
    schedule_tasks(app);
    routes::mount(app, core.routes_enabled, settings.upload_limit_mb());
}

/// The pool of sandbox processes for installed templates and plugins. On a system that cannot limit a process it stays
/// without processes: installed packages then neither render nor install, `gp247:doctor` says why, and everything
/// shipped with the product works. So does a memory setting out of range in an application without the front crate,
/// which otherwise refuses to start with it.
#[cfg(not(feature = "testing"))]
fn sandbox_pool(config: &Config) -> SandboxPool {
    let settings = config.section::<SandboxConfig>();
    let launch = if (MIN_MEMORY_MB..=MAX_MEMORY_MB).contains(&settings.memory_mb) {
        Launch::this_binary(settings.memory_mb, config.app.debug)
    } else {
        Err(format!(
            "GP247_THEME_MEMORY_MB must be between {MIN_MEMORY_MB} and {MAX_MEMORY_MB}"
        ))
    };
    SandboxPool::new(launch, settings.workers)
}

/// The pool of a test application: processes started from the program the test names, else the tasks run inside the
/// test process, which is not the application's binary.
#[cfg(feature = "testing")]
fn sandbox_pool(config: &Config) -> SandboxPool {
    let settings = config.section::<SandboxConfig>();
    match config.section::<SandboxTestConfig>().program.as_str() {
        "" => {
            let tasks = config.get::<SandboxTasks>().cloned();
            SandboxPool::in_process(tasks.unwrap_or_else(|| SandboxTasks::with([])), settings.workers)
        }
        program => SandboxPool::new(Ok(Launch::program(program, settings.memory_mb)), settings.workers),
    }
}

/// Scheduled tasks: service health every minute and the update check every hour (the marketplace is asked when
/// the kept result expired), each on one runner (needs
/// `schedule:work` and a shared cache).
fn schedule_tasks(app: &mut Registrar) {
    app.schedule()
        .call(|| async {
            if let Ok(active) = laravel::resolve::<ActiveExtensions>().await {
                let snapshot = active.current().await;
                // WHY not forced: hourly runs ask the marketplace only when the kept result outlived its TTL.
                update_check(local_items(&snapshot), false).await;
            }
        })
        .name("gp247-extension-update-check")
        .hourly()
        .without_overlapping()
        .on_one_runner();
    app.schedule()
        .call(|| async {
            check_all_services().await;
        })
        .name("gp247-extension-service-health")
        .every_minute()
        .without_overlapping()
        .on_one_runner();
}

/// Stops the application when the kinds could not be locked.
///
/// # Errors
///
/// [`InvalidExtensionKinds`] listing the problems.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn boot(app: &Container) -> laravel::Result<()> {
    match &app.resolve::<KindLockOutcome>().await?.0 {
        Some(message) => Err(InvalidExtensionKinds(message.clone()).into()),
        None => Ok(()),
    }
}
