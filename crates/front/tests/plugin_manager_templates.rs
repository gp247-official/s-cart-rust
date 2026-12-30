//! Feature-Test: the storefront serves exactly what the plugin manager activated — the running version of a
//! template, never a folder copied by hand — templates in use are protected, and the storefront partials of a
//! declarative plugin show while it runs.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-003
// @aidlc-story US-PLG-005
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-006
// @aidlc-story US-PLG-active-requires-source
// @aidlc-story US-PLG-local-install-publishes-assets
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

mod support;

use std::fs;

use gp247_core::plugin_manager::application::lifecycle::LifecycleError;
use gp247_core::plugin_manager::application::online_install::{OnlineIntent, OnlineOutcome, install_online};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::application::signing::{
    KeyFiles, read_secret_key_file, sign_directory, write_key_pair,
};
use gp247_core::plugin_manager::application::verifier::sha256_hex;
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{
    activate, copy_dir, install_and_activate, lifecycle, scratch_dir, signed_copy, zip_directory,
};
use gp247_front::frontend_template_dev::ThemeEngine;
use laravel::http::client::{self, HttpFake};
use laravel::testing::prelude::*;
use serde_json::json;
use support::{fixture, insert_block, install, use_template};

const TEMPLATES: ExtensionGroup = ExtensionGroup::Templates;

/// Codes of a refusal.
fn codes<T: std::fmt::Debug>(result: &Result<T, LifecycleError>) -> Vec<ProblemCode> {
    match result {
        Err(LifecycleError::Refused(problems)) => problems.iter().map(|p| p.code).collect(),
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Test application whose default template (protected) is `Full`.
fn with_full_as_default() -> Application {
    support::configure().with_env("GP247_THEME_DEFAULT", "Full").create()
}

/// A declarative plugin with a storefront hook partial and a block view.
fn promo_plugin() -> std::path::PathBuf {
    let dir = scratch_dir("gp247-front-plugins").join("Promo");
    fs::create_dir_all(dir.join("views/hooks")).expect("hooks folder");
    fs::create_dir_all(dir.join("views/blocks")).expect("blocks folder");
    fs::write(
        dir.join("views/hooks/shop_product_detail_bottom.html"),
        r#"<p class="promo-hook">Promo for {{ product.name }}</p>"#,
    )
    .expect("hook partial");
    fs::write(
        dir.join("views/blocks/promo_card.html"),
        r#"<div class="promo-card">Promo card</div>"#,
    )
    .expect("block view");
    let manifest = json!({
        "manifestVersion": 1, "platforms": ["rust"], "tier": "declarative", "configGroup": "Plugins",
        "configKey": "Promo", "configCode": "Other", "name": "Promo", "version": "1.0",
        "storeScope": "store", "permissions": ["storefront.blocks"]
    });
    fs::write(dir.join("gp247.json"), manifest.to_string()).expect("manifest");
    dir
}

/// A new version takes effect at once and rolling back serves the previous one again.
#[laravel::test(app = support::create)]
async fn the_running_template_version_is_served_and_a_rollback_takes_effect_at_once(app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini 1.0");
    install("mini-v1.1").await.expect("install mini 1.1");
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.1""#);

    lifecycle()
        .await
        .rollback(TEMPLATES, "Mini", &Actor::cli())
        .await
        .expect("rollback");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#);
    app.get("/theme-assets/Mini/1.0/css/mini.css").await.assert_ok();
}

/// A template folder copied into the storage by hand is never served; adopted and approved, it is.
#[laravel::test(app = support::create)]
async fn a_template_copied_by_hand_is_served_only_once_adopted(app: Application) {
    assert_test_database().await;
    let signed = signed_copy(&fixture("mini")).await;
    let engine = laravel::resolve::<ThemeEngine>().await.expect("theme engine");
    copy_dir(&signed, &engine.storage().join("Mini").join("1.0"));
    engine.expire();
    use_template("Mini").await;
    let page = app.get("/__theme/F01").await;
    page.assert_ok();
    assert!(
        !page.text().contains(r#"data-theme="mini 1.0""#),
        "a folder copied by hand was served"
    );

    let service = lifecycle().await;
    let staged = service
        .adopt_local(TEMPLATES, "Mini", "1.0", &Actor::cli())
        .await
        .expect("adopt");
    service
        .approve(TEMPLATES, "Mini", &staged.permissions_hash, &Actor::cli())
        .await
        .expect("approve");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#);
}

/// The template a store uses cannot be disabled or uninstalled; the default template is protected too.
#[laravel::test(app = with_full_as_default)]
async fn templates_in_use_and_the_default_template_are_protected(_app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    install("full").await.expect("install full");
    use_template("Mini").await;
    let service = lifecycle().await;

    let uninstall = service.uninstall(TEMPLATES, "Mini", &Actor::cli()).await;
    assert_eq!(codes(&uninstall), [ProblemCode::TemplateInUse]);
    let disable = service.set_enabled(TEMPLATES, "Mini", None, false, &Actor::cli()).await;
    assert_eq!(codes(&disable), [ProblemCode::TemplateInUse]);
    let default = service.uninstall(TEMPLATES, "Full", &Actor::cli()).await;
    assert_eq!(codes(&default), [ProblemCode::ExtensionProtected]);
}

/// A template package uploaded as a plugin is refused: its manifest says what it is.
#[laravel::test(app = support::create)]
async fn a_template_declared_as_a_plugin_is_refused(_app: Application) {
    assert_test_database().await;
    let dir = scratch_dir("gp247-front-mismatch").join("mini");
    copy_dir(&fixture("mini"), &dir);
    let manifest = dir.join("gp247.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).expect("read")).expect("parse");
    value["configGroup"] = "Plugins".into();
    fs::write(&manifest, value.to_string()).expect("write");
    let result = install_and_activate(&dir).await;
    let found = codes(&result);
    assert!(
        found.contains(&ProblemCode::TypeMismatch) || found.contains(&ProblemCode::InvalidManifest),
        "{found:?}"
    );
}

/// A declarative plugin's hook partial and block view show on the storefront while it runs, and disappear
/// when it is turned off.
#[laravel::test(app = support::create)]
async fn a_declarative_plugin_shows_its_partials_while_it_runs(app: Application) {
    assert_test_database().await;
    install("full").await.expect("install full");
    use_template("Full").await;
    insert_block("Full", ["pb", "promo", "top", "*", "view", "promo_card"], 1).await;
    let package = signed_copy(&promo_plugin()).await;
    activate(&package).await.expect("install Promo");

    let product = app.get("/__theme/S02").await;
    product
        .assert_ok()
        .assert_see(r#"<p class="promo-hook">Promo for Classic &lt;b&gt;T-shirt&lt;/b&gt;</p>"#);
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"<div class="promo-card">Promo card</div>"#);

    lifecycle()
        .await
        .set_enabled(ExtensionGroup::Plugins, "Promo", None, false, &Actor::cli())
        .await
        .expect("disable Promo");
    let product = app.get("/__theme/S02").await;
    product.assert_ok();
    assert!(
        !product.text().contains("promo-hook"),
        "a disabled plugin's partial still shows"
    );
}

/// A template whose files vanished while a store still uses it cannot be forgotten: the template guard runs
/// first, as for uninstalling.
#[laravel::test(app = support::create)]
async fn an_orphan_template_a_store_uses_cannot_be_forgotten(_app: Application) {
    assert_test_database().await;
    install("mini").await.expect("install mini");
    use_template("Mini").await;
    let engine = laravel::resolve::<ThemeEngine>().await.expect("theme engine");
    fs::remove_dir_all(engine.storage().join("Mini")).expect("remove files");
    let service = lifecycle().await;
    service.active().expire();
    let forget = service.forget(TEMPLATES, "Mini", &Actor::cli()).await;
    assert_eq!(codes(&forget), [ProblemCode::TemplateInUse]);
}

/// The `mini` template at version 1.0 with `extra` at the end of its layout and `permissions` declared.
fn mini_with(extra: &str, permissions: serde_json::Value) -> std::path::PathBuf {
    let dir = scratch_dir("gp247-front-templates").join("mini");
    copy_dir(&fixture("mini"), &dir);
    let layout = dir.join("views/layout.html");
    let source = fs::read_to_string(&layout).expect("layout");
    assert!(source.contains("</body>"), "the fixture has a body");
    fs::write(&layout, source.replace("</body>", &format!("{extra}</body>"))).expect("change the layout");
    let path = dir.join("gp247.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).expect("read manifest")).expect("manifest");
    manifest["permissions"] = permissions;
    fs::write(&path, manifest.to_string()).expect("write manifest");
    dir
}

/// A template that writes script in its pages must say so: undeclared, it is refused with the file and the reason;
/// declared, the administrator approves it like any permission. Script inside an SVG image does not count.
#[laravel::test(app = support::create)]
async fn a_template_with_script_in_its_pages_must_declare_it(_app: Application) {
    assert_test_database().await;
    for (extra, why) in [
        ("<script>track()</script>", "<script>"),
        (r#"<img src="/x.png" onerror="track()">"#, "onerror"),
        (r#"<iframe src="/x"></iframe>"#, "<iframe>"),
    ] {
        let refused = install_and_activate(&mini_with(extra, json!([]))).await;
        assert_eq!(codes(&refused), [ProblemCode::PermissionUndeclared], "{extra}");
        let text = refused.unwrap_err().to_string();
        assert!(text.contains("views/layout.html") && text.contains(why), "{text}");
    }
    let staged = install_and_activate(&mini_with("<script>track()</script>", json!(["storefront.scripts"])))
        .await
        .expect("a declared script is approved");
    assert!(staged.permissions.iter().any(|name| name == "storefront.scripts"));
}

/// Ordinary pages — meta tags, inline SVG, links, an SVG image carrying a script — need no permission.
#[laravel::test(app = support::create)]
async fn an_ordinary_template_needs_no_script_permission(_app: Application) {
    assert_test_database().await;
    let logo = fs::read_to_string(fixture("mini").join("public/img/logo.svg")).expect("logo");
    assert!(logo.contains("<script"), "the fixture's image carries a script");
    let extra = r#"<svg xmlns="http://www.w3.org/2000/svg"></svg><a href="https://social.example/shop">us</a>"#;
    install_and_activate(&mini_with(extra, json!([])))
        .await
        .expect("installed without a permission");
}

/// The key the tests take for the marketplace's own, generated once per test process.
fn market_key() -> &'static KeyFiles {
    static KEY: std::sync::OnceLock<KeyFiles> = std::sync::OnceLock::new();
    KEY.get_or_init(|| write_key_pair(&scratch_dir("gp247-front-market"), "market").expect("generate test key"))
}

/// Test application connected to a marketplace.
fn connected() -> Application {
    support::configure()
        .with_env("GP247_LIBRARY_API", "https://market.example/api/v2")
        .with_env("GP247_API_LICENSE", "site-connection-license")
        .with_env("GP247_TEST_MARKETPLACE_KEYS", market_key().public_key.as_str())
        .create()
}

/// A marketplace offering template fixture `name`.
fn market_with(name: &str) -> HttpFake {
    let dir = scratch_dir("gp247-front-market-packages").join(name);
    copy_dir(&fixture(name), &dir);
    let secret = read_secret_key_file(&market_key().secret).expect("read test key");
    sign_directory(&dir, &secret).expect("sign package");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("gp247.json")).expect("read manifest")).expect("manifest");
    let zip = zip_directory(&dir);
    client::fake()
        .with(
            "market.example/api/v2/templates*",
            json!({ "current_page": 1, "last_page": 1, "total": 1, "data": [{
                "key": manifest["configKey"], "name": manifest["name"], "sku": "mini", "version": manifest["version"],
                "gp247_version": "", "is_free": 1, "compatible": true, "platforms": ["rust"], "tier": "template",
                "checksum_sha256": sha256_hex(&zip), "signer_key_id": market_key().key_id
            }]}),
        )
        .with(
            "market.example/process/filev3*",
            client::response().header("content-type", "application/zip").body(zip),
        )
        .prevent_stray_requests()
}

/// A template from the marketplace is installed, approved, served, then updated, and the storefront follows.
#[laravel::test(app = connected)]
async fn a_template_from_the_marketplace_is_installed_and_updated(app: Application) {
    assert_test_database().await;
    let service = lifecycle().await;
    let actor = Actor::cli();
    {
        let _http = market_with("mini");
        let outcome = install_online(&service, (TEMPLATES, "Mini"), None, OnlineIntent::Install, &actor)
            .await
            .expect("install");
        let OnlineOutcome::Staged(staged) = outcome else {
            panic!("not staged: {outcome:?}");
        };
        service
            .approve(TEMPLATES, "Mini", &staged.permissions_hash, &actor)
            .await
            .expect("approve");
    }
    use_template("Mini").await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.0""#);
    let _http = market_with("mini-v1.1");
    install_online(&service, (TEMPLATES, "Mini"), None, OnlineIntent::Update, &actor)
        .await
        .expect("update");
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see(r#"data-theme="mini 1.1""#);
}
