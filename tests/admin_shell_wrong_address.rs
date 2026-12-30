//! Feature-Test (app level): a wrong address of the admin area answers with the error page of the admin area, in its frame
//! and with its menu for an administrator, and never with a page of the shop; a wrong address of the shop still does.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-inertia-react-shell
// @aidlc-story US-SEO-006

use gp247_core::admin_shell::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::seed_languages;
use gp247_core::testing::assert_test_database;
use laravel::model::create;
use laravel::testing::prelude::*;

/// The app on the guarded test database.
fn create_app() -> Application {
    app::testing::configure().create()
}

/// An administrator who may not open anything in particular.
async fn clerk() -> AdminUser {
    seed_languages().await.expect("translations");
    create!(AdminUser {
        id: "AU-lost",
        username: "lost",
        password: "Correct-Horse-9",
        name: "Lost Clerk",
        email: "lost@example.test",
    })
    .await
    .expect("administrator")
}

#[laravel::test(app = create_app)]
async fn an_administrator_at_a_wrong_address_stays_in_the_admin_area(app: Application) {
    assert_test_database().await;
    let clerk = clerk().await;

    let page = app
        .get("/gp247_admin/nothing/here")
        .acting_as(&clerk)
        .await
        .assert_not_found()
        .assert_inertia();

    assert_eq!(page.page().component, "core::Error");
    page.equals("error.status", 404)
        .equals("auth.user.name", "Lost Clerk")
        .has("menu")
        .equals("app.adminPrefix", "/gp247_admin");
}

#[laravel::test(app = create_app)]
async fn a_visitor_at_a_wrong_admin_address_learns_nothing_about_who_works_there(app: Application) {
    assert_test_database().await;
    seed_languages().await.expect("translations");

    let page = app
        .get("/gp247_admin/nothing")
        .await
        .assert_not_found()
        .assert_inertia();

    assert_eq!(page.page().component, "core::Error");
    let props = &page.page().props;
    assert!(props["auth"]["user"].is_null());
    assert_eq!(props["menu"].as_array().map(Vec::len), Some(0), "{:?}", props["menu"]);
}

#[laravel::test(app = create_app)]
async fn a_wrong_address_of_the_shop_shows_the_page_of_the_shop(app: Application) {
    assert_test_database().await;
    seed_languages().await.expect("translations");

    // An address that only begins like the admin area belongs to the shop.
    for address in ["/nothing/here", "/gp247_administration/x"] {
        let body = app.get(address).await.assert_not_found().text();
        assert!(!body.contains("core::Error"), "{address}");
    }
}
