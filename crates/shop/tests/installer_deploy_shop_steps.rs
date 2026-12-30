//! Feature-Test: a new shop has its currencies and order statuses; updates bring new settings and labels but never an
//! order status the owner deleted.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry
// @aidlc-adr ADR-installer-deploy-sample-content

mod support;

use gp247_core::installer_deploy::InstallContext;
use gp247_core::installer_deploy::application::steps::InstallSteps;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;

/// Runs the install steps (`update` false) or the ones an update repeats; returns the rows added.
async fn run_steps(update: bool) -> u64 {
    let steps = laravel::resolve::<InstallSteps>().await.expect("steps");
    let Ok(reports) = steps.run(&InstallContext::default(), update).await else {
        panic!("a step failed");
    };
    reports.iter().map(|report| report.added).sum()
}

/// A site that wants sample content.
fn with_sample_content() -> InstallContext {
    InstallContext {
        sample_content: true,
        ..InstallContext::default()
    }
}

/// Number of rows of `table`.
async fn rows(table: &'static str) -> u64 {
    db::table(table).count().await.expect("count")
}

/// A new shop is ready to sell: three currencies, all statuses.
#[laravel::test(app = support::create)]
async fn a_new_shop_has_its_currencies_and_statuses() {
    assert_test_database().await;
    run_steps(false).await;
    assert_eq!(rows("gp247_shop_currency").await, 3);
    assert_eq!(rows("gp247_shop_order_status").await, 7);
    assert_eq!(rows("gp247_shop_payment_status").await, 4);
    assert_eq!(rows("gp247_shop_shipping_status").await, 4);
    assert_eq!(run_steps(false).await, 0, "running again adds nothing");
}

/// The owner deleted a status and lost a setting and a label; the update restores the last two only.
#[laravel::test(app = support::create)]
async fn an_update_never_brings_back_a_deleted_order_status() {
    assert_test_database().await;
    run_steps(false).await;
    db::query!("DELETE FROM gp247_shop_order_status WHERE id = 6")
        .update()
        .await
        .expect("owner deletes");
    db::query!("DELETE FROM gp247_shop_currency WHERE code = 'JPY'")
        .update()
        .await
        .expect("owner deletes");
    db::query!("DELETE FROM gp247_admin_config WHERE key = 'product_tags'")
        .update()
        .await
        .expect("older version");
    assert_eq!(run_steps(true).await, 1);
    assert_eq!(rows("gp247_shop_order_status").await, 6);
    assert_eq!(rows("gp247_shop_currency").await, 2);
}

/// The shop with the layout-only template of the front's fixtures as the one new sites use.
fn plain_template() -> Application {
    support::storefront::configure()
        .with_env("GP247_THEME_DEFAULT", "Plain")
        .create()
}

/// A new shop links to all its products and shows the newest ones on the home page, once; a second run adds nothing.
#[laravel::test(app = plain_template)]
async fn a_new_shop_shows_its_products_from_the_menu_and_the_home_page(app: Application) {
    support::storefront::shop_ready().await;
    let template = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../front/tests/fixtures/templates/plain");
    gp247_core::testing::extensions::install_and_activate(&template)
        .await
        .expect("template");
    let steps = laravel::resolve::<InstallSteps>().await.expect("steps");
    assert!(steps.run(&with_sample_content(), false).await.is_ok());
    support::storefront::product("1", "new-arrival", "New arrival", "15").await;
    let html = app.get("/").await.text();
    assert_eq!(html.matches("storefront-home-new-products").count(), 1, "{html}");
    let (_, below) = html.split_once("</main>").expect("main part");
    assert!(
        below.contains("storefront-home-new-products"),
        "products in their block: {html}"
    );
    let menu = db::query!(r#"SELECT url FROM gp247_front_link WHERE "group" = 'menu' AND name = 'front.all_product'"#)
        .scalar::<String>()
        .await
        .expect("menu");
    assert_eq!(menu.as_deref(), Some("/product"));
    app.get("/product").await.assert_ok().assert_see("New arrival");
    let Ok(again) = steps.run(&with_sample_content(), false).await else {
        panic!("a step failed");
    };
    assert_eq!(again.iter().map(|report| report.added).sum::<u64>(), 0);
}

/// The product link and block the owner deleted do not come back with an update.
#[laravel::test(app = support::create)]
async fn an_update_never_brings_back_the_deleted_product_link() {
    assert_test_database().await;
    let steps = laravel::resolve::<InstallSteps>().await.expect("steps");
    assert!(steps.run(&with_sample_content(), false).await.is_ok());
    db::query!("DELETE FROM gp247_front_link")
        .update()
        .await
        .expect("owner deletes");
    db::query!("DELETE FROM gp247_front_layout_block")
        .update()
        .await
        .expect("owner deletes");
    assert!(steps.run(&with_sample_content(), true).await.is_ok());
    assert_eq!(rows("gp247_front_link").await, 0);
    assert_eq!(rows("gp247_front_layout_block").await, 0);
}
