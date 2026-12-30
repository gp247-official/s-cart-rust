//! Feature-Test: the marketplace screen. It opens before the marketplace answers and stays usable when it does
//! not; every line says what can be done with it on this site; installing leads to the review of its permissions;
//! only administrators reach it.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-005
// @aidlc-story US-PLG-online-catalog-all-cores
// @aidlc-story US-PLG-config-code-filter
// @aidlc-story NFR-SEC-handler-authorization
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

mod support;

use gp247_core::admin_shell::AdminUser;
use gp247_core::plugin_manager::application::marketplace::updates::{local_items, update_check};
use gp247_core::testing::{assert_crate_page, assert_test_database};
use laravel::http::client::{self, FakeResponse};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::extension_packages::{Package, SCREEN, administrator, service};
use support::online_market::{
    GOOD_LICENSE, Offer, connected, install, install_and_approve, main_key, market, query, running, unconnected,
};

/// Path of the marketplace screen.
const ONLINE: &str = "/gp247_admin/extension/online";

/// Test application not connected yet.
fn fresh() -> Application {
    unconnected().create()
}

/// Plugin `key` at version 1.0, free of charge.
fn plugin(key: &str) -> Offer {
    Offer::of(Package::plugin(key, "1.0"), main_key())
}

/// The catalog of `path`, loaded as the browser does after the page opened.
async fn catalog(app: &Application, admin: &AdminUser, path: &str) -> Value {
    let page = app.get(path).acting_as(admin).await.assert_ok().assert_inertia();
    assert!(
        page.page().props.get("catalog").is_none(),
        "the page waits for the marketplace"
    );
    let loaded = page.load_deferred_props().await;
    loaded.prop("catalog").cloned().expect("catalog")
}

/// The line of `key` in `catalog`.
fn row<'a>(catalog: &'a Value, key: &str) -> &'a Value {
    catalog["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["key"] == key))
        .unwrap_or_else(|| panic!("{key} is not listed in {catalog}"))
}

/// Every line says what can be done with it here: install, a license first, another core, installed, an update, a
/// version to review.
#[laravel::test(app = connected)]
async fn each_line_says_what_can_be_done_with_it_here(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let http = market(vec![plugin("Running"), plugin("Older"), plugin("Waiting")]);
    install_and_approve("Running").await;
    install_and_approve("Older").await;
    install("Waiting").await.expect("download");
    drop(http);
    let http = market(vec![
        plugin("Running").with(|item| item["compatible"] = json!(false)),
        plugin("Older").with(|item| item["version"] = json!("1.4")),
        plugin("Waiting"),
        plugin("Free").with(|item| {
            item.as_object_mut().expect("item").remove("compatible");
        }),
        plugin("Sold").paid(),
        plugin("Newer").with(|item| {
            item["compatible"] = json!(false);
            item["gp247_version"] = json!("9.3,9.1");
        }),
        plugin("Ancient").with(|item| {
            item["compatible"] = json!(false);
            item["gp247_version"] = json!("0.0");
        }),
    ]);
    let catalog = catalog(&app, &admin, ONLINE).await;
    let state = |key: &str| row(&catalog, key)["state"].as_str().unwrap_or_default().to_string();
    assert_eq!(
        state("Running"),
        "installed",
        "what runs keeps its label whatever the core"
    );
    assert_eq!(state("Older"), "update");
    assert_eq!(row(&catalog, "Older")["current"], "1.0");
    assert_eq!(state("Waiting"), "pending");
    assert_eq!(
        state("Free"),
        "install",
        "an older marketplace says nothing about the core"
    );
    assert_eq!(row(&catalog, "Free")["license_needed"], false);
    assert_eq!(
        (state("Sold"), &row(&catalog, "Sold")["license_needed"]),
        ("install".into(), &json!(true))
    );
    assert_eq!(state("Newer"), "needs_core");
    assert_eq!(state("Ancient"), "core_not_supported");
    let order: Vec<&str> = catalog["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|r| r["key"].as_str())
        .collect();
    assert_eq!(
        order,
        ["Running", "Older", "Waiting", "Free", "Sold", "Newer", "Ancient"],
        "the marketplace's order is kept"
    );
    let sent = row(&catalog, "Free").as_object().expect("a line");
    for kept_back in ["sku", "checksum", "signer"] {
        assert!(!sent.contains_key(kept_back), "{kept_back} stays on the server");
    }
    http.assert_sent(|r| r.url().contains("/plugins") && query(r, "compat").as_deref() == Some("all"));
}

/// The filters reach the marketplace as it names them, unknown ones are dropped, and the page knows them.
#[laravel::test(app = connected)]
async fn the_filters_are_sent_and_kept(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let http = market(vec![plugin("Banner")]);
    let path = format!(
        "{ONLINE}?type=plugin&keyword=ban&free=1&compat=compatible&sort=rating&groups=Payment,Nope,Other&page=1"
    );
    let page = app.get(&path).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::extension/Online", env!("CARGO_MANIFEST_DIR"));
    page.equals("type", "plugin")
        .equals("filters.keyword", "ban")
        .equals("filters.sort", "rating")
        .equals("filters.compat", "compatible")
        .equals("filters.free", true)
        .equals("filters.groups", ["Payment", "Other"]);
    page.load_deferred_props().await;
    http.assert_sent(|r| {
        let sent = |name: &str| query(r, name).unwrap_or_default();
        r.url().contains("/plugins")
            && sent("keyword") == "ban"
            && sent("is_free") == "1"
            && sent("compat") == "compatible"
            && sent("type_sort") == "rating"
            && sent("code[]") == "Payment"
            && r.url().matches("code_not").count() == 7
            && sent("page[number]") == "1"
            && sent("page[size]") == "20"
    });
    app.get(format!("{ONLINE}?type=template&sort=drop+table"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .load_deferred_props()
        .await;
    http.assert_sent(|r| r.url().contains("/templates") && query(r, "type_sort").as_deref() == Some("download"));
}

/// A marketplace that is down, refuses the site or answers nonsense leaves the screen, the admin and the
/// extension list working.
#[laravel::test(app = connected)]
async fn a_failing_marketplace_leaves_the_screens_working(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let answers: Vec<(FakeResponse, &str)> = vec![
        (client::response().status(500), "marketplace_unreachable"),
        (client::response().status(429), "marketplace_unreachable"),
        (client::response().status(401), "marketplace_refused"),
        (client::response().body("<html>"), "marketplace_bad_response"),
        (
            client::response().json(json!({ "rows": [] })),
            "marketplace_bad_response",
        ),
        (
            client::response().body(vec![b' '; 3 * 1024 * 1024]),
            "marketplace_bad_response",
        ),
    ];
    for (answer, code) in answers {
        let _http = client::fake().with("market.example/*", answer).prevent_stray_requests();
        assert_eq!(catalog(&app, &admin, ONLINE).await["error"], code);
        app.get(SCREEN).acting_as(&admin).await.assert_ok();
    }
    let _http = client::fake()
        .with("market.example/*", client::failed_connection())
        .prevent_stray_requests();
    assert_eq!(catalog(&app, &admin, ONLINE).await["error"], "marketplace_unreachable");
}

/// Installing from the screen leads to the review of the permissions; approving runs the plugin. The review can
/// be reached again from the extension list.
#[laravel::test(app = connected)]
async fn installing_leads_to_the_review_of_the_permissions(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let _http = market(vec![plugin("Banner")]);
    let review = format!("{SCREEN}/plugin/Banner/review");
    for _ in 0..2 {
        app.post(format!("{ONLINE}/plugin/Banner/install"))
            .from(ONLINE)
            .acting_as(&admin)
            .await
            .assert_redirect_to(&review);
    }
    let page = app.get(&review).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_crate_page(&page, "core::extension/Review", env!("CARGO_MANIFEST_DIR"));
    page.equals("extension", "Banner");
    let hash = page.prop("hash").and_then(Value::as_str).expect("hash").to_string();
    app.post(format!("{SCREEN}/plugin/Banner/approve"))
        .acting_as(&admin)
        .form([("hash", hash.as_str())])
        .await
        .assert_redirect();
    assert_eq!(running("Banner").await.as_deref(), Some("1.0"));
}

/// A refused license is shown on the license field and never comes back in the page; an accepted one installs.
#[laravel::test(app = connected)]
async fn a_paid_plugin_asks_for_its_license_on_the_screen(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let _http = market(vec![plugin("Sold").paid()]);
    let install = format!("{ONLINE}/plugin/Sold/install");
    app.post(&install)
        .from(ONLINE)
        .acting_as(&admin)
        .form([("license", "OLD-KEY")])
        .await
        .assert_invalid(&["license"]);
    app.get(ONLINE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_dont_see("OLD-KEY");
    app.post(&install)
        .from(ONLINE)
        .acting_as(&admin)
        .form([("license", GOOD_LICENSE)])
        .await
        .assert_redirect_to(format!("{SCREEN}/plugin/Sold/review"));
}

/// Updating from the extension list runs the new version; a refusal is shown there and changes nothing.
#[laravel::test(app = connected)]
async fn an_update_is_started_from_the_extension_list(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    {
        let _http = market(vec![plugin("Banner")]);
        install_and_approve("Banner").await;
    }
    let update = format!("{ONLINE}/plugin/Banner/update");
    {
        let _http = client::fake().with("market.example/*", 503).prevent_stray_requests();
        app.post(&update)
            .from(SCREEN)
            .acting_as(&admin)
            .await
            .assert_invalid(&["online"]);
    }
    let _http = market(vec![Offer::of(Package::plugin("Banner", "1.1"), main_key())]);
    app.post(&update)
        .from(SCREEN)
        .acting_as(&admin)
        .await
        .assert_redirect_to(SCREEN);
    assert_eq!(running("Banner").await.as_deref(), Some("1.1"));
    app.post(format!("{ONLINE}/plugin/Banner/delete"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post(format!("{ONLINE}/widget/Banner/update"))
        .acting_as(&admin)
        .await
        .assert_not_found();
}

/// The administrator connects and disconnects the site from the screen.
#[laravel::test(app = fresh)]
async fn the_site_is_connected_from_the_screen(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let _http = market(vec![plugin("Banner")]);
    let state = async || {
        let page = app.get(ONLINE).acting_as(&admin).await.assert_ok().assert_inertia();
        page.prop("connection").cloned().expect("connection")
    };
    assert_eq!(state().await["readiness"], "not_connected");
    app.post(format!("{ONLINE}/connect"))
        .from(ONLINE)
        .acting_as(&admin)
        .await
        .assert_redirect_to(ONLINE);
    assert_eq!(state().await["readiness"], "ready");
    app.post(format!("{ONLINE}/disconnect"))
        .from(ONLINE)
        .acting_as(&admin)
        .await
        .assert_redirect_to(ONLINE);
    assert_eq!(state().await["readiness"], "not_connected");
}

/// Someone who is not an administrator, even with every route granted, neither sees the marketplace nor installs, updates or connects.
#[laravel::test(app = connected)]
async fn only_administrators_reach_the_marketplace(app: Application) {
    assert_test_database().await;
    let editor = support::staff("clerk").await;
    support::grant_permission(&editor, "everything", "ANY::/*").await;
    let http = market(vec![plugin("Banner")]);
    app.get(ONLINE).acting_as(&editor).await.assert_forbidden();
    for action in ["plugin/Banner/install", "plugin/Banner/update", "connect", "disconnect"] {
        app.post(format!("{ONLINE}/{action}"))
            .acting_as(&editor)
            .await
            .assert_forbidden();
    }
    http.assert_nothing_sent();
    assert!(!service().await.config().plugin_dir().join("Banner").exists());
}

/// The pages and the groups count the whole catalog, not the page shown.
#[laravel::test(app = connected)]
async fn pages_and_groups_count_the_whole_catalog(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let banner = plugin("Banner");
    let offers = (0..45)
        .map(|n| {
            banner.clone().with(|item| {
                item["key"] = json!(format!("Banner{n}"));
                item["code"] = json!(if n < 5 { "Payment" } else { "Odd" });
            })
        })
        .collect();
    let _http = market(offers);
    let shown = catalog(&app, &admin, &format!("{ONLINE}?page=3")).await;
    assert_eq!(
        (&shown["page"], &shown["last_page"], &shown["total"]),
        (&json!(3), &json!(3), &json!(45))
    );
    assert_eq!(shown["rows"].as_array().map(Vec::len), Some(5));
    let groups = shown["groups"].as_array().expect("groups");
    assert!(groups.contains(&json!(["Payment", 5])) && groups.contains(&json!(["Other", 40])));
}

/// The extension list says why there is no update notice, and stops asking for a license once a good one is saved.
#[laravel::test(app = connected)]
async fn the_extension_list_says_what_stands_before_an_update(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let paid = || {
        Offer::of(
            Package::plugin("Sold", "1.0").manifest(|m| m["licensed"] = json!(true)),
            main_key(),
        )
    };
    {
        let _http = market(vec![paid()]);
        install_and_approve("Sold").await;
    }
    let list = async || app.get(SCREEN).acting_as(&admin).await.assert_ok().assert_inertia();
    let page = list().await;
    page.equals("marketplace.enabled", true)
        .equals("marketplace.installs", true);
    assert_eq!(page.prop("updates.checked_at"), Some(&Value::Null), "never checked");
    let _http = market(vec![paid()]).with(
        "market.example/api/v2/check-update",
        json!({ "status": "success", "data": [
            { "type": "Plugins", "key": "Sold", "version": "1.1", "platforms": ["rust"],
              "require_license": true, "license_reason": "required" }
        ]}),
    );
    app.post(format!("{SCREEN}/updates"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    list().await.equals("updates.notices.0.license_needed", true);
    app.post(format!("{SCREEN}/license/plugin/Sold"))
        .from(SCREEN)
        .acting_as(&admin)
        .form([("license", GOOD_LICENSE)])
        .await
        .assert_redirect_to(format!("{SCREEN}?type=plugin"));
    list().await.equals("updates.notices.0.license_needed", false);
}

/// A site not connected is told so on the extension list, not that everything is up to date.
#[laravel::test(app = fresh)]
async fn the_extension_list_of_a_site_not_connected_says_so(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    app.get(SCREEN)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("updates.error", "marketplace_not_connected")
        .equals("marketplace.installs", false);
}

/// The marketplace only knows numbers without a beta part, so a beta asks for the version it leads to, for the list, the
/// download and the check for updates, and installs a plugin made for that line; people read the whole number.
#[laravel::test(app = connected)]
async fn a_beta_is_served_as_the_version_it_leads_to(app: Application) {
    assert_test_database().await;
    let admin = administrator().await;
    let http = market(vec![Offer::of(
        Package::plugin("Banner", "1.0").manifest(|m| m["requireCore"] = json!([line()])),
        main_key(),
    )])
    .with(
        "market.example/api/v2/check-update",
        json!({ "status": "success", "data": [] }),
    );
    app.get(ONLINE)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("core", env!("CARGO_PKG_VERSION"));
    catalog(&app, &admin, ONLINE).await;
    install_and_approve("Banner").await;
    let snapshot = service().await.active().current().await;
    update_check(local_items(&snapshot), true).await;

    let release = env!("CARGO_PKG_VERSION").split('-').next().expect("number");
    http.assert_sent(|r| r.url().ends_with("/check-update") && r.data()["gp247_version"] == release);
    let asked: Vec<String> = http
        .sent()
        .iter()
        .filter_map(|r| {
            r.url()
                .split(['?', '&'])
                .find_map(|part| part.strip_prefix("version="))
                .map(String::from)
        })
        .collect();
    assert!(asked.len() >= 2, "the list and the download name the core: {asked:?}");
    assert!(asked.iter().all(|version| version == release), "{asked:?}");
}

/// `MAJOR.MINOR` of this build, as a manifest names a line of cores.
fn line() -> String {
    env!("CARGO_PKG_VERSION")
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".")
}
