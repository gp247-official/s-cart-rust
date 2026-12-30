//! Feature-Test: the catalog screens plug into the core admin shell — every catalog route sits behind the core
//! permission fence on a declared S-Cart path, the catalog menu shows to an administrator, and a staff member
//! granted one screen by an S-Cart permission (`http_uri`) opens that screen only.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-007
// @aidlc-story US-SADM-002
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

mod support;

use gp247_core::admin_shell::AdminRegistry;
use gp247_core::rbac::unfenced_admin_routes;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use support::admin::{admin, create, owner};

const PREFIX: &str = "/gp247_admin";

/// Every admin route, catalog screens included, runs the RBAC middleware and serves a declared path.
#[laravel::test(app = create)]
async fn every_catalog_route_is_behind_the_admin_fence(app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    let catalog: Vec<String> = app
        .routes()
        .iter()
        .map(|route| route.uri.clone())
        .filter(|uri| {
            ["brand", "supplier", "category", "attribute_group", "product_tag"]
                .iter()
                .any(|s| uri.starts_with(&format!("{PREFIX}/{s}")))
        })
        .collect();
    assert!(catalog.len() >= 20, "{catalog:?}");

    let unfenced = unfenced_admin_routes(app.routes(), &registry, PREFIX);
    assert!(unfenced.is_empty(), "{unfenced:#?}");
}

/// The catalog group and its screens appear in an administrator's menu.
#[laravel::test(app = create)]
async fn the_catalog_menu_shows_to_an_administrator(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(format!("{PREFIX}/brand"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let menu = serde_json::to_string(&page.page().props["menu"]).unwrap();
    for path in ["category", "brand", "supplier", "attribute_group", "product_tag"] {
        assert!(
            menu.contains(&format!("\"path\":\"{path}\"")),
            "{path} missing from {menu}"
        );
    }
}

/// A permission written for S-Cart PHP (`GET::gp247_admin/brand`) opens the brand list and nothing else.
#[laravel::test(app = create)]
async fn an_s_cart_permission_opens_only_the_screen_it_names(app: Application) {
    assert_test_database().await;
    let clerk = admin("clerk", None).await;
    let permission = db::query!(
        "INSERT INTO gp247_admin_permission (name, slug, http_uri) VALUES ('Brands', 'brand.view', 'GET::gp247_admin/brand') RETURNING id"
    )
    .scalar::<i32>()
    .await
    .unwrap()
    .unwrap();
    let user = clerk.id.as_str();
    db::query!("INSERT INTO gp247_admin_user_permission (user_id, permission_id) VALUES ({user}, {permission})")
        .update()
        .await
        .unwrap();
    laravel::resolve::<gp247_core::rbac::application::snapshot::RbacStore>()
        .await
        .unwrap()
        .invalidate()
        .await
        .unwrap();

    app.get(format!("{PREFIX}/brand")).acting_as(&clerk).await.assert_ok();
    app.get(format!("{PREFIX}/category"))
        .acting_as(&clerk)
        .await
        .assert_forbidden();
    app.post(format!("{PREFIX}/brand"))
        .acting_as(&clerk)
        .json(serde_json::json!({ "name": "No", "image": "/a.png", "sort": "0" }))
        .await
        .assert_forbidden();
}
