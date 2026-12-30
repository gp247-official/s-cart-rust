//! Feature-Test: the front CMS screens plug into the core admin shell — every CMS route sits behind the core
//! permission fence on a declared S-Cart path, the content menu shows to an administrator, a `view.all` staff
//! member reads the screens but cannot change them, and the label seed adds only missing rows.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006
// @aidlc-adr ADR-front-admin-admin-plugin-registration

mod support;

use gp247_core::admin_shell::AdminRegistry;
use gp247_core::rbac::unfenced_admin_routes;
use gp247_core::testing::assert_test_database;
use gp247_front::front_admin::infrastructure::seed::seed_front_admin;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, admin, create, owner};

const SCREENS: [&str; 5] = ["banner", "banner_type", "page", "link", "link_group"];

/// Every admin route, CMS screens included, runs the RBAC middleware and serves a declared path.
#[laravel::test(app = create)]
async fn every_front_admin_route_is_fenced_and_declared(app: Application) {
    let registry = laravel::resolve::<AdminRegistry>().await.expect("registry");
    let content: Vec<String> = app
        .routes()
        .iter()
        .map(|route| route.uri.clone())
        .filter(|uri| SCREENS.iter().any(|s| uri.starts_with(&format!("{ADMIN}/{s}"))))
        .collect();
    assert!(content.len() >= 21, "{content:?}");
    let unfenced = unfenced_admin_routes(app.routes(), &registry, ADMIN);
    assert!(unfenced.is_empty(), "{unfenced:#?}");
}

/// The content group and its screens appear in an administrator's menu; banner types and link groups do not.
#[laravel::test(app = create)]
async fn the_content_menu_shows_to_an_administrator(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(format!("{ADMIN}/page"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let menu = serde_json::to_string(&page.page().props["menu"]).unwrap();
    for path in ["page", "banner", "link"] {
        assert!(
            menu.contains(&format!("\"path\":\"{path}\"")),
            "{path} missing from {menu}"
        );
    }
    assert!(!menu.contains("\"path\":\"banner_type\""), "{menu}");
}

/// `view.all` opens every CMS screen but every write is refused.
#[laravel::test(app = create)]
async fn view_all_can_read_but_not_write_front_content(app: Application) {
    assert_test_database().await;
    let reader = admin("reader", Some("view.all")).await;
    for screen in SCREENS {
        app.get(format!("{ADMIN}/{screen}"))
            .acting_as(&reader)
            .await
            .assert_ok();
        app.post(format!("{ADMIN}/{screen}"))
            .acting_as(&reader)
            .json(json!({ "name": "x" }))
            .await
            .assert_forbidden();
    }
}

/// The seed inserts the labels of the screens once and keeps a text the owner changed.
#[laravel::test(app = create)]
async fn the_front_admin_seed_adds_missing_labels_only(app: Application) {
    assert_test_database().await;
    let _ = &app;
    seed_front_admin().await.unwrap();
    db::query!(
        "UPDATE gp247_languages SET text = 'Mine' WHERE code = 'admin.front_admin.rule.required' AND location = 'en'"
    )
    .update()
    .await
    .unwrap();
    let again = seed_front_admin().await.unwrap();
    assert_eq!(again.translations, 0);
    let text = db::query!(
        "SELECT text FROM gp247_languages WHERE code = 'admin.front_admin.rule.required' AND location = 'en'"
    )
    .scalar::<String>()
    .await
    .unwrap();
    assert_eq!(text.as_deref(), Some("Mine"));
}
