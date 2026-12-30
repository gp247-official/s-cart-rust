//! Feature-Test: Google reCAPTCHA guards the storefront forms a store chooses — it shows Google's checkbox, lets an
//! answer through only when Google confirms it, refuses when Google says no or cannot be reached, leaves the form
//! open while its keys are missing, and never sends its secret back to the browser.
// @aidlc-unit plugin-manager
// @aidlc-story US-google-captcha-secret-at-rest
// @aidlc-story US-storefront-interaction-endpoints
// @aidlc-adr ADR-plugin-manager-bundled-google-captcha

use std::sync::LazyLock;

use gp247_core::CoreServiceProvider;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::bundled::{admin_ready, administrator, set_config, switch_plugin};
use gp247_google_captcha::config::{SECRET_KEY, SITE_KEY};
use gp247_google_captcha::recaptcha::VERIFY_URL;
use gp247_google_captcha::{CONFIG_KEY, GoogleCaptchaServiceProvider};
use gp247_shop::ShopServiceProvider;
use gp247_shop::storefront::application::captcha::{Guard, REGISTER, guard};
use laravel::crypt::{Cipher, Encrypter};
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

static KEY: LazyLock<String> = LazyLock::new(|| Encrypter::generate_key(Cipher::Aes256Gcm));

const SECRET: &str = "6LeSECRET-never-shown";
const SITE: &str = "6LeSITE-public";

fn create() -> Application {
    let builder = Application::configure()
        .with_providers(|providers| {
            providers.add(CoreServiceProvider);
            providers.add(gp247_front::FrontServiceProvider);
            providers.add(ShopServiceProvider);
            providers.add(GoogleCaptchaServiceProvider);
        })
        .with_env("GP247_SECRET_KEY", KEY.as_str());
    gp247_core::testing::guarded_application(admin_ready(builder), env!("CARGO_MANIFEST_DIR")).create()
}

/// The root store guards its register form with `GoogleCaptcha`; the plugin runs.
async fn guarded_register() {
    let root = StoreId::root();
    set_config(&root, "captcha_config", "captcha_mode", "1", false).await;
    set_config(&root, "captcha_config", "captcha_page", r#"["register"]"#, false).await;
    set_config(&root, "captcha_config", "captcha_method", CONFIG_KEY, false).await;
    switch_plugin(CONFIG_KEY, true).await;
}

/// Saves both keys on the shared row.
async fn keys() {
    let global = StoreId::global();
    set_config(&global, CONFIG_KEY, SITE_KEY, SITE, false).await;
    set_config(&global, CONFIG_KEY, SECRET_KEY, SECRET, true).await;
}

/// The guarded register form shows Google's checkbox with the site key.
#[laravel::test(app = create)]
async fn a_guarded_form_shows_the_recaptcha_checkbox_of_the_site(_app: Application) {
    assert_test_database().await;
    guarded_register().await;
    keys().await;
    let Guard::By(captcha) = guard(&StoreId::root(), REGISTER).await.expect("guard") else {
        panic!("the register form must be guarded");
    };
    assert!(captcha.html().contains(&format!(r#"data-sitekey="{SITE}""#)));
    assert!(captcha.html().contains("https://www.google.com/recaptcha/api.js"));
    assert_eq!(captcha.field(), "g-recaptcha-response");
    assert!(!captcha.html().contains(SECRET));
}

/// An answer passes only when Google confirms it; the secret goes to Google and nowhere else.
#[laravel::test(app = create)]
async fn an_answer_passes_only_when_google_confirms_it(_app: Application) {
    assert_test_database().await;
    guarded_register().await;
    keys().await;
    let http = client::fake()
        .with(VERIFY_URL, client::response().json(json!({"success": true})))
        .prevent_stray_requests();
    let Guard::By(captcha) = guard(&StoreId::root(), REGISTER).await.expect("guard") else {
        panic!("guarded");
    };
    assert!(captcha.accepts("token-from-google", "203.0.113.9").await);
    http.assert_sent(|request| {
        let body = String::from_utf8_lossy(request.body()).into_owned();
        body.contains("secret=6LeSECRET-never-shown")
            && body.contains("response=token-from-google")
            && !body.contains("remoteip")
    });
    assert!(
        !captcha.accepts("   ", "203.0.113.9").await,
        "a blank answer never passes"
    );
}

/// Google refusing, failing or unreachable never lets an answer through.
#[laravel::test(app = create)]
async fn a_refusal_an_error_or_no_answer_from_google_never_passes(_app: Application) {
    assert_test_database().await;
    guarded_register().await;
    keys().await;
    let Guard::By(captcha) = guard(&StoreId::root(), REGISTER).await.expect("guard") else {
        panic!("guarded");
    };
    for fake in [
        client::response().json(json!({"success": false, "error-codes": ["invalid-input-response"]})),
        client::response().status(500).json(json!({"success": true})),
        client::response().body("<html>maintenance</html>"),
    ] {
        let _http = client::fake().with(VERIFY_URL, fake).prevent_stray_requests();
        assert!(!captcha.accepts("token", "203.0.113.9").await);
    }
    let _http = client::fake()
        .with(VERIFY_URL, client::failed_connection())
        .prevent_stray_requests();
    assert!(!captcha.accepts("token", "203.0.113.9").await);
}

/// Without both keys the plugin has nothing to show, so the form stays open instead of shutting everyone out.
#[laravel::test(app = create)]
async fn without_its_keys_the_form_stays_open(_app: Application) {
    assert_test_database().await;
    guarded_register().await;
    set_config(&StoreId::global(), CONFIG_KEY, SITE_KEY, SITE, false).await;
    assert!(matches!(
        guard(&StoreId::root(), REGISTER).await.expect("guard"),
        Guard::NotRunning
    ));
}

/// Turned off, the plugin guards nothing and its settings screen is gone.
#[laravel::test(app = create)]
async fn turned_off_it_guards_nothing_and_its_screen_is_gone(app: Application) {
    assert_test_database().await;
    guarded_register().await;
    keys().await;
    switch_plugin(CONFIG_KEY, false).await;
    assert!(matches!(
        guard(&StoreId::root(), REGISTER).await.expect("guard"),
        Guard::NotRunning
    ));
    let owner = administrator("owner").await;
    app.get("/gp247_admin/google-captcha/config")
        .acting_as(&owner)
        .await
        .assert_not_found();
}

/// The settings screen shows the site key and only whether the secret is set; saving a blank secret keeps it.
#[laravel::test(app = create)]
async fn the_settings_screen_never_sends_the_secret_to_the_browser(app: Application) {
    assert_test_database().await;
    switch_plugin(CONFIG_KEY, true).await;
    keys().await;
    let owner = administrator("owner").await;
    let page = app
        .get("/gp247_admin/google-captcha/config")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.page().component, "core::config/Form");
    let props = serde_json::to_string(&page.page().props).expect("props");
    assert!(props.contains(SITE));
    assert!(!props.contains(SECRET), "the secret must never reach the browser");
    app.post("/gp247_admin/google-captcha/config")
        .acting_as(&owner)
        .json(json!({"values": {SITE_KEY: "6LeSITE-new", SECRET_KEY: ""}}))
        .await
        .assert_redirect();
    let keys = gp247_google_captcha::config::keys().await.expect("keys");
    assert_eq!((keys.site.as_str(), keys.secret.as_str()), ("6LeSITE-new", SECRET));
}

/// The plugin is offered among the captcha methods of the shop settings.
#[laravel::test(app = create)]
async fn the_plugin_is_offered_among_the_captcha_methods(_app: Application) {
    assert_test_database().await;
    let registry = laravel::resolve::<
        gp247_core::plugin_manager::application::capabilities::CapabilityRegistry<
            gp247_core::plugin_manager::application::capabilities::CaptchaCapability,
        >,
    >()
    .await
    .expect("registry");
    assert!(registry.all().iter().any(|provider| provider.id == CONFIG_KEY));
}
