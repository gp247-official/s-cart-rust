//! Feature-Test: a new site has an "About us" page, menu links, banners and home page blocks to start from; nothing the
//! owner wrote, changed or deleted is touched by running the steps again or by an update.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-adr ADR-installer-deploy-sample-content

mod support;

use std::collections::BTreeMap;

use gp247_core::installer_deploy::InstallContext;
use gp247_core::installer_deploy::application::steps::InstallSteps;
use gp247_core::installer_deploy::domain::product::Product;
use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::testing::prelude::*;
use support::create;

/// Tables sample content goes to.
const TABLES: [&str; 5] = [
    "gp247_front_page",
    "gp247_front_page_description",
    "gp247_front_link",
    "gp247_front_banner",
    "gp247_front_layout_block",
];

/// The application with other storefront addresses: a path prefix and another suffix.
fn other_addresses() -> Application {
    support::configure()
        .with_env("GP247_FRONT_PREFIX", "shop")
        .with_env("GP247_SUFFIX_URL", ".htm")
        .create()
}

/// The application with the template of the fixtures that only has a layout as the one new sites use.
fn plain_template() -> Application {
    support::configure().with_env("GP247_THEME_DEFAULT", "Plain").create()
}

/// A site of `name` that wants sample content.
fn site(name: &str) -> InstallContext {
    InstallContext {
        product: Product::declared(name, ""),
        sample_content: true,
        ..InstallContext::default()
    }
}

/// Runs the install steps (`update` false) or the ones an update repeats; returns the rows the sample step added.
async fn run_steps(context: &InstallContext, update: bool) -> u64 {
    assert_test_database().await;
    let steps = laravel::resolve::<InstallSteps>().await.expect("steps");
    let Ok(reports) = steps.run(context, update).await else {
        panic!("a step failed");
    };
    reports
        .iter()
        .filter(|report| report.name == "front.sample_content")
        .map(|report| report.added)
        .sum()
}

/// Every row of the sample content tables, as text.
async fn contents() -> BTreeMap<&'static str, String> {
    let mut contents = BTreeMap::new();
    for table in TABLES {
        let sql = format!("SELECT COALESCE(string_agg(t::text, '|' ORDER BY t::text), '') FROM {table} t");
        let rows = db::default_connection()
            .expect("connection")
            // gp247-sql-safe: the table names are the constants above
            .query(db::AssertSqlSafe(sql))
            .scalar::<String>()
            .await
            .expect("read")
            .unwrap_or_default();
        contents.insert(table, rows);
    }
    contents
}

/// Address of the menu link `name`.
async fn menu_address(name: &str) -> Option<String> {
    db::query!(r#"SELECT url FROM gp247_front_link WHERE "group" = 'menu' AND name = {name}"#)
        .scalar::<String>()
        .await
        .expect("menu")
}

/// The "About us" page opens in every language of a new site, under the address its menu link has.
#[laravel::test(app = create)]
async fn a_new_site_has_an_about_page_in_every_language(app: Application) {
    run_steps(&site("Flower Market"), false).await;
    let address = menu_address("front.about").await.expect("menu link");
    assert_eq!(address, "/about.html");
    for (locale, title) in [("en", "About us"), ("vi", "Giới thiệu"), ("ja", "会社概要")] {
        let switched = app.get(format!("/locale/{locale}")).await;
        app.get(&address)
            .with_cookies_from(&switched)
            .await
            .assert_ok()
            .assert_see(title)
            .assert_see("Flower Market");
    }
}

/// The home page of a new site shows both banners and the welcome text, each once.
#[laravel::test(app = plain_template)]
async fn the_home_page_of_a_new_site_shows_banners_and_the_welcome_text(app: Application) {
    run_steps(&site("Flower Market"), false).await;
    support::install("plain").await.expect("template");
    let html = app.get("/").await.text();
    for once in ["front-hero-1.jpg", "front-hero-2.jpg", "Welcome to Flower Market"] {
        assert_eq!(html.matches(once).count(), 1, "{once}: {html}");
    }
    let (above, main) = html.split_once("<main>").expect("main part");
    let (main, below) = main.split_once("</main>").expect("main part");
    assert!(above.contains("front-hero-1.jpg"), "banners in their block: {html}");
    assert!(
        below.contains("Welcome to Flower Market"),
        "welcome in its block: {html}"
    );
    assert!(!main.contains("front-hero"), "{html}");
}

/// The menu link follows the addresses the site is set up with.
#[laravel::test(app = other_addresses)]
async fn the_menu_link_follows_the_addresses_of_the_site(app: Application) {
    run_steps(&site("A"), false).await;
    let address = menu_address("front.about").await.expect("menu link");
    assert_eq!(address, "/shop/about.htm");
    app.get(&address).await.assert_ok();
}

/// A product name with markup in it is shown as text.
#[laravel::test(app = create)]
async fn a_product_name_with_markup_is_shown_as_text(app: Application) {
    run_steps(&site("<img src=x onerror=alert(1)>"), false).await;
    for path in ["/", "/about.html"] {
        app.get(path).await.assert_ok().assert_dont_see_html("<img src=x");
    }
}

/// Running the steps again adds nothing and changes nothing.
#[laravel::test(app = create)]
async fn running_the_steps_again_changes_nothing() {
    assert!(run_steps(&site("A"), false).await > 0);
    let before = contents().await;
    assert_eq!(run_steps(&site("A"), false).await, 0);
    assert_eq!(run_steps(&site("Another name"), false).await, 0);
    assert_eq!(contents().await, before);
}

/// What the owner rewrote stays, what the owner deleted does not come back with an update.
#[laravel::test(app = create)]
async fn an_update_leaves_the_owner_s_content_alone() {
    run_steps(&site("A"), false).await;
    for statement in [
        "UPDATE gp247_front_page_description SET content = 'Our story'",
        "DELETE FROM gp247_front_banner",
        "DELETE FROM gp247_front_layout_block WHERE text = 'welcome'",
        "DELETE FROM gp247_front_link",
    ] {
        db::default_connection()
            .expect("connection")
            // gp247-sql-safe: the statements are the constants above
            .query(db::AssertSqlSafe(statement.to_string()))
            .update()
            .await
            .expect("owner changes the site");
    }
    let before = contents().await;
    assert_eq!(run_steps(&site("A"), true).await, 0);
    assert_eq!(contents().await, before);
}

/// A database prepared by hand keeps its own page and banner; only what is missing is added.
#[laravel::test(app = create)]
async fn content_that_is_already_there_is_kept() {
    assert_test_database().await;
    db::query!("INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES ('mine', 'about', 1, '1')")
        .insert()
        .await
        .expect("page");
    db::query!(
        "INSERT INTO gp247_front_banner (id, name, type, status, store_id) VALUES ('mine', 'Mine', 'banner', 1, '1')"
    )
    .insert()
    .await
    .expect("banner");
    run_steps(&site("A"), false).await;
    let abouts = db::query!("SELECT id FROM gp247_front_page WHERE alias = 'about'")
        .select_as::<(String,)>()
        .await
        .expect("pages");
    assert_eq!(abouts, [("mine".to_string(),)]);
    assert_eq!(db::table("gp247_front_banner").count().await.expect("count"), 1);
}

/// A page the owner prepared but keeps switched off gets no menu link, and a block already placed on every page is not
/// placed on the home page a second time.
#[laravel::test(app = create)]
async fn a_prepared_site_gets_no_dead_link_and_no_second_block() {
    assert_test_database().await;
    let template = laravel::config()
        .section::<gp247_front::FrontConfig>()
        .theme_default
        .clone();
    db::query!("INSERT INTO gp247_front_page (id, alias, status, store_id) VALUES ('mine', 'about', 0, '1')")
        .insert()
        .await
        .expect("page");
    for (id, view, page) in [("a", "banner_image", "*"), ("b", "welcome", "shop_home, front_home")] {
        db::query!(
            r#"INSERT INTO gp247_front_layout_block (id, name, position, page, "type", text, status, sort, store_id, template)
               VALUES ({id}, {view}, 'top', {page}, 'view', {view}, 1, 0, '1', {template})"#
        )
        .insert()
        .await
        .expect("block");
    }
    run_steps(&site("A"), false).await;
    assert_eq!(menu_address("front.about").await, None);
    assert_eq!(db::table("gp247_front_layout_block").count().await.expect("count"), 2);
}

/// Nothing is added unless the installer asks for sample content.
#[laravel::test(app = create)]
async fn no_sample_content_is_added_unless_asked_for() {
    let context = InstallContext {
        sample_content: false,
        ..site("A")
    };
    assert_eq!(run_steps(&context, false).await, 0);
    assert!(contents().await.values().all(String::is_empty));
}
