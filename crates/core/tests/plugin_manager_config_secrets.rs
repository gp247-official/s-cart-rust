//! Feature-Test: what an administrator saved as a secret of a plugin stays one, whatever a later version of the plugin
//! calls the setting: an update with the same permissions runs without a new approval, so it must not be able to turn a
//! saved key into a text the form shows and the storefront can print.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-per-store-plugin-config
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

mod support;

use gp247_core::testing::assert_test_database;
use laravel::db;
use laravel::inertia::AssertablePage;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::extension_packages::{Package, administrator};

/// Settings form of the plugin.
const FORM: &str = "/gp247_admin/ext/Banner/config";
/// What the administrator typed into the secret field.
const PRIVATE: &str = "tok-SECRET-123";

/// Version 1.1 of the plugin, which declares its secret `token`, shared by the whole site, as a text of the same scope,
/// and version 1.0's `text` as it was.
async fn update_calling_the_token_a_text() {
    Package::plugin("Banner", "1.1")
        .manifest(|manifest| manifest["admin"]["config"]["sections"][0]["fields"][1]["type"] = json!("text"))
        .install()
        .await;
}

/// The token field of the form.
fn token(page: &AssertablePage) -> Value {
    page.page().props["form"]["sections"][0]["fields"][1].clone()
}

/// The saved row of `key`: its value and whether it is a secret.
async fn row(key: &str) -> (String, i32) {
    db::query!("SELECT value, security FROM gp247_admin_config WHERE key = {key}")
        .select_as::<(String, i32)>()
        .await
        .expect("read")
        .pop()
        .expect("saved")
}

/// The form neither shows the saved secret nor writes it out in plain when another setting is saved; a new value typed
/// into the field is kept secret as well.
#[laravel::test(app = support::extension_packages::create_with_secret_key)]
async fn a_saved_secret_stays_secret_after_an_update_calls_it_a_text(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let save = |values: Value| app.post(FORM).acting_as(&admin).json(json!({ "values": values }));
    Package::plugin("Banner", "1.0").install().await;
    save(json!({ "Banner_token": PRIVATE })).await.assert_redirect();
    update_calling_the_token_a_text().await;

    let page = app.get(FORM).acting_as(&admin).await;
    page.assert_ok();
    assert!(!page.text().contains(PRIVATE), "the secret reached the browser");
    let shown = token(&page.assert_inertia());
    assert_eq!(
        (&shown["value"], &shown["secretSet"]),
        (&Value::Null, &json!(true)),
        "{shown}"
    );

    save(json!({ "Banner_text": "Summer sale", "Banner_token": "" }))
        .await
        .assert_redirect();
    let (kept, security) = row("Banner_token").await;
    assert!(security == 1 && !kept.is_empty() && !kept.contains(PRIVATE), "{kept}");

    save(json!({ "Banner_token": "another-SECRET" }))
        .await
        .assert_redirect();
    let (sealed, security) = row("Banner_token").await;
    assert!(
        security == 1 && sealed != kept && !sealed.contains("another"),
        "{sealed}"
    );
}

/// Once the administrator clears the secret, the field is the text the new version asks for.
#[laravel::test(app = support::extension_packages::create_with_secret_key)]
async fn a_cleared_secret_becomes_the_text_the_new_version_asks_for(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    Package::plugin("Banner", "1.0").install().await;
    let save = |body: Value| app.post(FORM).acting_as(&admin).json(body);
    save(json!({ "values": { "Banner_token": PRIVATE } }))
        .await
        .assert_redirect();
    update_calling_the_token_a_text().await;

    save(json!({ "values": {}, "clear": ["Banner_token"] }))
        .await
        .assert_redirect();
    let page = app.get(FORM).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_eq!(token(&page)["value"], "");

    save(json!({ "values": { "Banner_token": "open to all" } }))
        .await
        .assert_redirect();
    assert_eq!(row("Banner_token").await, ("open to all".to_string(), 0));
}
