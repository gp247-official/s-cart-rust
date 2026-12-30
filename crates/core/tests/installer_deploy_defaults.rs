//! Feature-Test: what a new site looks like right after the installation — named after its product, without made-up
//! contact details, with the countries address forms need.
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-story US-DEP-install-default-logo
// @aidlc-story US-DEP-no-default-og-image
// @aidlc-story US-CLI-003
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

mod support;

use laravel::db;
use laravel::testing::prelude::*;
use support::install::{configured, install, rows, server, server_folder, text};

/// Optional columns of the root store, in one row.
type StoreLook = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Logo, icon, share image, phone, address, email and domain of the root store.
async fn store_look() -> StoreLook {
    db::query!("SELECT logo, icon, og_image, phone, address, email, domain FROM gp247_admin_store WHERE id = '1'")
        .select_as::<StoreLook>()
        .await
        .expect("read store")
        .remove(0)
}

/// A server whose settings name the product S-Cart, with its logo in place and an icon that does not exist.
fn branded() -> Application {
    let folder = server_folder();
    std::fs::create_dir_all(folder.join("public/s-cart")).expect("folder");
    std::fs::write(folder.join("public/s-cart/logo.png"), b"png").expect("logo");
    server()
        .with_env("APP_BASE_PATH", folder.to_string_lossy())
        .with_env("APP_URL", "https://Shop.Example.com")
        .with_env("GP247_INSTALL_PRODUCT_NAME", " S-Cart ")
        .with_env("GP247_INSTALL_LOGO", "s-cart/logo.png")
        .with_env("GP247_INSTALL_ICON", "/s-cart/missing.png")
        .create()
}

/// Settings trying to point the logo outside the public folder.
fn with_a_logo_outside_public() -> Application {
    let folder = server_folder();
    std::fs::write(folder.join(".env.secret"), b"x").expect("file");
    server()
        .with_env("APP_BASE_PATH", folder.to_string_lossy())
        .with_env("GP247_INSTALL_LOGO", "../.env.secret")
        .create()
}

/// The product's name becomes the store name, the admin title and the welcome text in the three languages.
#[laravel::test(app = branded)]
async fn a_new_site_carries_the_name_of_its_product(app: Application) {
    install(&app).await;
    let names: Vec<(String, Option<String>)> =
        db::query!("SELECT lang, name FROM gp247_admin_store_description WHERE store_id = '1' ORDER BY lang")
            .select_as()
            .await
            .expect("names");
    let expected = ["en", "ja", "vi"].map(|lang| (lang.to_string(), Some("S-Cart".to_string())));
    assert_eq!(names, expected);
    assert_eq!(
        text("gp247_admin_config", "value", "key", "ADMIN_NAME")
            .await
            .as_deref(),
        Some("S-Cart")
    );
    assert_eq!(
        text("gp247_admin_config", "value", "key", "ADMIN_TITLE")
            .await
            .as_deref(),
        Some("S-Cart Admin")
    );
    let welcome: Vec<(String, String)> =
        db::query!("SELECT location, text FROM gp247_languages WHERE code = 'front.welcome_message' ORDER BY location")
            .select_as()
            .await
            .expect("welcome");
    assert_eq!(welcome[0].1, "Welcome to S-Cart");
    assert_eq!(welcome[1].1, "S-Cart へようこそ");
    assert_eq!(welcome[2].1, "Chào mừng bạn đến với S-Cart");
}

/// The declared logo is used when its file exists; a missing icon stays empty instead of showing a broken image, and
/// nothing made up is published.
#[laravel::test(app = branded)]
async fn a_new_site_shows_no_broken_image_and_no_made_up_contact(app: Application) {
    install(&app).await;
    let (logo, icon, og_image, phone, address, email, domain) = store_look().await;
    assert_eq!(logo.as_deref(), Some("/s-cart/logo.png"));
    assert_eq!(domain.as_deref(), Some("shop.example.com"));
    assert_eq!((icon, og_image), (None, None));
    assert_eq!((phone, address, email), (None, None, None));
}

/// A logo path leading out of `public/` is ignored.
#[laravel::test(app = with_a_logo_outside_public)]
async fn a_logo_outside_the_public_folder_is_ignored(app: Application) {
    install(&app).await;
    assert_eq!(store_look().await.0, None);
}

/// Address forms find every ISO country; e-mail sending is off until the owner turns it on.
#[laravel::test(app = configured)]
async fn countries_are_ready_and_mail_is_off(app: Application) {
    install(&app).await;
    assert_eq!(rows("gp247_admin_country").await, 249);
    assert_eq!(
        text("gp247_admin_country", "name", "code", "VN").await.as_deref(),
        Some("Vietnam")
    );
    assert_eq!(
        text("gp247_admin_config", "value", "key", "email_action_mode")
            .await
            .as_deref(),
        Some("0")
    );
    assert_eq!(
        text("gp247_admin_store_description", "name", "lang", "en")
            .await
            .as_deref(),
        Some("Demo GP247 CMS")
    );
}
