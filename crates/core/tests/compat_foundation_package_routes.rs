//! Feature-Test: a crate's routes follow its configured prefix and switch, so a developer can move them or
//! replace them with application routes without editing the crate.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-developer-route-override
// @aidlc-adr ADR-compat-foundation-package-route-config

mod support;

use gp247_core::CoreConfig;
use gp247_core::admin_shell::{admin_slots, mount_admin};
use laravel::container::Registrar;
use laravel::foundation::{ApplicationBuilder, ServiceProvider};
use laravel::testing::prelude::*;

/// A screen of the core admin area, registered through the same seam as the crate's real routes.
pub async fn crate_screen() -> &'static str {
    "crate screen"
}

/// The application's own replacement for that screen.
pub async fn app_screen() -> &'static str {
    "app screen"
}

/// Mounts [`crate_screen`] with the core's route configuration, as a crate provider does: admin screens go
/// through the admin shell (here a public page, so the probe needs no sign-in).
struct CrateScreens;

impl ServiceProvider for CrateScreens {
    fn config(&self, config: &mut laravel::config::Config, _env: &laravel::config::Env) {
        admin_slots(config).public_routes(["__probe"]);
    }

    fn register(&self, app: &mut Registrar) {
        let enabled = app.config().section::<CoreConfig>().routes_enabled;
        mount_admin(
            app,
            enabled,
            |route| {
                route.get("/__probe", crate_screen);
            },
            |_| {},
        );
    }
}

/// Test application with the probe screen mounted.
fn with_screens(builder: ApplicationBuilder) -> Application {
    builder
        .with_providers(|providers| {
            providers.add(CrateScreens);
        })
        .create()
}

/// Default configuration: the screen lives under the PHP-compatible admin prefix.
fn default_prefix() -> Application {
    with_screens(support::configure())
}

/// The operator moved the admin area to `/backoffice`.
fn moved_prefix() -> Application {
    with_screens(support::configure().with_env("GP247_ADMIN_PREFIX", "backoffice"))
}

/// The developer switched the core routes off and serves the same path from the application.
fn replaced_by_app() -> Application {
    with_screens(
        support::configure()
            .with_env("GP247_CORE_ROUTES", "false")
            .with_routing(|routing, _| {
                routing.web(|route| {
                    route.get("/gp247_admin/__probe", app_screen);
                });
            }),
    )
}

/// Out of the box a crate screen answers under the default admin prefix.
#[laravel::test(app = default_prefix)]
async fn a_crate_screen_answers_under_the_default_admin_prefix(app: Application) {
    app.get("/gp247_admin/__probe")
        .await
        .assert_ok()
        .assert_see("crate screen");
}

/// Changing the prefix moves every crate screen and leaves nothing at the old address.
#[laravel::test(app = moved_prefix)]
async fn changing_the_admin_prefix_moves_crate_screens(app: Application) {
    app.get("/backoffice/__probe")
        .await
        .assert_ok()
        .assert_see("crate screen");
    app.get("/gp247_admin/__probe").await.assert_status(404);
}

/// With the crate routes switched off the application serves its own screen on the same path, without a boot error.
#[laravel::test(app = replaced_by_app)]
async fn an_application_replaces_a_crate_screen_after_switching_crate_routes_off(app: Application) {
    app.get("/gp247_admin/__probe")
        .await
        .assert_ok()
        .assert_see("app screen");
}
