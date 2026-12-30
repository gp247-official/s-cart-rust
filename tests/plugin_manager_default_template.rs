//! Feature-Test (app level): a newer version of the default template that an owner installed can be removed again, because
//! the program brings a version of its own that the shop falls back to.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-003
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-versioned-install-pointer

use std::fs;
use std::path::Path;

use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{copy_dir, install_and_activate, lifecycle, scratch_dir};
use laravel::testing::prelude::*;

/// Key of the template shops start with.
const KEY: &str = "GP247Front";

/// The application with storages of its own.
fn create_app() -> Application {
    let storage = scratch_dir("gp247-app-default-template");
    let path = |name: &str| storage.join(name).to_string_lossy().into_owned();
    app::testing::configure()
        .with_env("GP247_THEME_STORAGE", path("templates"))
        .with_env("GP247_PLUGIN_STORAGE", path("plugins"))
        .with_env("GP247_EXTENSION_STAGING", path(".staging"))
        .with_env("GP247_SANDBOX_PROGRAM", env!("CARGO_BIN_EXE_s-cart"))
        .with_env("GP247_THEME_TIMEOUT_MS", "20000")
        .create()
}

/// The installed copy goes, the one of the program stays, and the shop is open all along.
#[laravel::test(app = create_app)]
async fn an_installed_version_of_the_default_template_can_be_removed(app: Application) {
    assert_test_database().await;
    let package = scratch_dir("gp247-app-default-template-package").join(KEY);
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("templates").join(KEY),
        &package,
    );
    let manifest = package.join("gp247.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&manifest).expect("read")).expect("manifest");
    value["version"] = "9.0.0".into();
    fs::write(&manifest, value.to_string()).expect("write");
    install_and_activate(&package).await.expect("install a newer version");

    let running = async || {
        let snapshot = lifecycle().await.active().current().await;
        snapshot
            .get(ExtensionGroup::Templates, KEY)
            .map(|template| template.version.as_str().to_string())
    };
    assert_eq!(running().await.as_deref(), Some("9.0.0"));
    app.get("/").await.assert_ok().assert_see("gp247front-brand");

    let service = lifecycle().await;
    let disabled = service
        .set_enabled(ExtensionGroup::Templates, KEY, None, false, &Actor::cli())
        .await;
    assert!(disabled.is_err(), "the default template is never turned off");
    service
        .uninstall(ExtensionGroup::Templates, KEY, &Actor::cli())
        .await
        .expect("remove the installed version");
    assert_ne!(running().await.as_deref(), Some("9.0.0"));
    app.get("/").await.assert_ok().assert_see("gp247front-brand");
}
