//! Feature-Test: the storefront home page and the parts every storefront page shares (store content, language
//! switch), read for the store of the visited domain only.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-LW-store-single-owner-read
// @aidlc-adr ADR-storefront-screen-context-contributors
// @aidlc-adr ADR-storefront-interaction-endpoints

mod support;

use gp247_core::kernel::StoreId;
use gp247_front::front_admin::application::banners::{self, BannerInput};
use laravel::db;
use laravel::testing::prelude::*;
use support::{insert_store, use_template};

const VENDOR_ID: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
const VENDOR_DOMAIN: &str = "vendor.example.com";

/// Adds an active banner of `store`.
async fn banner(store: &str, name: &str, image: &str) {
    let id = format!("BNR-{name}");
    db::query!(
        "INSERT INTO gp247_front_banner (id, name, image, url, target, type, status, sort, store_id)
         VALUES ({id}, {name}, {image}, '/sale', '_self', 'banner', 1, 0, {store})"
    )
    .insert()
    .await
    .expect("insert banner");
}

/// Adds an active link of `store` in `group`.
async fn link(store: &str, name: &str, group: &str) {
    let id = format!("LNK-{name}");
    db::query!(
        "INSERT INTO gp247_front_link (id, name, url, target, \"group\", status, sort, store_id)
         VALUES ({id}, {name}, '/about', '_self', {group}, 1, 0, {store})"
    )
    .insert()
    .await
    .expect("insert link");
}

/// Makes `codes` the active languages.
async fn languages(codes: &[(&str, &str)]) {
    db::query!("UPDATE gp247_admin_language SET status = 0")
        .update()
        .await
        .expect("reset languages");
    for &(code, name) in codes {
        db::query!(
            "INSERT INTO gp247_admin_language (name, code, status, sort) VALUES ({name}, {code}, 1, 0)
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await
        .expect("insert language");
        db::query!("UPDATE gp247_admin_language SET status = 1 WHERE code = {code}")
            .update()
            .await
            .expect("activate language");
    }
}

/// The home page of a store shows its banners and the links of its menu, inside the base layout.
#[laravel::test(app = support::create)]
async fn the_home_page_shows_the_banners_and_menu_links_of_the_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    banner("1", "Summer sale", "/data/banner/summer.jpg").await;
    link("1", "About us", "menu").await;
    app.get("/")
        .await
        .assert_ok()
        .assert_see(r#"<section class="gp247-home">"#)
        .assert_see("/data/banner/summer.jpg")
        .assert_see("About us");
}

/// A store on its own domain never shows the banners or links of another store.
#[laravel::test(app = support::create)]
async fn a_store_on_its_own_domain_does_not_show_another_store_content(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    insert_store(VENDOR_ID, "vendor", VENDOR_DOMAIN, "").await;
    banner("1", "Root sale", "/data/banner/root.jpg").await;
    link("1", "Root only", "menu").await;
    banner(VENDOR_ID, "Vendor sale", "/data/banner/vendor.jpg").await;
    app.get(format!("http://{VENDOR_DOMAIN}/"))
        .await
        .assert_ok()
        .assert_see("/data/banner/vendor.jpg")
        .assert_dont_see("/data/banner/root.jpg")
        .assert_dont_see("Root only");
}

/// A banner an administrator adds shows on the storefront at once, without waiting for a cache to expire.
#[laravel::test(app = support::create)]
async fn a_banner_saved_in_the_admin_shows_on_the_next_page_view(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    db::query!("INSERT INTO gp247_front_banner_type (code, name, store_id) VALUES ('banner', 'Banner', '1')")
        .insert()
        .await
        .expect("insert banner type");
    app.get("/").await.assert_ok().assert_dont_see("/data/banner/new.jpg");
    let input = BannerInput {
        name: "New".into(),
        image: "/data/banner/new.jpg".into(),
        url: String::new(),
        kind: "banner".into(),
        target: "_self".into(),
        sort: "0".into(),
        html: String::new(),
        status: "1".into(),
    };
    banners::create(&StoreId::root(), &input)
        .await
        .expect("database")
        .expect("valid banner");
    app.get("/").await.assert_ok().assert_see("/data/banner/new.jpg");
}

/// Choosing a language keeps it for the next pages and goes back to the page the visitor was on, never to
/// another site.
#[laravel::test(app = support::create)]
async fn switching_the_language_goes_back_to_the_same_site_only(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    languages(&[("en", "English"), ("vi", "Tiếng Việt")]).await;
    let switched = app
        .get("/locale/vi")
        .header("referer", "http://localhost/product?page=2")
        .await;
    switched.assert_status(303).assert_header("location", "/product?page=2");
    let page = app.get("/").with_cookies_from(&switched).await;
    page.assert_ok().assert_see(r#"<html lang="vi""#);
    let back = app
        .get("/locale/en")
        .with_cookies_from(&page)
        .header("referer", "https://evil.example/phish")
        .await;
    back.assert_status(303).assert_header("location", "/");
    let unknown = app.get("/locale/xx").with_cookies_from(&back).await;
    unknown.assert_status(303);
    app.get("/")
        .with_cookies_from(&unknown)
        .await
        .assert_ok()
        .assert_see(r#"<html lang="en""#);
}

/// Places the block view `view` at the top of the home page of the root store, switched on or off.
async fn home_block(view: &str, active: bool) {
    let status = i32::from(active);
    let id = format!("BLK-{view}");
    db::query!(
        r#"INSERT INTO gp247_front_layout_block (id, name, position, page, "type", text, status, sort, store_id, template)
           VALUES ({id}, {view}, 'top', 'front_home', 'view', {view}, {status}, 0, '1', 'Plain')"#
    )
    .insert()
    .await
    .expect("insert block");
}

/// How often the summer banner shows above the main part of the page and from there on.
fn banner_places(html: &str) -> (usize, usize) {
    let (above, main) = html.split_once("<main").expect("main part");
    let count = |part: &str| part.matches("/data/banner/summer.jpg").count();
    (count(above), count(main))
}

/// A banner shows once, where the administrator placed the banner block; with the block switched off, or before there is
/// one, the home page shows it by itself.
#[laravel::test(app = support::create)]
async fn banners_show_once_whether_or_not_their_block_is_placed(app: Application) {
    gp247_core::testing::assert_test_database().await;
    support::install("plain").await.expect("template");
    use_template("Plain").await;
    languages(&[("en", "English")]).await;
    banner("1", "Summer", "/data/banner/summer.jpg").await;
    let home = async |app: &Application| app.get("/").await.text();
    assert_eq!(banner_places(&home(&app).await), (0, 1), "no block");
    home_block("banner_image", false).await;
    assert_eq!(banner_places(&home(&app).await), (0, 1), "block switched off");
    db::query!("UPDATE gp247_front_layout_block SET status = 1")
        .update()
        .await
        .expect("switch on");
    assert_eq!(banner_places(&home(&app).await), (1, 0), "block placed");
}

/// A banner block that a template breaks is left out; the rest of the home page still opens.
#[laravel::test(app = support::create)]
async fn a_broken_banner_block_does_not_break_the_home_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    support::install("plain").await.expect("template");
    let blocks = support::storage().await.join("Plain/1.0/views/blocks");
    std::fs::create_dir_all(&blocks).expect("blocks folder");
    std::fs::write(blocks.join("banner_image.html"), "{{ store.name|no_such_filter }}").expect("broken block");
    use_template("Plain").await;
    languages(&[("en", "English")]).await;
    banner("1", "Summer", "/data/banner/summer.jpg").await;
    home_block("banner_image", true).await;
    app.get("/")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="plain 1.0""#)
        .assert_see(r#"<section class="gp247-home">"#);
}

/// A banner made for another place (breadcrumb, store list) stays off the home page.
#[laravel::test(app = support::create)]
async fn banners_of_another_type_stay_off_the_home_page(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    languages(&[("en", "English")]).await;
    banner("1", "Crumb", "/data/banner/crumb.jpg").await;
    db::query!("UPDATE gp247_front_banner SET type = 'breadcrumb'")
        .update()
        .await
        .expect("type");
    app.get("/").await.assert_ok().assert_dont_see("/data/banner/crumb.jpg");
}

/// The browser tab shows the store's icon; a store without one prints no empty tag.
#[laravel::test(app = support::create)]
async fn the_browser_tab_shows_the_icon_of_the_store(app: Application) {
    gp247_core::testing::assert_test_database().await;
    use_template("").await;
    languages(&[("en", "English")]).await;
    app.get("/").await.assert_ok().assert_dont_see(r#"rel="icon""#);
    db::query!("UPDATE gp247_admin_store SET icon = '/data/icon.png' WHERE id = '1'")
        .update()
        .await
        .expect("icon");
    laravel::cache::flush().await.expect("fresh cache");
    app.get("/")
        .await
        .assert_ok()
        .assert_see(r#"<link rel="icon" href="/data/icon.png">"#);
}
