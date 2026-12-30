//! Feature-Test: the customize-theme entry — one menu item, administrators only; the screen lists the installed
//! templates with the store's template first; an administrator switches the store's template and the storefront
//! follows; the settings page is built from the template manifest, saved values reach the storefront's `theme`
//! variable, bad values are refused per option, and a template without options has no settings page.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-template-customize-entry
// @aidlc-story US-FADM-005
// @aidlc-adr ADR-front-admin-store-template-selection
// @aidlc-adr ADR-front-admin-theme-options-storage

mod support;

use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::{copy_dir, install_and_activate, lifecycle, scratch_dir};
use gp247_front::frontend_template_dev::ThemeEngine;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::admin::{ADMIN, admin, assert_front_page, create, owner};
use support::{install, place_unvalidated, use_template};

/// Template of the root store.
async fn root_template() -> Option<String> {
    db::query!("SELECT template FROM gp247_admin_store WHERE id = '1'")
        .scalar::<String>()
        .await
        .unwrap()
}

/// Installs `Mini` and `Override`, the root store using `Override`.
async fn two_templates() {
    install("mini").await.expect("install Mini");
    install("override").await.expect("install Override");
    use_template("Override").await;
}

/// One customize entry, for administrators; `view.all` cannot open the screen.
#[laravel::test(app = create)]
async fn the_customize_entry_is_a_single_menu_item_for_administrators_only(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    let page = app
        .get(format!("{ADMIN}/theme"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::theme/Index");
    let menu = serde_json::to_string(&page.page().props["menu"]).unwrap();
    assert_eq!(menu.matches("\"path\":\"theme\"").count(), 1, "{menu}");
    let reader = admin("reader", Some("view.all")).await;
    app.get(format!("{ADMIN}/theme"))
        .acting_as(&reader)
        .await
        .assert_forbidden();
}

/// The store's template comes first, marked in use, with its capability.
#[laravel::test(app = create)]
async fn the_theme_screen_lists_installed_templates_with_the_one_in_use_first(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    app.get(format!("{ADMIN}/theme"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("templates", 2)
        .equals("templates.0.key", "Override")
        .equals("templates.0.inUse", true)
        .equals("templates.0.capability", "settings")
        .equals("templates.1.inUse", false);
}

/// A template that is switched off is shown as such, last, and no store can be given it.
#[laravel::test(app = create)]
async fn a_template_that_is_switched_off_is_shown_but_cannot_be_chosen(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    lifecycle()
        .await
        .set_enabled(ExtensionGroup::Templates, "Mini", None, false, &Actor::cli())
        .await
        .expect("switched off");
    app.get(format!("{ADMIN}/theme"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("templates", 2)
        .equals("templates.0.key", "Override")
        .equals("templates.1.key", "Mini")
        .equals("templates.1.capability", "disabled");
    app.post(format!("{ADMIN}/theme/Mini/use"))
        .acting_as(&owner)
        .json(json!({}))
        .await;
    assert_eq!(root_template().await.as_deref(), Some("Override"));
}

/// Switching the store's template changes what the storefront renders at once.
#[laravel::test(app = create)]
async fn an_administrator_switches_the_store_template_and_the_storefront_follows(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("data-theme=\"override 1.0\"");
    app.post(format!("{ADMIN}/theme/Mini/use"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert_eq!(root_template().await.as_deref(), Some("Mini"));
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("data-theme=\"mini 1.0\"");
}

/// A template that is not installed cannot become the store's template.
#[laravel::test(app = create)]
async fn switching_to_a_template_that_is_not_installed_is_refused(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    app.post(format!("{ADMIN}/theme/Ghost/use"))
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_invalid(&["template"]);
    assert_eq!(root_template().await.as_deref(), Some("Override"));
}

/// The settings page lists the options of the manifest with their kind and default.
#[laravel::test(app = create)]
async fn the_settings_page_is_built_from_the_template_manifest_options(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    let page = app
        .get(format!("{ADMIN}/theme/Override"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    assert_front_page(&page, "front::theme/Settings");
    page.has_count("theme.options", 1)
        .equals("theme.options.0.key", "primary_color")
        .equals("theme.options.0.kind", "color")
        .equals("theme.options.0.default", "#2563eb")
        .equals("theme.options.0.value", "");
    app.get(format!("{ADMIN}/theme/Mini"))
        .acting_as(&owner)
        .await
        .assert_redirect();
}

/// A saved colour replaces the default in the storefront; clearing it brings the default back.
#[laravel::test(app = create)]
async fn saved_options_reach_the_storefront_theme_variable(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    app.post(format!("{ADMIN}/theme/Override"))
        .acting_as(&owner)
        .json(json!({ "options": { "primary_color": "#FF0000", "unknown": "x" } }))
        .await
        .assert_redirect();
    let saved = db::query!("SELECT value FROM gp247_admin_config WHERE key = 'Override__primary_color' AND store_id = '1' AND \"group\" = 'template_option'")
        .scalar::<String>()
        .await
        .unwrap();
    assert_eq!(saved.as_deref(), Some("#ff0000"));
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("--primary: #ff0000");
    app.post(format!("{ADMIN}/theme/Override"))
        .acting_as(&owner)
        .json(json!({ "options": { "primary_color": "" } }))
        .await
        .assert_redirect();
    app.get("/__theme/F01")
        .await
        .assert_ok()
        .assert_see("--primary: #2563eb");
}

/// A value of the wrong shape is refused on its option; nothing is saved.
#[laravel::test(app = create)]
async fn invalid_option_values_are_rejected_per_field(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    two_templates().await;
    app.post(format!("{ADMIN}/theme/Override"))
        .acting_as(&owner)
        .json(json!({ "options": { "primary_color": "red; background:url(x)" } }))
        .await
        .assert_invalid(&["options.primary_color"]);
    let saved = db::query!("SELECT count(*) FROM gp247_admin_config WHERE key = 'Override__primary_color'")
        .scalar::<i64>()
        .await
        .unwrap();
    assert_eq!(saved, Some(0));
    app.post(format!("{ADMIN}/theme/Mini"))
        .acting_as(&owner)
        .json(json!({ "options": { "primary_color": "#000000" } }))
        .await
        .assert_not_found();
}

/// A template whose manifest declares no option shows "no customization" and has no settings page.
#[laravel::test(app = create)]
async fn a_template_without_options_reports_no_customization(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    place_unvalidated("mini", "Plain", "1.0").await;
    let engine = laravel::resolve::<ThemeEngine>().await.unwrap();
    let manifest = engine.storage().join("Plain").join("1.0").join("gp247.json");
    // WHY: the manifest of the Mini fixture (every key the manifest contract requires), renamed, without options.
    let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    value["configKey"] = "Plain".into();
    value["configCode"] = "Plain".into();
    value["name"] = "Plain".into();
    value["version"] = "1.0".into();
    if let Some(jinja) = value["jinja"].as_object_mut() {
        jinja.remove("options");
    }
    std::fs::write(&manifest, value.to_string()).unwrap();
    engine.expire();
    use_template("Plain").await;
    app.get(format!("{ADMIN}/theme"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("templates.0.key", "Plain")
        .equals("templates.0.capability", "none");
    app.get(format!("{ADMIN}/theme/Plain"))
        .acting_as(&owner)
        .await
        .assert_redirect();
}

/// Installs `Override` with one more option, labelled by its own language file, declaring `permissions`; the root store
/// uses it. Returns the labels of its options as the settings page shows them.
async fn labels_of_override(app: &Application, permissions: serde_json::Value) -> Vec<String> {
    let owner = owner().await;
    let package = scratch_dir("gp247-front-labels").join("override");
    copy_dir(&support::fixture("override"), &package);
    let path = package.join("gp247.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("read manifest")).expect("manifest");
    manifest["permissions"] = permissions;
    manifest["jinja"]["options"]
        .as_array_mut()
        .expect("options")
        .push(json!({ "key": "slogan", "type": "text", "label": "ext.Override.slogan", "default": "Hi" }));
    std::fs::write(&path, manifest.to_string()).expect("write manifest");
    std::fs::create_dir_all(package.join("lang")).expect("language folder");
    std::fs::write(
        package.join("lang/en.json"),
        json!({ "ext.Override.slogan": "Slogan of the shop", "action.save": "Hijacked" }).to_string(),
    )
    .expect("language file");
    install_and_activate(&package).await.expect("install Override");
    use_template("Override").await;
    let page = app
        .get(format!("{ADMIN}/theme/Override"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    page.page().props["theme"]["options"]
        .as_array()
        .expect("options")
        .iter()
        .map(|option| option["label"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The labels of the options are read in words: the ones of the platform, and the ones the template brings in its own
/// language files.
#[laravel::test(app = create)]
async fn the_labels_of_the_options_are_shown_in_words(app: Application) {
    assert_test_database().await;
    support::seed_translations().await;
    gp247_front::front_admin::infrastructure::seed::seed_front_admin()
        .await
        .expect("seed the labels of the front");
    let labels = labels_of_override(&app, json!(["lang"])).await;
    assert!(!labels[0].is_empty() && !labels[0].starts_with("theme."), "{labels:?}");
    assert_eq!(labels[1], "Slogan of the shop");
}

/// Nobody approved the texts of a template that does not declare them, so they are not used.
#[laravel::test(app = create)]
async fn a_template_brings_texts_only_when_it_says_so(app: Application) {
    assert_test_database().await;
    assert_eq!(labels_of_override(&app, json!([])).await[1], "ext.Override.slogan");
}
