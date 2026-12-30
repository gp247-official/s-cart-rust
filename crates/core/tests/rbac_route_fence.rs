//! Feature-Test: every route under the admin prefix runs the RBAC middleware and serves a declared path, and a
//! route mounted around the fence is caught by the check instead of opening a hole (MC-security-baseline-release).
// @aidlc-unit rbac
// @aidlc-story US-rbac-handler-authorization
// @aidlc-adr ADR-rbac-admin-route-fence

mod support;

use gp247_core::admin_shell::{AdminRegistry, mount_admin};
use gp247_core::rbac::unfenced_admin_routes;
use gp247_core::testing::assert_test_database;
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

const PREFIX: &str = "/gp247_admin";

/// Test application with a route registered straight under the admin prefix, around `mount_admin`.
fn with_rogue_route() -> Application {
    support::configure()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/gp247_admin/rogue", async || "rogue");
            });
        })
        .create()
}

/// Every admin route of the core runs the RBAC middleware and serves a declared path.
#[laravel::test(app = support::create)]
async fn every_admin_route_of_the_core_is_fenced(app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    let admin_routes = app
        .routes()
        .iter()
        .filter(|route| route.uri.starts_with(PREFIX))
        .count();
    assert!(admin_routes >= 15, "only {admin_routes} admin routes found");

    let unfenced = unfenced_admin_routes(app.routes(), &registry, PREFIX);

    assert!(unfenced.is_empty(), "{unfenced:#?}");
}

/// A route registered around the fence is reported, so the build fails before the hole ships.
#[laravel::test(app = with_rogue_route)]
async fn a_route_mounted_around_the_fence_is_reported(app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");

    let unfenced = unfenced_admin_routes(app.routes(), &registry, PREFIX);

    let problems: Vec<&str> = unfenced
        .iter()
        .filter(|found| found.route.ends_with("/gp247_admin/rogue"))
        .map(|found| found.problem)
        .collect();
    assert_eq!(problems.len(), 2, "{unfenced:#?}");
    assert!(problems[0].contains("RBAC middleware"));
    assert!(problems[1].contains("declared"));
}

/// A crate that mounts a screen through the shell but forgets to declare its path.
struct ForgetfulProvider;

impl ServiceProvider for ForgetfulProvider {
    /// Mounts the screen without declaring it.
    fn register(&self, app: &mut Registrar) {
        mount_admin(
            app,
            true,
            |_| {},
            |route| {
                route.get("/hidden", async || "hidden");
            },
        );
    }
}

/// Test application with the forgetful crate installed.
fn with_forgetful_crate() -> Application {
    support::configure()
        .with_providers(|providers| {
            providers.add(ForgetfulProvider);
        })
        .create()
}

/// A screen whose path no crate declared is refused to everyone, administrators and wildcard permissions included.
#[laravel::test(app = with_forgetful_crate)]
async fn an_undeclared_admin_screen_is_refused_to_everyone(app: Application) {
    assert_test_database().await;
    let staff = support::staff("wildcard").await;
    support::grant_permission(&staff, "everything", "ANY::gp247_admin/*").await;
    let admin = support::staff("owner").await;
    support::grant_role(&admin, "administrator").await;

    app.get("/gp247_admin/hidden")
        .acting_as(&staff)
        .await
        .assert_forbidden();
    app.get("/gp247_admin/hidden")
        .acting_as(&admin)
        .await
        .assert_forbidden();
}
