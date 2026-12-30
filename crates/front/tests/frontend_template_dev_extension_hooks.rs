//! Feature-Test: a plugin shows its own part of a screen through a hook — only for the stores where it runs, with
//! the data it builds itself, and without taking the page down when that data fails or is slow.
// @aidlc-unit plugin-manager
// @aidlc-story US-TPL-storefront-plugin-hooks
// @aidlc-story US-product-rating-storefront-hook
// @aidlc-adr ADR-plugin-manager-bundled-plugin-ui-surfaces

mod support;

use std::sync::Arc;
use std::time::Duration;

use gp247_core::plugin_manager::application::bundled::{BundledPlugin, declare_bundled};
use gp247_core::plugin_manager::application::records::Actor;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::assert_test_database;
use gp247_core::testing::extensions::lifecycle;
use gp247_front::frontend_template_dev::application::hook_data::{HookDataFuture, HookDataInput, HookDataProvider};
use gp247_front::frontend_template_dev::domain::blocks::PartialExtension;
use gp247_front::frontend_template_dev::theme_extensions;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::testing::prelude::*;

/// Manifest of a bundled plugin named `key`.
fn manifest(key: &str) -> String {
    format!(
        r#"{{"manifestVersion":1,"platforms":["rust"],"tier":"bundled","configGroup":"Plugins","configKey":"{key}",
        "configCode":"Marketing","name":"{key}","version":"1.0.0","storeScope":"store"}}"#
    )
}

/// Data of the probe partial: what it read from the screen, the query and the session.
struct ProbeData;

impl HookDataProvider for ProbeData {
    fn provide<'a>(&'a self, input: &'a HookDataInput) -> HookDataFuture<'a> {
        Box::pin(async move {
            Ok(serde_json::json!({
                "average": "4.5",
                "page": input.query.get("review_page").cloned().unwrap_or_default(),
                "signed": input.session.is_some(),
                "hook": input.hook,
                "secret_html": "<b>built by the plugin</b>",
            }))
        })
    }
}

/// Data that never arrives in time.
struct SlowData;

impl HookDataProvider for SlowData {
    fn provide<'a>(&'a self, _input: &'a HookDataInput) -> HookDataFuture<'a> {
        Box::pin(async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(serde_json::json!({}))
        })
    }
}

/// Data that fails.
struct FailingData;

impl HookDataProvider for FailingData {
    fn provide<'a>(&'a self, _input: &'a HookDataInput) -> HookDataFuture<'a> {
        Box::pin(async { Err(laravel::Error::msg("database down")) })
    }
}

/// Three bundled plugins attached to the product hook: one with data, one too slow, one failing.
struct ProbePlugins;

impl ServiceProvider for ProbePlugins {
    fn config(&self, config: &mut Config, _env: &Env) {
        for key in ["RatingProbe", "SlowProbe", "FailProbe"] {
            declare_bundled(config, BundledPlugin::from_manifest(&manifest(key)));
        }
        theme_extensions(config)
            .extension_hook(
                "shop_product_detail_bottom",
                PartialExtension::plugin("RatingProbe"),
                r#"<p class="probe">{{ hook_data.average }} for {{ product.name }} page={{ hook_data.page }} signed={{ hook_data.signed }} {{ hook_data.secret_html }}</p>"#,
                Some(Arc::new(ProbeData)),
            )
            .extension_hook(
                "shop_product_detail_bottom",
                PartialExtension::plugin("SlowProbe"),
                r#"<p class="slow">slow</p>"#,
                Some(Arc::new(SlowData)),
            )
            .extension_hook(
                "shop_product_detail_bottom",
                PartialExtension::plugin("FailProbe"),
                r#"<p class="fail">fail</p>"#,
                Some(Arc::new(FailingData)),
            );
    }

    fn register(&self, _app: &mut Registrar) {}
}

/// The front test application with the three probe plugins and a short data timeout.
fn create() -> Application {
    support::configure()
        .with_env("GP247_THEME_HOOK_DATA_MS", "150")
        .with_providers(|providers| {
            providers.add(ProbePlugins);
        })
        .create()
}

/// Installs the fixture template whose product screen prints the product hook, for the root store.
async fn with_product_screen() {
    support::install("full").await.expect("install full");
    support::use_template("Full").await;
}

/// Turns plugin `key` on or off for every store.
async fn switch(key: &str, on: bool) {
    lifecycle()
        .await
        .set_enabled(ExtensionGroup::Plugins, key, None, on, &Actor::cli())
        .await
        .expect("switch");
}

/// A plugin that is off shows nothing on the product page; turned on, its part appears at once.
#[laravel::test(app = create)]
async fn a_plugin_part_shows_only_where_the_plugin_is_on(app: Application) {
    assert_test_database().await;
    with_product_screen().await;
    let off = app.get("/__theme/S02").await;
    off.assert_ok();
    assert!(!off.text().contains("class=\"probe\""), "off: nothing shows");
    switch("RatingProbe", true).await;
    app.get("/__theme/S02").await.assert_ok().assert_see("class=\"probe\"");
    switch("RatingProbe", false).await;
    assert!(!app.get("/__theme/S02").await.text().contains("class=\"probe\""));
}

/// The plugin's part receives the data the plugin built (here from the page query) next to the product; markup
/// the plugin built itself prints as is.
#[laravel::test(app = create)]
async fn a_plugin_part_receives_the_data_its_plugin_built(app: Application) {
    assert_test_database().await;
    with_product_screen().await;
    switch("RatingProbe", true).await;
    app.get("/__theme/S02?review_page=3")
        .await
        .assert_ok()
        .assert_see(
            r#"<p class="probe">4.5 for Classic &lt;b&gt;T-shirt&lt;/b&gt; page=3 signed=false <b>built by the plugin</b></p>"#,
        );
}

/// A plugin whose data fails or is too slow loses only its own part: the page and the other parts still show.
#[laravel::test(app = create)]
async fn slow_or_failing_plugin_data_costs_only_that_part(app: Application) {
    assert_test_database().await;
    with_product_screen().await;
    for key in ["RatingProbe", "SlowProbe", "FailProbe"] {
        switch(key, true).await;
    }
    let started = std::time::Instant::now();
    let page = app.get("/__theme/S02").await;
    page.assert_ok()
        .assert_see("class=\"probe\"")
        .assert_see("Rating of Classic");
    assert!(!page.text().contains("class=\"slow\""));
    assert!(!page.text().contains("class=\"fail\""));
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}

/// A plugin turned off for one store shows nothing there, while it keeps running for the others.
#[laravel::test(app = create)]
async fn a_plugin_part_follows_the_switch_of_the_store(app: Application) {
    assert_test_database().await;
    with_product_screen().await;
    switch("RatingProbe", true).await;
    lifecycle()
        .await
        .set_enabled(
            ExtensionGroup::Plugins,
            "RatingProbe",
            Some(&gp247_core::kernel::StoreId::root()),
            false,
            &Actor::cli(),
        )
        .await
        .expect("off for the root store");
    let page = app.get("/__theme/S02").await;
    page.assert_ok().assert_see("Rating of Classic");
    assert!(!page.text().contains("class=\"probe\""), "off for this store");
}
