//! Feature-Test: on a new site the owner can file the first menu link and the first banner without creating a group or a
//! type first.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

mod support;

use gp247_core::installer_deploy::InstallContext;
use gp247_core::installer_deploy::application::steps::InstallSteps;
use gp247_core::installer_deploy::domain::product::Product;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, create, owner};

/// Runs the install steps of the front and the core.
async fn install_steps(context: &InstallContext) {
    assert_test_database().await;
    let steps = laravel::resolve::<InstallSteps>().await.expect("steps");
    assert!(steps.run(context, false).await.is_ok());
}

/// Links of the main menu, `(name, url)`.
async fn menu() -> Vec<(String, Option<String>)> {
    db::query!("SELECT name, url FROM gp247_front_link WHERE \"group\" = 'menu' ORDER BY sort, name")
        .select_as()
        .await
        .expect("menu")
}

/// The groups and types of S-Cart are there, so the first link and the first banner are saved at once.
#[laravel::test(app = create)]
async fn the_first_link_and_banner_of_a_new_site_can_be_saved(app: Application) {
    install_steps(&InstallContext::default()).await;
    assert!(menu().await.is_empty(), "a new menu has no sample link");
    let owner = owner().await;
    app.post(format!("{ADMIN}/link"))
        .acting_as(&owner)
        .json(json!({ "name": "About us", "type": "", "url": "/about.html", "target": "_self", "collection_id": "", "group": "menu", "sort": "1", "status": "1" }))
        .await
        .assert_redirect();
    assert_eq!(
        menu().await,
        [("About us".to_string(), Some("/about.html".to_string()))]
    );
    app.post(format!("{ADMIN}/banner"))
        .acting_as(&owner)
        .json(json!({ "name": "Opening", "image": "/data/banner/a.jpg", "url": "", "type": "banner", "target": "_self", "sort": "1", "html": "", "status": "1" }))
        .await
        .assert_redirect();
    let banners = db::table("gp247_front_banner").count().await.expect("banners");
    assert_eq!(banners, 1);
}

/// A product that declares its address gets one menu link to it, once.
#[laravel::test(app = create)]
async fn a_product_with_an_address_gets_one_menu_link() {
    let context = InstallContext {
        product: Product::declared("My CMS", "https://cms.example.com"),
        ..InstallContext::default()
    };
    install_steps(&context).await;
    install_steps(&context).await;
    assert_eq!(
        menu().await,
        [("My CMS".to_string(), Some("https://cms.example.com".to_string()))]
    );
}
