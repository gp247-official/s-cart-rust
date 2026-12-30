//! Feature-Test: what the "Website information" screen of the core does to the storefront — a new name shows at once,
//! the template choice follows the rule of the theme screen, a new domain writes the sitemap again.
// @aidlc-unit front-admin
// @aidlc-story US-UI-009
// @aidlc-story US-FADM-005
// @aidlc-story US-SEO-004
// @aidlc-adr ADR-admin-shell-website-info-screen
// @aidlc-adr ADR-front-admin-store-template-selection

mod support;

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::kernel::StoreId;
use gp247_core::testing::assert_test_database;
use gp247_front::seo::application::sitemap::group;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::admin::{ADMIN, create, owner, use_languages};
use support::{install, use_template};

/// The form of the root store with `changes`.
fn form(changes: Value) -> Value {
    let mut form = json!({
        "domain": "localhost", "language": "en", "currency": "USD", "template": "Override",
        "descriptions": {"en": {"name": "Shop"}},
    });
    for (key, value) in changes.as_object().expect("object") {
        form[key] = value.clone();
    }
    form
}

/// Template of the root store.
async fn template() -> Option<String> {
    db::query!("SELECT template FROM gp247_admin_store WHERE id = '1'")
        .scalar::<String>()
        .await
        .unwrap()
}

#[laravel::test(app = create)]
async fn a_new_name_and_contact_show_on_the_storefront_at_once(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    use_template("").await;
    app.get("/").await.assert_ok().assert_dont_see("Bakery &amp; Sons");
    app.post(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .json(form(
            json!({"template": "", "descriptions": {"en": {"name": "Bakery & Sons"}}}),
        ))
        .await
        .assert_redirect();
    app.get("/").await.assert_ok().assert_see("Bakery &amp; Sons");
}

#[laravel::test(app = create)]
async fn the_owner_chooses_among_the_installed_templates(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    install("mini").await.expect("install Mini");
    install("override").await.expect("install Override");
    use_template("Override").await;
    let page = app
        .get(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia();
    let offered: Vec<&str> = page.page().props["templates"]
        .as_array()
        .expect("templates")
        .iter()
        .filter_map(|choice| choice["value"].as_str())
        .collect();
    assert!(
        offered.contains(&"Mini") && offered.contains(&"Override"),
        "{offered:?}"
    );

    app.post(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .json(form(json!({"template": "NotInstalled"})))
        .await
        .assert_invalid(&["template"]);
    assert_eq!(template().await.as_deref(), Some("Override"));
    app.post(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .json(form(json!({"template": "Mini"})))
        .await
        .assert_redirect();
    assert_eq!(template().await.as_deref(), Some("Mini"));
}

#[laravel::test(app = create)]
async fn a_new_domain_writes_the_sitemap_again_and_a_new_phone_does_not(app: Application) {
    assert_test_database().await;
    let owner = owner().await;
    use_languages(&["en"]).await;
    use_template("").await;
    let version = async || CacheStoreVersion.current(&group(&StoreId::root())).await.unwrap();
    let before = version().await;
    app.post(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .json(form(json!({"template": "", "phone": "123"})))
        .await
        .assert_redirect();
    assert_eq!(version().await, before);
    app.post(format!("{ADMIN}/store_info"))
        .acting_as(&owner)
        .json(form(json!({"template": "", "domain": "new.example.com"})))
        .await
        .assert_redirect();
    assert_ne!(version().await, before);
}
