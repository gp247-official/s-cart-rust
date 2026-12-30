//! Feature-Test (app level): the S-Cart app reports the version of every GP247 crate compiled into it — the Server
//! info screen, `gp247:info` and the binary line of `gp247:doctor` all read the same registry, so a crate that does
//! not declare itself would show as missing although it is installed.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-server-info-gp247-versions
// @aidlc-adr ADR-admin-shell-gp247-version-display

use gp247_core::admin_shell::{AdminRegistry, AdminUser};
use gp247_core::rbac::application::seed::{assign_role, seed_rbac};
use gp247_core::testing::assert_test_database;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const SERVER_INFO: &str = "/gp247_admin/server_info";

/// The app on the guarded test database.
fn create_app() -> Application {
    app::testing::configure().create()
}

/// The registry of the app lists core, front, shop and mcp in their fixed order, each at the version it was built at.
#[laravel::test(app = create_app)]
async fn the_registry_of_the_s_cart_app_lists_every_gp247_crate_compiled_in(_app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");

    let packages: Vec<(&str, &str)> = registry
        .packages()
        .iter()
        .map(|package| (package.name.as_str(), package.version.as_str()))
        .collect();

    let names: Vec<&str> = packages.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["gp247-core", "gp247-front", "gp247-shop", "gp247-mcp"]);
    assert_eq!(packages[1].1, gp247_front::VERSION);
    assert_eq!(packages[2].1, gp247_shop::VERSION);
    assert_eq!(packages[3].1, gp247_mcp::VERSION);
}

/// An administrator opening Server info on the app sees the shop (and every other GP247 crate) in the GP247 block.
#[laravel::test(app = create_app)]
async fn the_server_info_screen_of_the_app_shows_the_shop_version(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    let core_version = registry.packages()[0].version.clone();

    app.get(SERVER_INFO)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals(
            "gp247",
            json!([
                {"package": "gp247-core", "version": core_version},
                {"package": "gp247-front", "version": gp247_front::VERSION},
                {"package": "gp247-shop", "version": gp247_shop::VERSION},
                {"package": "gp247-mcp", "version": gp247_mcp::VERSION}
            ]),
        );
}

/// Creates an administrator (rolled back with the test), with the default translations and roles in place.
async fn administrator() -> AdminUser {
    gp247_core::compat_foundation::infrastructure::translations::seed_languages()
        .await
        .expect("seed translations");
    let admin = create!(AdminUser {
        id: "AU-owner",
        username: "owner",
        password: "Correct-Horse-9",
        name: "Owner",
        email: "owner@example.test",
    })
    .await
    .expect("create administrator");
    seed_rbac("gp247_admin").await.expect("seed default roles");
    assign_role("owner", "administrator")
        .await
        .expect("assign role")
        .expect("known administrator and role");
    admin
}
